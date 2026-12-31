//! Checks of candidates that a member asks for in the browser and their machine carries out.

use super::candidates::{NOT_BOTH, asked, change};
use super::*;

/// A place for the files by which a test and the commands of its scenario tell each other something.
struct Signs<'l>(&'l Lab);

impl Signs<'_> {
    fn path(&self, name: &str) -> PathBuf {
        self.0.root.path().join(name)
    }

    /// Has the commands go on that wait for `name`.
    fn give(&self, name: &str) {
        fs::write(self.path(name), "").unwrap();
    }

    /// A command that waits for `name`, and not for ever.
    fn awaits(&self, name: &str) -> String {
        format!(
            "n=0; while ! test -e '{}' && test $n -lt 1200; do n=$((n+1)); sleep 0.05; done",
            self.path(name).display()
        )
    }

    /// A command that leaves a line in `name`.
    fn counts(&self, name: &str) -> String {
        format!("echo run >> '{}'", self.path(name).display())
    }

    /// How many lines are in `name`.
    fn count(&self, name: &str) -> usize {
        let lines = fs::read_to_string(self.path(name)).unwrap_or_default();
        lines.lines().count()
    }
}

/// Writes down the scenario `release`: `lists` names its changes, and `checks` judges what they make.
fn scenario(lab: &Lab, lists: &str, checks: &str) {
    let file = format!(
        "[[candidates]]\nname = \"release\"\nbase = \"main\"\nrecipient = \"production\"\n\
         [candidates.changes]\ncommand = \"\"\"{lists}\"\"\"\n\
         [[candidates.checks]]\nname = \"sums\"\ncommand = \"\"\"{checks}\"\"\"\n"
    );
    write(&lab.api, ".git/yw/release.toml", &file);
}

/// The branches `totals` and `taxes`, each with a change, as the remote has them.
fn two_branches(lab: &Lab) {
    fetches_from_origin(lab);
    let remote = lab.remote();
    for branch in ["totals", "taxes"] {
        change(lab, branch);
        git(&lab.api, &["push", "-q", remote.to_str().unwrap(), branch]);
    }
}

/// An ask for a check of both branches under `key`.
fn check(key: &str) -> Value {
    let changes = json!({"branches": ["totals", "taxes"]});
    json!({"do": "check", "key": key, "scenario": "release", "changes": changes})
}

fn look(browser: &Browser) -> Value {
    asked(browser, &json!({"do": "look"}))["here"].take()
}

/// How the process that was begun last stands once it is at work no more, and all that is there then.
fn ended(browser: &Browser) -> (Value, Value) {
    let mut here = Value::Null;
    until("the process ends", || {
        here = look(browser);
        here["processes"][0]["state"]["kind"] != "runs"
    });
    (here["processes"][0]["state"].clone(), here)
}

#[test]
fn branches_are_checked_once_as_the_remote_has_them_and_the_terminal_lists_the_candidate() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let signs = Signs(&lab);
    two_branches(&lab);
    git(&lab.api, &["branch", "-q", "-f", "totals", "main"]);
    let checks = format!(
        "{}; {}; test -e totals.txt && test -e taxes.txt",
        signs.counts("tried"),
        signs.awaits("go-on")
    );
    scenario(&lab, "exit 1", &checks);
    let listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    assert_eq!(asked(&browser, &check("one-key")), "began");
    assert_eq!(asked(&browser, &check("one-key")), "began");
    until("the check begins", || signs.count("tried") > 0);

    let here = look(&browser);
    let process = &here["processes"][0];
    assert_eq!(process["key"], "one-key", "{here}");
    assert_eq!(process["state"], json!({"kind": "runs"}), "{here}");
    assert_eq!(here["kept"][0]["standing"], "checking", "{here}");
    assert_eq!(here["kept"][0]["candidate"], process["candidate"], "{here}");
    assert_eq!(here["is_busy_in_terminal"], false, "{here}");

    signs.give("go-on");
    let (state, here) = ended(&browser);
    assert_eq!(state, json!({"kind": "done"}), "{here}");
    assert_eq!(here["processes"].as_array().unwrap().len(), 1, "{here}");
    assert_eq!(here["kept"][0]["standing"], "passed", "{here}");
    assert_eq!(signs.count("tried"), 1);
    let listed = text(&lab.yw(&["candidate", "list"]).stdout);
    let id = here["kept"][0]["candidate"].as_str().unwrap();
    assert!(listed.contains(&id[..12]), "{listed}");
    let printed = listener.printed().clone();
    let told = printed.matches("You asked in the browser to check release.");
    assert_eq!(told.count(), 1, "{printed}");
}

