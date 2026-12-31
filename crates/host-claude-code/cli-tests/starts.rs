//! What a machine that listens says a run can begin from there, and what it does when a run is to begin
//! there or to go on in its open pull request.

use super::super::ci::watched;
use super::super::ci::went_apart::{REVISE, by_hand, goes_into, release_begins};
use super::setups::{answer, answer_to, placed};
use super::started_from_pull::{PULL, has_the_fix, shows};
use super::*;

/// A run of a new item that was stopped before it published anything: its key, its item and its branch.
fn stopped(lab: &Lab, number: u32) -> (String, u64, String) {
    let (reference, item) = new_item(lab, number);
    let key = at_work(lab, &reference);
    let stop = lab.yw(&["run", "stop", &key]);
    assert!(stop.status.success(), "{}", text(&stop.stderr));
    fs::remove_file(lab.bin.join("hang-implement")).unwrap();
    (key, item, lab.branch(&reference))
}

/// GitHub is slow to tell of the one pull request that is named, and the machine does something else
/// meanwhile.
#[test]
fn what_a_run_can_begin_from_is_told_and_its_branches_and_runs_also_while_gh_is_not_signed_in() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    released(&lab, "One\n");
    git(&lab.api, &["checkout", "-q", "main"]);
    let head = shows(&lab, "fn rates() { round() }\n");
    let (key, item, branch) = stopped(&lab, 291);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let offered = json!({
        "pr": PULL, "title": "Round the rates", "author": "alice", "branch": "alice/rates",
        "base": "main", "head": head, "is_own": true, "is_draft": false, "is_fork": false,
    });
    let here = json!({
        "branches": ["main", "release/2"], "all_branches": true,
        "runs": [{"run": key, "item": item, "branch": branch}], "all_runs": true,
    });
    let with = |pulls: Value| {
        let mut starts = here.clone();
        starts["pulls"] = pulls;
        json!({"starts": starts})
    };
    let all = json!({"want": "starts"});
    let listed = json!({"listed": {"pulls": [offered], "rest": "nothing"}});
    assert_eq!(answer(&browser, &all), with(listed));

    fs::write(lab.bin.join("state"), "CLOSED").unwrap();
    let pause = lab.bin.join("pause-pr-read");
    fs::write(&pause, "").unwrap();
    let named = placed(&browser, &json!({"want": "starts", "search": "#12"}));
    until("GitHub is asked", || lab.bin.join("reading-pr").exists());
    let files = answer(&browser, &json!({"want": "files"}));
    assert!(files["files"]["names"].is_array(), "{files}");
    fs::remove_file(&pause).unwrap();
    let mut closed = offered.clone();
    closed["why_not"] = json!("It was closed.");
    let listed = json!({"listed": {"pulls": [closed], "rest": "nothing"}});
    assert_eq!(answer_to(&browser, &named), with(listed));

    fs::write(lab.bin.join("signed-out"), "").unwrap();
    let told = answer(&browser, &all);
    let why = told["starts"]["pulls"]["unread"]["why"].clone();
    assert!(why.as_str().unwrap().contains("not signed in"), "{told}");
    assert_eq!(told, with(json!({"unread": {"why": why}})));
}

#[test]
fn a_run_asked_for_from_a_pull_request_works_in_it_or_beside_it_as_the_order_says() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    shows(&lab, "fn rates() { round() }\n");
    // The branch has the fix by the time the second run begins there.
    let more = "echo 'fn more() {}' > more.rs\n";
    fs::write(lab.bin.join("does-2"), more).unwrap();
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    for (number, way, opened) in [(292, "go_on", 0), (293, "beside", 1)] {
        let (_, item) = new_item(&lab, number);
        let shown = git(&lab.remote(), &["rev-parse", "refs/heads/alice/rates"]);
        let shown = shown.trim();
        // GitHub has this ref follow the branch by itself.
        let of_the_pull = ["update-ref", "refs/pull/12/head", shown];
        git(&lab.remote(), &of_the_pull);
        let mut order = start_of(&browser, item, &[]);
        order["from"] = json!({"pull": {"pr": PULL, "head": shown, "way": way}});
        ask(&browser, &order);
        let key = listener.started(item);
        until("the work waits for its person", || {
            stands(&lab, item, &key) == Some(RunState::WaitingForPerson)
        });
        assert!(has_the_fix(&lab, shown), "{way}");
        assert_eq!(lab.creates(), opened, "{way}");
    }
}

/// The run spent its rounds with work that its pull request does not show.
#[test]
fn a_run_publishes_moves_its_pull_request_and_goes_on_from_others_when_that_is_ordered() {
    let lab = watched("rounds = 1", "");
    let _ends = Ends(&lab);
    release_begins(&lab);
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    let mended = "fn refund() { skip_zero(); receipt() }\n";
    fs::write(lab.bin.join("writes-2"), mended).unwrap();
    fs::write(lab.bin.join("finds-2"), REVISE).unwrap();
    let (reference, item) = new_item(&lab, 294);
    let key = Lab::key(&lab.yw(&["run", &reference]));
    let branch = lab.branch(&reference);
    let shown = || git(&lab.remote(), &["rev-parse", &branch]);
    let left = git(&lab.api, &["rev-parse", &branch]);
    assert_ne!(shown(), left);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let driver = lab.journal(&key).with_file_name("driver");
    let mut ordered = |order: Value, says: &str| {
        until("the run waits with nobody at it", || {
            stands(&lab, item, &key) == Some(RunState::WaitingForPerson)
                && fs::File::open(&driver).unwrap().try_lock_shared().is_ok()
        });
        ask(&browser, &order);
        let said = listener.says(&format!("run {key} {says}"));
        assert!(said.ends_with('.'), "{said}");
    };

    ordered(json!({"kind": "publish", "run": key}), "has what it left");
    until("its work is shown", || shown() == left);

    let to_release = json!({"kind": "retarget", "run": key, "base": "release/2"});
    ordered(to_release, "takes its pull request to release/2");
    until("it goes there", || goes_into(&lab) == "release/2");

    let reviews = lab.calls("review");
    let theirs = by_hand(&lab, &reference, "one.rs");
    let from_theirs = json!({"kind": "go_on_from", "run": key, "head": theirs});
    ordered(from_theirs, &format!("goes on from commit {theirs}"));
    until("their commit is looked at", || {
        lab.calls("review") > reviews
    });
}
