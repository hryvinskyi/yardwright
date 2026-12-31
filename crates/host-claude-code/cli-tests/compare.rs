//! `yw compare`, whose stand-in agent works by the model that it is given.

use super::*;

#[path = "compare/languages.rs"]
mod languages;

/// How the lab's agent works when it is given the model `example-model`: it does what the task asks
/// for and keeps the rest.
const GOOD: &str = "echo 'fn refund() { skip_zero(); charge() }' > refund.rs";

/// The same with the model `example-quick`: the task is done, and nobody is charged any more. The
/// checks of the run do not see that.
const BAD: &str = "echo 'fn refund() { skip_zero() }' > refund.rs";

/// A project with one task that was solved once.
struct Project<'a> {
    /// The files that the lab's checkout does not have, each with its path.
    begins: &'a [(&'a str, &'a str)],
    /// The file that the task is about, and what solved it.
    solved: (&'a str, &'a str),
    /// The project's own check.
    check: &'a str,
    /// The hidden file of the task, and the command that judges by it.
    accept: (&'a str, &'a str),
    judged_by: &'a str,
}

const REFUNDS: Project<'static> = Project {
    begins: &[],
    solved: (
        "refund.rs",
        "fn refund() { if zero() { skip_zero() } charge() }\n",
    ),
    check: "grep -q skip_zero refund.rs",
    accept: (
        "accept.sh",
        "grep skip_zero refund.rs && grep charge refund.rs\n",
    ),
    judged_by: "sh accept.sh",
};

/// A checkout with one task that was solved once, and two models to compare on it.
struct Bench {
    lab: Lab,
    /// The folder of the comparison.
    folder: PathBuf,
}

impl Bench {
    /// `rest` stands in the comparison before its configurations.
    fn new(rest: &str) -> Self {
        Self::of(&REFUNDS, rest)
    }

    /// The same with the task of `project`.
    fn of(project: &Project<'_>, rest: &str) -> Self {
        let version = "if [ \"$1\" = --version ]; then echo '1.2.3 (Some Agent)'; exit 0; fi\n";
        let by_model = "as=\"$here/as-$(echo \"$*\" | sed -n 's/.*--model \\([^ ]*\\).*/\\1/p')\"\n\
                        if [ -f \"$as\" ]; then cp \"$as\" \"$here/does-$n\"; fi\n";
        let script = CLAUDE
            .replacen("here=$(cd", &format!("{version}here=$(cd"), 1)
            .replacen(
                "  if [ -f \"$here/does-$n\"",
                &format!("{by_model}  if [ -f \"$here/does-$n\""),
                1,
            );
        assert!(script.contains(version) && script.contains(by_model));
        let lab = Lab::new(
            &[Program {
                script: &script,
                ..PROGRAM
            }],
            false,
        );
        fs::write(lab.bin.join("as-example-model"), GOOD).unwrap();
        fs::write(lab.bin.join("as-example-quick"), BAD).unwrap();
        if !project.begins.is_empty() {
            for (path, text) in project.begins {
                write(&lab.api, path, text);
            }
            git(&lab.api, &["add", "--all"]);
            git(&lab.api, &["commit", "-qm", "Charge a fee"]);
        }
        let begins_at = git(&lab.api, &["rev-parse", "HEAD"]);
        let (path, solution) = project.solved;
        write(&lab.api, path, solution);
        git(&lab.api, &["commit", "-qam", "Skip refunds of zero"]);
        let solved_by = git(&lab.api, &["rev-parse", "HEAD"]);
        let folder = lab.api.join(".git/yw/comparisons/models");
        let comparison = format!(
            "contract = 1
title = 'Which model skips refunds of zero'
settings = 'shared.toml'
{rest}
[[configurations]]
name = 'careful'
run.implementer_profile.model = 'example-model'
[[configurations]]
name = 'quick'
run.implementer_profile.model = 'example-quick'
[[tasks]]
name = 'zero'
at = '{}'
title = 'Skip refunds of zero'
text = 'zero.md'
solved_by = '{}'
[tasks.accept]
files = 'hidden'
checks = [{{ name = 'behaviour', command = '{}' }}]
",
            begins_at.trim(),
            solved_by.trim(),
            project.judged_by
        );
        let shared = format!(
            "
[run]
implementer = 'claude-code'
reviewer = 'claude-code'
budget_usd = 1
[[run.checks]]
name = 'tests'
command = '{}'
",
            project.check
        );
        write(&folder, "comparison.toml", &comparison);
        write(&folder, "shared.toml", &shared);
        write(
            &folder,
            "zero.md",
            "A refund of zero is not charged a fee.\n",
        );
        let (hidden, text) = project.accept;
        write(&folder.join("hidden"), hidden, text);
        Self { lab, folder }
    }