#[test]
fn a_check_goes_on_when_its_listener_ends_and_the_next_one_tells_the_verdict() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let signs = Signs(&lab);
    two_branches(&lab);
    let checks = format!("{}; {}", signs.counts("tried"), signs.awaits("go-on"));
    scenario(&lab, "exit 1", &checks);
    let listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    assert_eq!(asked(&browser, &check("one-key")), "began");
    until("the check begins", || signs.count("tried") > 0);
    listener.interrupt();

    let mut next = Listener::start(&lab, &[]);
    let here = look(&browser);
    let state = &here["processes"][0]["state"];
    assert_eq!(*state, json!({"kind": "runs"}), "{here}");
    let other = asked(&browser, &check("other-key"));
    assert_eq!(other, json!({"refused": "runs"}));
    next.says("The check of release was not begun: ");

    signs.give("go-on");
    let (state, here) = ended(&browser);
    assert_eq!(state, json!({"kind": "done"}), "{here}");
    assert_eq!(here["kept"][0]["standing"], "passed", "{here}");
    assert_eq!(signs.count("tried"), 1);
}

#[test]
fn a_check_is_stopped_at_any_time_and_goes_on_without_the_trials_that_ended() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let signs = Signs(&lab);
    two_branches(&lab);
    let lists = format!("{}; {}", signs.counts("listed"), signs.awaits("never"));
    let checks = format!(
        "{}; if test $(wc -l < '{}') -eq 2; then {}; fi; {NOT_BOTH}",
        signs.counts("tried"),
        signs.path("tried").display(),
        signs.awaits("never")
    );
    scenario(&lab, &lists, &checks);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let stop = |key: &str| asked(&browser, &json!({"do": "stop", "key": key}));
    let is_stopped = |(state, here): &(Value, Value)| {
        let said = (&state["kind"], &state["code"]);
        assert_eq!(said, (&json!("refused"), &json!("stopped")), "{here}");
    };

    let listed =
        json!({"do": "check", "key": "listed", "scenario": "release", "changes": "listed"});
    assert_eq!(asked(&browser, &listed), "began");
    until("the changes are listed", || signs.count("listed") > 0);
    assert_eq!(stop("listed"), "stops");
    is_stopped(&ended(&browser));
    listener.says("You asked in the browser to stop the check of release.");

    assert_eq!(asked(&browser, &check("both")), "began");
    until("the second trial begins", || signs.count("tried") == 2);
    assert_eq!(stop("both"), "stops");
    let stopped = ended(&browser);
    is_stopped(&stopped);
    let kept = &stopped.1["kept"][0];
    assert_eq!(
        (&kept["standing"], &kept["trials"]),
        (&json!("open"), &json!(1))
    );

    let candidate = &kept["candidate"];
    let again = json!({"do": "again", "key": "again", "candidate": candidate, "how": "go_on"});
    assert_eq!(asked(&browser, &again), "began");
    let (state, here) = ended(&browser);
    assert_eq!(state, json!({"kind": "done"}), "{here}");
    let kept = &here["kept"][0];
    assert_eq!(kept["standing"], "broken", "{here}");
    // One of them was cut short.
    let trials = kept["trials"].as_u64().unwrap();
    assert_eq!(signs.count("tried") as u64, trials + 1);
}

#[test]
fn nobody_knows_what_came_of_a_check_that_was_killed() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let signs = Signs(&lab);
    two_branches(&lab);
    let checks = format!("{}; {}", signs.counts("tried"), signs.awaits("go-on"));
    scenario(&lab, "exit 1", &checks);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    assert_eq!(asked(&browser, &check("one-key")), "began");
    until("the check begins", || signs.count("tried") > 0);
    let at_work = processes(&lab);
    assert_eq!(at_work.len(), 1, "{at_work:?}");
    let killed = Command::new("kill").args(["-KILL", &at_work[0]]).status();
    assert!(killed.unwrap().success());
    signs.give("go-on");
    let (state, here) = ended(&browser);
    assert_eq!(state, json!({"kind": "unsure", "said": null}), "{here}");
}
