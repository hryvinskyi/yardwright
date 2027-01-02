//! The rules that hold for every extension, and one extension for each that does not keep it.

use crate::desk::{Desk, names};

const PASSES: &str = "outcome = \"passed\"\n";

/// Asks a service for a licence, and passes the work when it is a free one.
const ASKS: &str = r#"
said=$(curl --silent --fail --max-time 20 "$REGISTRY/licences/left-pad?full=1") || {
  says '{"outcome":"incomplete","reason":"The registry gave no answer"}'; exit; }
if [ "$said" = MIT ]; then passes; else says '{"outcome":"broken","reason":"No licence"}'; fi
"#;

/// What the registry answers. The manifest asks for its address.
const REGISTRY: &str = "[[cases.services]]\nvariable = \"REGISTRY\"\n\
                        answers = [{ path = \"/licences/left-pad?full=1\", body = \"MIT\", \
                        headers = { content-type = \"text/plain\" } }]\n";

const NEEDS_REGISTRY: &str = "variables = [\"REGISTRY\"]\n";

/// The work of an extension that is to be broken off halfway. It has to take far longer than the start of a
/// program does on a busy machine: half of a call then falls into it.
const WORKS: &str = "sleep 2";

#[test]
fn each_rule_that_an_extension_breaks_is_named() {
    let count = "n=$(($(cat count 2>/dev/null || echo 0) + 1)); echo $n > count\n";
    // A process of its own session and without a parent, which nobody finds to end it with the extension.
    let leaves = "perl -MPOSIX=setsid -e 'fork and exit; setsid; sleep 8'\n";
    let rows = [
        (
            "not_the_same_again",
            format!(
                "{count}[ $((n % 2)) = 1 ] && passes || says '{{\"outcome\":\"asks\",\"question\":\"Why\"}}'"
            ),
        ),
        (
            "unknown_keys",
            "case \"$line\" in *not_known_yet*) exit 1;; esac\npasses".to_owned(),
        ),
        (
            // It says of a commit what it noted of it, and notes that before it is done.
            "after_break_off",
            format!(
                "[ -e \"$commit\" ] || {{ : > \"$commit\"; {WORKS}; echo passed > \"$commit\"; }}\n\
                 says \"{{\\\"outcome\\\":\\\"$(cat \"$commit\")\\\",\\\"covered\\\":\\\"all\\\"}}\""
            ),
        ),
        ("work_changed", "touch \"$tree/noted\"\npasses".to_owned()),
        ("left_running", format!("{leaves}passes")),
        (
            "left_running",
            format!("{count}if [ $n = 4 ]; then {leaves} fi\n{WORKS}\npasses"),
        ),
    ];
    for (rule, script) in rows {
        let mut amiss = names(&Desk::new(&script, "").tried(PASSES));
        amiss.dedup();
        assert_eq!(amiss, [rule], "{script}");
    }
}

#[test]
fn an_extension_that_judges_by_a_service_does_not_pass_the_work_without_it() {
    let lines = format!("{PASSES}{REGISTRY}");
    assert_eq!(Desk::new(ASKS, NEEDS_REGISTRY).tried(&lines), []);

    let careless = "curl --silent \"$REGISTRY/licences/left-pad?full=1\" > /dev/null\npasses";
    let amiss = Desk::new(careless, NEEDS_REGISTRY).tried(&lines);
    let amiss: Vec<String> = amiss.iter().map(ToString::to_string).collect();
    assert_eq!(amiss.len(), 2, "{amiss:?}");
    assert!(amiss[0].contains("refused every connection"), "{amiss:?}");
    assert!(amiss[1].contains("gave no answer"), "{amiss:?}");
}

#[test]
fn a_request_that_a_service_has_no_answer_for_is_named() {
    let posts = "curl --silent --data a=1 \"$REGISTRY/licences\" > /dev/null\n\
                 says '{\"outcome\":\"incomplete\",\"reason\":\"No licence\"}'";
    let lines = format!("outcome = \"incomplete\"\n{REGISTRY}");
    let amiss = Desk::new(posts, NEEDS_REGISTRY).tried(&lines);
    assert_eq!(names(&amiss), ["unanswered_request"]);
    assert!(amiss[0].to_string().contains("'POST /licences'"));
}

#[test]
fn what_an_extension_keeps_of_a_commit_hides_nothing_the_next_time() {
    // It mends what a call that was broken off had left, and does not judge by that.
    let mends = format!(
        "if [ ! -e \"$commit\" ]; then : > \"$commit\"; {WORKS}; echo done > \"$commit\"\n\
         elif [ ! -s \"$commit\" ]; then echo done > \"$commit\"\n\
         says '{{\"outcome\":\"broken\",\"reason\":\"Half of it\"}}'; exit; fi\npasses"
    );
    let desk = Desk::new(&mends, "");
    for _ in 0..2 {
        assert_eq!(names(&desk.tried(PASSES)), ["after_break_off"]);
    }
}
