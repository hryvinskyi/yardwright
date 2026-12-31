//! What a member asks for in the browser to be done with candidates, and their machine carries out.

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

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
    let (_, printed) = listener.interrupt();
    let last = "No longer listening. Still running here: a check of release.\n";
    assert!(printed.ends_with(last), "{printed}");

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

/// Has what passes the check of the scenario be published by a program that is never asked to.
fn published_by_a_program(lab: &Lab) {
    let place = lab.root.path().join("deploy");
    let program = "#!/bin/sh\nexit 1\n";
    write(&place, "deploy", program);
    fs::set_permissions(place.join("deploy"), Permissions::from_mode(0o755)).unwrap();
    let manifest = "contract = 1\nid = \"example.deploy\"\nversion = \"2.1.0\"\nprotocols = [1]\n\
                    program = \"deploy\"\noperations = [\"publish\", \"published\"]\n";
    write(&place, "extension.toml", manifest);
    let file = lab.api.join(".git/yw/release.toml");
    let scenario = fs::read_to_string(&file).unwrap();
    let publication = format!(
        "[candidates.publication]\nmanifest = \"{}\"\nway_back = \"Run ./rollback on the server.\"\n",
        place.join("extension.toml").display()
    );
    fs::write(&file, scenario + &publication).unwrap();
}

/// What yw answers in the terminal with `--json`.
fn told(lab: &Lab, args: &[&str]) -> Value {
    let told = lab.yw(&[args, &["--json"]].concat());
    serde_json::from_slice(&told.stdout).unwrap_or_else(|_| panic!("{}", text(&told.stderr)))
}

/// Checks the candidate `release` in the terminal, and answers its name.
fn checked(lab: &Lab, changes: &[&str]) -> String {
    let report = told(lab, &[&["candidate", "check", "release"], changes].concat());
    let id = report["candidate"]["id"].as_str();
    id.unwrap_or_else(|| panic!("{report}")).to_owned()
}

/// Asks under `key` to `do` something with the candidate, and answers how that ended and all that is there
/// then.
fn done_with(browser: &Browser, what: &str, key: &str, candidate: &str) -> (Value, Value) {
    let want = json!({"do": what, "key": key, "candidate": candidate});
    assert_eq!(asked(browser, &want), "began");
    let (state, here) = ended(browser);
    assert_eq!(here["processes"][0]["key"], key, "{here}");
    (state, here)
}

#[test]
fn a_candidate_that_passed_is_proposed_and_the_number_of_its_proposal_is_told() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    change(&lab, "totals");
    scenario(&lab, "exit 1", "true");
    published_by_a_program(&lab);
    let id = checked(&lab, &["--change=totals"]);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    // The second finds it proposed already.
    for key in ["one-key", "other-key"] {
        let (state, here) = done_with(&browser, "propose", key, &id);
        assert_eq!(state, json!({"kind": "done"}), "{here}");
        let open = told(&lab, &["candidate", "proposals"]);
        let open = open["proposals"].as_array().unwrap();
        assert_eq!(open.len(), 1, "{open:?}");
        assert_eq!(open[0]["candidate"], id);
        assert_eq!(here["processes"][0]["proposal"], open[0]["id"], "{here}");
    }
    let line = format!(
        "You asked in the browser to propose candidate {}.",
        &id[..12]
    );
    listener.says(&line);
}

#[test]
fn the_items_of_what_breaks_a_candidate_are_told_once_and_nobody_can_propose_it() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let changes = [(1, "totals"), (2, "taxes")].map(|(number, branch)| {
        change(&lab, branch);
        let revision = git(&lab.api, &["rev-parse", branch]);
        let item = lab.item(number, "Prices of a cart");
        json!({"id": branch, "revision": revision.trim(), "item": item})
    });
    write(
        &lab.api,
        ".git/changes.json",
        &json!({"changes": changes}).to_string(),
    );
    scenario(&lab, "cat .git/changes.json", NOT_BOTH);
    let id = checked(&lab, &[]);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    for key in ["one-key", "other-key"] {
        let (state, here) = done_with(&browser, "tell", key, &id);
        assert_eq!(state, json!({"kind": "done"}), "{here}");
    }
    for change in &changes {
        let item = lab.item_json(change["item"].as_str().unwrap());
        let notes = item["context"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 1, "{notes:?}");
        let said = notes[0]["text"].as_str().unwrap();
        assert!(said.contains(&id[..12]), "{said}");
    }

    let (state, here) = done_with(&browser, "propose", "third-key", &id);
    let short = &id[..12];
    let words = format!(
        "Candidate {short} did not pass its last check here. What came of that: yw candidate report {short}"
    );
    let refused = json!({"kind": "refused", "code": "candidate_not_passed", "words": words});
    assert_eq!(state, refused, "{here}");
}

/// The files below `dir` that hold `words`.
fn that_hold(dir: &Path, words: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(that_hold(&path, words));
        } else if text(&fs::read(&path).unwrap()).contains(words) {
            found.push(path);
        }
    }
    found
}

#[test]
fn nothing_is_kept_of_a_candidate_that_is_removed_from_the_browser() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let signs = Signs(&lab);
    two_branches(&lab);
    let checks = format!(
        "if test -e '{}'; then {}; {}; fi; {NOT_BOTH}",
        signs.path("hold").display(),
        signs.counts("held"),
        signs.awaits("go-on")
    );
    scenario(&lab, "exit 1", &checks);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    assert_eq!(asked(&browser, &check("one-key")), "began");
    let (_, here) = ended(&browser);
    let id = here["kept"][0]["candidate"].as_str().unwrap().to_owned();

    // One that is killed leaves its tree.
    signs.give("hold");
    let again = json!({"do": "again", "key": "again", "candidate": id, "how": "all_over"});
    assert_eq!(asked(&browser, &again), "began");
    until("the check begins once more", || signs.count("held") > 0);
    let killed = Command::new("kill")
        .arg("-KILL")
        .args(processes(&lab))
        .status();
    assert!(killed.unwrap().success());
    signs.give("go-on");
    ended(&browser);

    let state = lab.root.path().join("alice/state/candidates");
    let left = || {
        let tree = lab
            .root
            .path()
            .join(format!("api-runs/candidate-{}", &id[..12]));
        let refs = git(&lab.api, &["for-each-ref", "refs/yw/candidates"]);
        let printed = that_hold(&state, "the sums differ");
        let record = kept(&lab, "candidates")
            .iter()
            .any(|path| path.ends_with(&id));
        [record, !printed.is_empty(), tree.exists(), !refs.is_empty()]
    };
    assert_eq!(left(), [true; 4], "{here}");
    let (state, here) = done_with(&browser, "remove", "third-key", &id);
    assert_eq!(state, json!({"kind": "done"}), "{here}");
    assert_eq!(here["kept"], json!([]), "{here}");
    assert_eq!(left(), [false; 4], "{here}");
}