    /// Puts `new` in the place of `old` in the file `name` of the comparison.
    fn change(&self, name: &str, old: &str, new: &str) {
        let path = self.folder.join(name);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(old), "{old}");
        fs::write(path, text.replacen(old, new, 1)).unwrap();
    }

    /// Has every tree get a file that git ignores, and something of its own that has to be cleaned
    /// up after.
    fn starts_something_for_every_tree(&self) {
        let lab = &self.lab;
        write(&lab.api, ".git/info/exclude", "config/\n");
        write(&lab.api, "config/local.toml", "key = 1\n");
        let at = lab.bin.display();
        let commands = format!(
            "copy = ['config/local.toml']
[[run.prepare]]
name = 'stack'
command = '''test -f config/local.toml && pwd >> '{at}/prepared' '''
[[run.clean_up]]
name = 'stack'
command = '''pwd >> '{at}/cleaned' '''
[[run.checks]]"
        );
        self.change("shared.toml", "[[run.checks]]", &commands);
    }

    /// That every tree was cleaned up after, and none is left.
    fn left_nothing_behind(&self) {
        let trees = |name: &str| {
            let trees = fs::read_to_string(self.lab.bin.join(name)).unwrap();
            let mut trees: Vec<String> = trees.lines().map(str::to_owned).collect();
            trees.sort();
            trees
        };
        assert_eq!(trees("cleaned"), trees("prepared"));
        assert!(!self.lab.root.path().join("api-runs").exists());
    }

    /// What `yw compare show` answers of the only comparison.
    fn shown(&self) -> Value {
        let out = self.lab.yw(&["compare", "show", "c-", "--json"]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// What nobody but the person may change: the branches, tags, worktrees and files of the
    /// checkout, and the branches of its remote.
    fn is_the_persons(&self) -> Vec<String> {
        let api = &self.lab.api;
        vec![
            git(api, &["for-each-ref"]),
            git(api, &["worktree", "list"]),
            git(api, &["status", "--porcelain", "--ignored"]),
            git(&self.lab.remote(), &["for-each-ref"]),
        ]
    }
}

fn counts(shown: &Value, name: &str) -> Value {
    let all = shown["shows"]["configurations"].as_array().unwrap();
    let one = all.iter().find(|one| one["name"] == name).unwrap();
    json!([one["made"], one["judged"], one["accepted"]])
}

#[test]
fn work_that_passes_its_own_checks_and_breaks_something_else_is_a_regression_by_name() {
    let bench = Bench::new("attempts = 2\nbudget_usd = 8");
    let lab = &bench.lab;
    bench.starts_something_for_every_tree();
    let variables = "variables = ['YW_TOKEN', 'ACME_REGION']\n[[run.prepare]]";
    bench.change("shared.toml", "[[run.prepare]]", variables);
    fs::write(
        lab.bin.join("as-example-model"),
        format!("env > \"$here/env\"\n{GOOD}"),
    )
    .unwrap();
    let before = bench.is_the_persons();
    let requests = lab.server.requests();

    let run = |args: &[&str]| {
        let mut run = lab.process(args);
        run.env("YW_TOKEN", "secret-of-alice")
            .env("ACME_REGION", "north");
        let out = run.output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
        text(&out.stdout)
    };
    let told = run(&["compare", "run", "models", "--yes"]);
    assert!(
        told.contains("regression on zero: careful has 2 accepted, quick 0"),
        "{told}"
    );

    let shown = bench.shown();
    assert_eq!(counts(&shown, "careful"), json!([2, 2, 2]), "{shown}");
    assert_eq!(counts(&shown, "quick"), json!([2, 2, 0]), "{shown}");
    let had = fs::read_to_string(lab.bin.join("env")).unwrap();
    assert!(had.contains("ACME_REGION=north"), "{had}");
    assert!(!had.contains("secret-of-alice"), "{had}");

    // Whoever compares changes nothing of the person's, and nobody outside hears of it.
    assert_eq!(bench.is_the_persons(), before);
    assert_eq!(lab.server.requests(), requests);
    assert_eq!(lab.calls_of("forge"), "");
    bench.left_nothing_behind();

    // The same again is made from the same.
    run(&["compare", "run", "models", "--yes"]);
    let all = run(&["compare", "list", "--json"]);
    let all: Value = serde_json::from_str(&all).unwrap();
    let keys: Vec<&str> = all["comparisons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["key"].as_str().unwrap())
        .collect();
    let [first, second] = keys[..] else {
        panic!("{all}");
    };
    let again: Value = serde_json::from_str(&run(&["compare", "show", second, "--json"])).unwrap();
    assert_eq!(again["same_inputs"], json!([first]));
    let begun_at = |shown: &Value| shown["attempts"][0]["before"].clone();
    assert_eq!(begun_at(&again), begun_at(&shown));
    for key in [first, second] {
        run(&["compare", "delete", key]);
    }
    assert!(run(&["compare", "list"]).contains("No comparison"));
}

#[test]
fn an_attempt_without_a_verdict_counts_neither_for_nor_against_its_configuration() {
    let bench = Bench::new("attempts = 1\nbudget_usd = 8");
    let lab = &bench.lab;
    fs::write(
        lab.bin.join("as-example-quick"),
        format!("{GOOD}\nsleep 300"),
    )
    .unwrap();
    fs::write(
        lab.bin.join("as-example-mute"),
        "echo 'not an answer'; exit 1",
    )
    .unwrap();
    bench.change(
        "comparison.toml",
        "run.implementer_profile.model = 'example-quick'",
        "run.implementer_profile.model = 'example-quick'\nrun.time = '4s'
[[configurations]]
name = 'unready'
run.implementer_profile.model = 'example-model'
run.prepare = [{ name = 'stack', command = 'echo no stack is here; exit 1' }]
[[configurations]]
name = 'mute'
run.implementer_profile.model = 'example-mute'",
    );
    let ran = lab.yw(&["compare", "run", "models", "--yes", "--json"]);
    let shown: Value =
        serde_json::from_slice(&ran.stdout).unwrap_or_else(|_| panic!("{}", text(&ran.stderr)));
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(counts(&shown, "careful"), json!([1, 1, 1]), "{shown}");
    assert_eq!(counts(&shown, "quick"), json!([1, 1, 0]), "{shown}");
    assert_eq!(counts(&shown, "unready"), json!([1, 0, 0]), "{shown}");
    assert_eq!(counts(&shown, "mute"), json!([1, 0, 0]), "{shown}");
    let standings = shown["shows"]["configurations"].as_array().unwrap();
    let of = |key: &str| -> Vec<&Value> { standings.iter().map(|one| &one[key]).collect() };
    assert_eq!(of("ended_by_limit"), [0, 1, 0, 0]);
    assert_eq!(of("environment"), [0, 0, 1, 0]);
    assert_eq!(of("undetermined"), [0, 0, 0, 1]);
    assert!(
        standings[1]["times"]["median"].as_u64().unwrap() >= 4000,
        "{shown}"
    );

    let told = text(&lab.yw(&["compare", "show", "c-"]).stdout);
    for open in [
        "zero by unready, turn 1: its environment failed: ",
        "zero by mute, turn 1: undetermined: ",
    ] {
        assert!(told.contains(open), "{open}: {told}");
    }
    assert!(
        told.contains("  regression on zero: careful has 1 accepted, quick"),
        "{told}"
    );
    assert!(
        !told.contains("  regression on zero: careful has 1 accepted, unready"),
        "{told}"
    );
}

#[test]
fn a_comparison_that_was_cut_off_goes_on_within_its_money_from_what_it_began_with() {
    let bench = Bench::new("attempts = 1\nbudget_usd = 2");
    let lab = &bench.lab;
    bench.starts_something_for_every_tree();
    fs::write(lab.bin.join("crash-implement"), "").unwrap();
    let killed = lab.yw(&["compare", "run", "models", "--yes"]);
    assert!(!killed.status.success(), "{}", text(&killed.stdout));
    assert_eq!(lab.calls("implement"), 1);

    // Something else would be compared from here on.
    bench.change("hidden/accept.sh", "skip_zero", "'skip_zero'");
    let refused = lab.yw(&["compare", "resume", "c-"]);
    let why = text(&refused.stderr);
    assert!(
        why.contains("has changed since it began: the task zero"),
        "{why}"
    );
    bench.change("hidden/accept.sh", "'skip_zero'", "skip_zero");
    assert_eq!(lab.calls("implement"), 1);

    let beside = format!(
        "YW_CONFIG_DIR='{0}/config' YW_STATE_DIR='{0}/state' '{1}' compare resume c- > \"$here/beside\" 2>&1\n{GOOD}",
        lab.root.path().join("alice").display(),
        env!("CARGO_BIN_EXE_yw")
    );
    fs::write(lab.bin.join("as-example-model"), beside).unwrap();
    let resumed = lab.yw(&["compare", "resume", "c-"]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let beside = fs::read_to_string(lab.bin.join("beside")).unwrap();
    assert!(
        beside.contains("Another process works with comparison"),
        "{beside}"
    );

    // The first attempt counts by all it may have cost, so what is left does not reach for a third.
    assert_eq!(lab.calls("implement"), 2);
    let shown = bench.shown();
    assert_eq!(counts(&shown, "careful"), json!([1, 1, 1]), "{shown}");
    assert_eq!(counts(&shown, "quick"), json!([0, 0, 0]), "{shown}");
    assert_eq!(shown["money_left"], 2_000_000 - 1_000_000 - 15_000);
    let told = text(&resumed.stdout);
    assert!(
        told.contains("zero by quick, turn 1: not made: the budget does not reach for it"),
        "{told}"
    );
    bench.left_nothing_behind();
}

#[test]
fn an_attempt_that_a_person_stopped_is_made_again() {
    let bench = Bench::new("attempts = 1\nbudget_usd = 8");
    let lab = &bench.lab;
    fs::write(
        lab.bin.join("as-example-quick"),
        "kill -TERM $PPID; sleep 300",
    )
    .unwrap();
    let stopped = lab.yw(&["compare", "run", "models", "--yes"]);
    assert_eq!(stopped.status.code(), Some(3), "{}", text(&stopped.stderr));
    let why = text(&stopped.stderr);
    assert!(why.contains("yw compare resume c-"), "{why}");

    fs::write(lab.bin.join("as-example-quick"), GOOD).unwrap();
    let resumed = lab.yw(&["compare", "resume", "c-"]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let shown = bench.shown();
    for name in ["careful", "quick"] {
        let counts = counts(&shown, name);
        assert_eq!([&counts[1], &counts[2]], [1, 1], "{shown}");
    }
    assert_eq!(lab.calls("implement"), 3);
}

#[test]
fn nothing_is_spent_before_the_tasks_are_sound_and_the_person_agrees() {
    let bench = Bench::new("attempts = 1\nbudget_usd = 8");
    let lab = &bench.lab;
    let sound = lab.yw(&["compare", "check", "models"]);
    assert!(sound.status.success(), "{}", text(&sound.stderr));
    assert!(text(&sound.stdout).contains("zero: can be compared"));

    let unasked = lab.yw(&["compare", "run", "models"]);
    let told = text(&unasked.stdout) + &text(&unasked.stderr);
    assert!(!unasked.status.success(), "{told}");
    assert!(
        told.contains("All attempts together may cost $8.00"),
        "{told}"
    );

    bench.change("hidden/accept.sh", "grep skip_zero refund.rs && ", "");
    let unsound = lab.yw(&["compare", "check", "models"]);
    assert_eq!(unsound.status.code(), Some(1), "{}", text(&unsound.stderr));
    let told = text(&unsound.stdout);
    assert!(told.contains("zero: would be left out: "), "{told}");
    let ran = lab.yw(&["compare", "run", "models", "--yes"]);
    assert_eq!(ran.status.code(), Some(1), "{}", text(&ran.stderr));

    bench.change(
        "comparison.toml",
        "attempts = 1",
        "attempts = 1\nspeed = 'high'",
    );
    let unread = lab.yw(&["compare", "check", "models"]);
    assert_eq!(unread.status.code(), Some(2));
    let why = text(&unread.stderr);
    assert!(
        why.contains("comparison.toml is not valid") && why.contains("speed"),
        "{why}"
    );
    assert_eq!(lab.calls("implement"), 0);
}

#[test]
fn no_more_attempts_are_made_where_none_comes_to_a_verdict() {
    let bench = Bench::new("attempts = 3\nbudget_usd = 8");
    let lab = &bench.lab;
    for model in ["example-model", "example-quick"] {
        let unready = format!(
            "run.implementer_profile.model = '{model}'
run.prepare = [{{ name = 'stack', command = 'exit 1' }}]"
        );
        let ready = format!("run.implementer_profile.model = '{model}'");
        bench.change("comparison.toml", &ready, &unready);
    }
    let ran = lab.yw(&["compare", "run", "models", "--yes"]);
    assert_eq!(ran.status.code(), Some(3), "{}", text(&ran.stderr));
    let why = text(&ran.stderr);
    assert!(why.contains("all ended without a verdict"), "{why}");
    let shown = bench.shown();
    assert_eq!(shown["attempts"].as_array().unwrap().len(), 2, "{shown}");
    assert_eq!(shown["money_left"], 8_000_000);
    assert_eq!(lab.calls("implement"), 0);
}
