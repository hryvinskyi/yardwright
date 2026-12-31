//! `yw candidate`: what a person and a program learn of changes that are to go out together.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::support::{API_REMOTE, Setup, git, json as answer, make_checkout, status, text, write};

/// A checkout whose file of candidates names `test`, and whose changes are listed in a file of it.
struct Bench {
    place: TempDir,
    checkout: PathBuf,
}

impl Bench {
    /// One where nobody is signed in and no server answers.
    fn new() -> Self {
        let place = tempfile::tempdir().unwrap();
        let checkout = place.path().join("widgets");
        let nobody = yw_test_server::unreachable().unwrap();
        make_checkout(&checkout, &nobody, "acme", Some("api"), API_REMOTE);
        let bench = Self { place, checkout };
        write_scenario(&bench.checkout);
        bench
    }

    fn yw(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut yw = Command::new(env!("CARGO_BIN_EXE_yw"));
        yw.current_dir(&self.checkout)
            .env("HOME", self.place.path())
            .env("YW_CONFIG_DIR", self.place.path().join("config"))
            .env("YW_STATE_DIR", self.place.path().join("state"))
            .env_remove("YW_TOKEN")
            .env_remove("DIBS_TOKEN")
            .args(args);
        yw
    }
}

/// Has the candidate `test` be checked by the command `tests` alone.
fn check_by(checkout: &Path, tests: &str) {
    let file = format!(
        "[[candidates]]\nname = \"test\"\nbase = \"main\"\nrecipient = \"staging\"\n\
         [candidates.changes]\ncommand = \"cat .git/changes.json\"\n\
         [[candidates.checks]]\nname = \"tests\"\ncommand = '''{tests}'''\n"
    );
    write(checkout, ".git/yw/release.toml", &file);
}

/// Fails where the changes `totals` and `taxes` are both there.
const NOT_BOTH: &str =
    "if test -e totals.txt && test -e taxes.txt; then echo totals differ; exit 1; fi";

/// Three changes that know nothing of each other, all listed: `rates`, `totals` and `taxes`.
fn three_changes(checkout: &Path) {
    let listed = ["rates", "totals", "taxes"].map(|name| {
        let revision = change(checkout, name, "main");
        json!({"id": name, "revision": revision})
    });
    list(checkout, &json!(listed));
}

/// Whether `path` was there before a minute was over.
pub fn appears(path: &Path) -> bool {
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(60) {
        if path.exists() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}

fn write_scenario(checkout: &Path) {
    let file = "\
        [[candidates]]\nname = \"test\"\nbase = \"main\"\nrecipient = \"staging\"\ntimeout = \"90m\"\n\
        [candidates.changes]\ncommand = \"cat .git/changes.json\"\n\
        [[candidates.prepare]]\nname = \"install\"\ncommand = \"touch prepared\"\n\
        [[candidates.checks]]\nname = \"lint\"\ncommand = \"touch checked\"\n\
        [[candidates.checks]]\nname = \"tests\"\ncommand = \"touch checked\"\n\
        [[candidates]]\nname = \"by hand\"\nbase = \"main\"\nrecipient = \"staging\"\n\
        [[candidates.checks]]\nname = \"tests\"\ncommand = \"touch checked\"\n";
    write(checkout, ".git/yw/release.toml", file);
}

/// Has the project list `changes`.
pub fn list(checkout: &Path, changes: &Value) {
    let listed = json!({ "changes": changes }).to_string();
    write(checkout, ".git/changes.json", &listed);
}

/// A branch from `start` with one commit, and that commit.
pub fn change(checkout: &Path, branch: &str, start: &str) -> String {
    git(checkout, &["checkout", "-q", "-b", branch, start]);
    write(checkout, &format!("{branch}.txt"), "new\n");
    git(checkout, &["add", "--all"]);
    git(
        checkout,
        &["commit", "-q", "-m", &format!("Bring {branch}")],
    );
    let at = git(checkout, &["rev-parse", "HEAD"]).trim().to_owned();
    git(checkout, &["checkout", "-q", "main"]);
    at
}

#[test]
fn a_person_sees_what_would_go_out_in_which_order_and_nothing_is_done_yet() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    let main = git(dir, &["rev-parse", "main"]).trim().to_owned();
    let totals = change(dir, "totals", "main");
    change(dir, "duties", "totals");
    let taxes = change(dir, "taxes", "duties");
    let rates = change(dir, "rates", "main");
    list(
        dir,
        &json!([
            {"id": "#13", "revision": taxes, "title": "Taxes of a cart"},
            {"id": "#12", "revision": totals, "needs": ["#11"]},
            {"id": "#11", "revision": main},
            {"id": "#14", "revision": rates},
        ]),
    );
    let before = git(dir, &["for-each-ref"]);
    let show = ["candidate", "show", "test", "--without", "#14"];
    let shown = bench.yw(&show);
    assert_eq!(status(&shown), 0);
    let told = bench.yw(&[&show[..], &["--json"]].concat());
    let candidate = answer(&told);
    let id = candidate["id"].as_str().unwrap();
    let short = |whole: &str| whole.chars().take(12).collect::<String>();
    let (id, on) = (short(id), short(&main));
    let (first, second) = (short(&totals), short(&taxes));
    let expected = format!(
        "test {id} for staging, on main at {on}:\n\
         1. #12 at {first} (adds 1 commit): Bring totals\n   needs #11 (the list of changes says so)\n\
         2. #13 at {second} (adds 2 commits): Taxes of a cart\n   needs #12 (git: its history holds the other)\n\
         In the base already:\n   #11 at {on}: start\n\
         Left out: #14\n\
         Made ready by: install\nChecked by: lint, tests\nAt most: 25 trials in 90 minutes\n\
         No change names its work item, so what blocks them there is not known.\n\
         Nothing was joined or checked: yw candidate check does that.\n"
    );
    assert_eq!(text(&shown.stdout), expected);
    let one = |name: &str, revision: &str, adds: u32, title: &str, needs: Value| json!({"name": name, "revision": revision, "adds": adds, "title": title, "item": null, "needs": needs});
    let by_list = json!([{"change": "#11", "known_from": "the list of changes says so"}]);
    let by_git = json!([{"change": "#12", "known_from": "git: its history holds the other"}]);
    assert_eq!(
        candidate,
        json!({
            "name": "test",
            "id": candidate["id"],
            "recipient": "staging",
            "base": {"name": "main", "revision": main},
            "changes": [
                one("#12", &totals, 1, "Bring totals", by_list),
                one("#13", &taxes, 2, "Taxes of a cart", by_git),
            ],
            "in_base": [one("#11", &main, 0, "start", json!([]))],
            "left_out": [{"name": "#14", "commits": 1, "still_in": 0, "brought_by": []}],
            "blockers_read": "no_items",
            "prepare": ["install"],
            "checks": ["lint", "tests"],
            "most_trials": 25,
            "most_seconds": 5400,
        })
    );
    assert_eq!(git(dir, &["for-each-ref"]), before);
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
    assert!(!bench.place.path().join("widgets-runs").exists());
}

#[test]
fn all_that_keeps_changes_from_being_joined_is_told_at_once() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    let totals = change(dir, "totals", "main");
    let taxes = change(dir, "taxes", "totals");
    let listed = json!([
        {"id": "#12", "revision": totals},
        {"id": "#13", "revision": taxes, "needs": ["#15"]},
    ]);
    list(dir, &listed);
    let shown = bench.yw(&["candidate", "show", "test", "--without", "#12"]);
    assert_eq!(status(&shown), 2);
    let said = text(&shown.stderr);
    for reason in [
        "#13 needs #12, which is left out",
        "#13 needs #15, which none of the changes brings",
    ] {
        assert!(said.contains(reason), "{said}");
    }
}

#[test]
fn a_person_is_told_which_commits_of_a_change_left_out_go_out_with_another() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    change(dir, "totals", "main");
    let taxes = change(dir, "taxes", "totals");
    // The one that the taxes were begun on has grown since.
    let grown = change(dir, "totals-grown", "totals");
    let rates = change(dir, "rates", "main");
    list(
        dir,
        &json!([
            {"id": "#12", "revision": grown},
            {"id": "#13", "revision": taxes},
            {"id": "#14", "revision": rates},
        ]),
    );
    let show = ["candidate", "show", "test", "--without", "#12"];
    let said = text(&bench.yw(&show).stdout);
    let told = "Left out: #12\n   1 of the 2 commits of #12 goes out with #13\n";
    assert!(said.contains(told), "{said}");
    let shown = answer(&bench.yw(&[&show[..], &["--json"]].concat()));
    let brought = json!([{"name": "#12", "commits": 2, "still_in": 1, "brought_by": ["#13"]}]);
    assert_eq!(shown["left_out"], brought);
}

#[test]
fn a_person_can_name_the_changes_and_is_told_what_is_not_said_anywhere() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    let totals = change(dir, "totals", "main");
    let named = ["candidate", "show", "by hand", "--change", "totals"];
    let shown = answer(&bench.yw(&[&named[..], &["--json"]].concat()));
    assert_eq!(shown["changes"][0]["name"], "totals");
    assert_eq!(shown["changes"][0]["revision"], json!(totals));

    let refused = |args: &[&str], reason: &str| {
        let shown = bench.yw(&[&["candidate", "show"], args].concat());
        assert_eq!(status(&shown), 2, "{args:?}");
        let said = text(&shown.stderr);
        assert!(said.contains(reason), "{said}");
    };
    refused(&["by hand"], "Name each with --change.");
    refused(&["by hand", "--change", "gone"], "gone is no commit here");
    refused(&["live"], "It has: test, by hand.");
    list(dir, &json!([{"id": "#12", "revision": "main"}]));
    refused(&["test"], "a revision is the full name of a commit");
    list(dir, &json!([]));
    refused(&["test"], "there is no change to join");
    let file = dir.join(".git/yw/release.toml");
    let since_a_tag = fs::read_to_string(&file).unwrap();
    let since_a_tag = since_a_tag.replace("base = \"main\"", "base_tag = \"v*\"");
    fs::write(&file, since_a_tag).unwrap();
    refused(&["test"], "there is no change to join");
    fs::remove_file(file).unwrap();
    refused(
        &["test"],
        ".git/yw/release.toml. It says what changes are joined to",
    );
}

#[test]
fn a_change_waits_for_the_items_that_block_its_own() {
    let setup = Setup::new();
    let dir = setup.checkout("api", Some("api"), API_REMOTE);
    write_scenario(&dir);
    let bob = |args: &[&str]| setup.yw(&setup.bob, &dir).args(args).output().unwrap();
    let done = |args: &[&str]| assert_eq!(status(&bob(args)), 0, "{args:?}");
    done(&["new", "gh:acme/api#1", "--title", "Totals of a cart"]);
    done(&["new", "gh:acme/api#2", "--title", "Taxes of a cart"]);
    done(&[
        "dep",
        "add",
        "gh:acme/api#2",
        "--blocked-by",
        "gh:acme/api#1",
    ]);
    let totals = change(&dir, "totals", "main");
    let taxes = change(&dir, "taxes", "main");
    let of_taxes = json!({"id": "#13", "revision": taxes, "item": "gh:acme/api#2"});
    let of_totals = json!({"id": "#12", "revision": totals, "item": "gh:acme/api#1"});
    let show = ["candidate", "show", "test", "--json"];

    list(&dir, &json!([of_taxes]));
    let held = bob(&show);
    assert_eq!(status(&held), 2);
    let said = text(&held.stderr);
    let reason = "#13 needs item gh:acme/api#1, Totals of a cart, which none of the changes brings \
                  (item gh:acme/api#2 waits for item gh:acme/api#1)";
    assert!(said.contains(reason), "{said}");

    list(&dir, &json!([of_taxes, of_totals]));
    let both = answer(&bob(&show));
    assert_eq!(both["blockers_read"], "all");
    assert_eq!(both["changes"][0]["name"], "#12");
    let from_items = "item gh:acme/api#2 waits for item gh:acme/api#1";
    let needs = json!([{"change": "#12", "known_from": from_items}]);
    assert_eq!(both["changes"][1]["needs"], needs);

    let on_totals = change(&dir, "on-totals", "totals");
    let on_totals = json!({"id": "#13", "revision": on_totals, "item": "gh:acme/api#2"});
    list(&dir, &json!([on_totals, of_totals]));
    let known_from = format!("git: its history holds the other; {from_items}");
    let needs = json!([{"change": "#12", "known_from": known_from}]);
    assert_eq!(answer(&bob(&show))["changes"][1]["needs"], needs);

    let nowhere = json!({"id": "#14", "revision": totals, "item": "gh:acme/api#9"});
    list(&dir, &json!([nowhere]));
    let unknown = bob(&show);
    assert_eq!(status(&unknown), 2);
    let said = text(&unknown.stderr);
    assert!(
        said.contains("the item gh:acme/api#9, which the project does not have"),
        "{said}"
    );

    done(&["claim", "gh:acme/api#1"]);
    done(&["done", "gh:acme/api#1"]);
    list(&dir, &json!([of_taxes]));
    let alone = answer(&bob(&show));
    assert_eq!(alone["changes"][0]["needs"], json!([]));
}

#[test]
fn a_server_that_cannot_say_what_blocks_the_items_stops_it() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    let totals = change(dir, "totals", "main");
    let of_item = json!({"id": "#12", "revision": totals, "item": "gh:acme/api#1"});
    list(dir, &json!([of_item]));
    let mut show = bench.command(&["candidate", "show", "test"]);
    let away = show.env("YW_TOKEN", "yw_made-up").output().unwrap();
    assert_eq!(status(&away), 3);
}

#[test]
fn a_check_names_the_changes_that_fail_only_together_and_how_to_see_it_and_go_on() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    check_by(dir, NOT_BOTH);
    three_changes(dir);
    let branches = git(dir, &["for-each-ref", "refs/heads"]);
    let checked = bench.yw(&["candidate", "check", "test", "--json"]);
    assert_eq!(status(&checked), 1, "{}", text(&checked.stderr));
    let report = answer(&checked);
    assert_eq!(report["verdict"]["kind"], "broken");
    assert_eq!(
        report["verdict"]["found"]["changes"],
        json!(["totals", "taxes"])
    );
    assert_eq!(report["is_minimal"], true);
    let trials = report["trials"].as_array().unwrap();
    for alone in ["totals", "taxes"] {
        let mut tried = trials.iter();
        let trial = tried
            .find(|trial| trial["changes"] == json!([alone]))
            .unwrap();
        assert_eq!(trial["outcome"]["steps"][0]["end"]["kind"], "passed");
    }
    let outputs = Path::new(report["outputs"].as_str().unwrap());
    let output = trials[0]["outcome"]["steps"][0]["output"].as_str().unwrap();
    assert_eq!(
        fs::read_to_string(outputs.join(output)).unwrap(),
        "totals differ\n"
    );

    assert_eq!(git(dir, &["for-each-ref", "refs/heads"]), branches);
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
    assert_eq!(git(dir, &["worktree", "list"]).lines().count(), 1);
    let id = report["candidate"]["id"].as_str().unwrap();
    let held = format!("refs/yw/candidates/{id}/minimal");
    let files = git(dir, &["ls-tree", "--name-only", &held]);
    assert!(
        files.contains("totals.txt") && files.contains("taxes.txt"),
        "{files}"
    );
    assert!(!files.contains("rates.txt"), "{files}");

    let short: String = id.chars().take(8).collect();
    let again = bench.yw(&["candidate", "report", &short, "--json"]);
    assert_eq!(answer(&again), report);
    let told = text(&bench.yw(&["candidate", "report", &short]).stdout);
    assert!(
        told.contains("totals, taxes make 'tests' fail together. None of them can be left out")
    );
    assert!(told.contains("   | totals differ\n"), "{told}");
    let excerpts = |told: &str| {
        told.matches("The end of what 'tests' printed in trial")
            .count()
    };
    assert_eq!(excerpts(&told), 2, "{told}");
    let record = outputs.with_file_name("candidate.json");
    let kept = fs::read_to_string(&record).unwrap();
    let mut silent: Value = serde_json::from_str(&kept).unwrap();
    let last = silent["trials"].as_array_mut().unwrap().last_mut().unwrap();
    last["outcome"] = json!({"kind": "no_answer", "why": "the time was up"});
    fs::write(&record, silent.to_string()).unwrap();
    let told = text(&bench.yw(&["candidate", "report", &short]).stdout);
    assert_eq!(excerpts(&told), 2, "{told}");
    fs::write(&record, kept).unwrap();
    let notes = bench.yw(&["candidate", "report", &short, "--notes"]);
    let warned = text(&notes.stderr);
    assert!(
        warned.contains("did not pass: broken by totals, taxes"),
        "{warned}"
    );

    let by_hand = report["reproduce"].as_array().unwrap().iter();
    let by_hand: Vec<&str> = by_hand.map(|line| line.as_str().unwrap()).collect();
    let mut shell = Command::new("sh");
    let seen = shell.current_dir(dir).args(["-c", &by_hand.join(" && ")]);
    let seen = seen.output().unwrap();
    assert_eq!(status(&seen), 1, "{}", text(&seen.stderr));
    assert!(text(&seen.stdout).ends_with("totals differ\n"));

    let without = "yw candidate check test --without taxes";
    assert_eq!(report["next"]["without"][1], without);
    let rest: Vec<&str> = without.split(' ').skip(1).collect();
    assert_eq!(status(&bench.yw(&rest)), 0);
    let listed = answer(&bench.yw(&["candidate", "list", "--json"]));
    let kinds = listed["candidates"].as_array().unwrap().iter();
    let kinds: Vec<&Value> = kinds.map(|one| &one["verdict"]["kind"]).collect();
    assert_eq!(kinds, ["broken", "passed"]);
}

#[test]
fn a_repository_that_keeps_its_settings_in_the_older_place_goes_on_to_find_them_there() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    check_by(dir, NOT_BOTH);
    three_changes(dir);
    fs::rename(dir.join(".git/yw"), dir.join(".git/dibs")).unwrap();
    assert_eq!(status(&bench.yw(&["candidate", "check", "test"])), 1);
    assert_eq!(status(&bench.yw(&["candidate", "show", "test"])), 0);
    assert!(!dir.join(".git/yw").exists());
}

#[test]
fn a_result_is_told_also_when_its_commits_cannot_be_kept() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    check_by(dir, NOT_BOTH);
    three_changes(dir);
    let shown = answer(&bench.yw(&["candidate", "show", "test", "--json"]));
    let in_the_way = format!("refs/yw/candidates/{}", shown["id"].as_str().unwrap());
    git(dir, &["update-ref", &in_the_way, "main"]);
    let checked = bench.yw(&["candidate", "check", "test", "--json"]);
    assert_eq!(status(&checked), 1);
    assert_eq!(answer(&checked)["is_minimal"], true);
    let said = text(&checked.stderr);
    assert!(said.contains("warning: "), "{said}");
}

#[test]
fn a_check_that_was_broken_off_leaves_no_tree_and_goes_on_where_it_was() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    let place = bench.place.path();
    let hold = |run: u32| place.join(format!("hold-{run}"));
    let begun = |run: u32| place.join(format!("begun-{run}"));
    let at = place.display();
    check_by(
        dir,
        &format!(
            "echo run >> {at}/ran; run=$(($(wc -l < {at}/ran)))\n\
             while test -e {at}/hold-$run; do touch {at}/begun-$run; sleep 0.05; done\n{NOT_BOTH}"
        ),
    );
    three_changes(dir);
    let branches = git(dir, &["for-each-ref", "refs/heads"]);
    let trees = || git(dir, &["worktree", "list"]).lines().count();
    let start = |args: &[&str]| -> Child {
        let mut check = bench.command(&[&["candidate", "check", "test"], args].concat());
        let quiet = check.stdout(Stdio::null()).stderr(Stdio::null());
        quiet.spawn().unwrap()
    };
    fs::write(hold(2), "").unwrap();
    fs::write(hold(4), "").unwrap();

    let mut killed = start(&[]);
    assert!(appears(&begun(2)));
    let other = bench.yw(&["candidate", "check", "test"]);
    assert_eq!(status(&other), 1);
    assert!(text(&other.stderr).contains("is being checked"));
    killed.kill().unwrap();
    killed.wait().unwrap();
    fs::remove_file(hold(2)).unwrap();
    assert_eq!(trees(), 2);

    let mut stopped = start(&["--continue"]);
    // By then no trial to come joins all of the changes again.
    assert!(appears(&begun(4)));
    let ask = ["-TERM", &stopped.id().to_string()].map(str::to_owned);
    assert!(Command::new("kill").args(ask).status().unwrap().success());
    assert_eq!(stopped.wait().unwrap().code(), Some(3));
    fs::remove_file(hold(4)).unwrap();
    assert_eq!(trees(), 1);
    git(dir, &["gc", "-q", "--prune=now"]);

    let ended = bench.yw(&["candidate", "check", "test", "--continue", "--json"]);
    assert_eq!(status(&ended), 1);
    let report = answer(&ended);
    assert_eq!(report["is_minimal"], true);
    let id = report["candidate"]["id"].as_str().unwrap();
    let held = git(
        dir,
        &["rev-parse", &format!("refs/yw/candidates/{id}/whole")],
    );
    assert_eq!(report["commit"], held.trim());
    let runs = fs::read_to_string(place.join("ran"))
        .unwrap()
        .lines()
        .count();
    assert_eq!(runs, report["trials"].as_array().unwrap().len() + 2);
    assert_eq!(trees(), 1);
    assert_eq!(git(dir, &["for-each-ref", "refs/heads"]), branches);
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
}

#[test]
fn a_check_that_goes_on_once_a_program_is_there_forgets_the_trials_without_it() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    let place = bench.place.path();
    let at = place.display();
    check_by(
        dir,
        &format!(
            "test -e {at}/installed || exit 127\n\
             while test -e {at}/hold && test -e {at}/begun; do touch {at}/held; sleep 0.05; done\n\
             touch {at}/begun\n{NOT_BOTH}"
        ),
    );
    three_changes(dir);
    let without = bench.yw(&["candidate", "check", "test", "--json"]);
    assert_eq!(answer(&without)["verdict"]["kind"], "no_answer");

    fs::write(place.join("installed"), "").unwrap();
    fs::write(place.join("hold"), "").unwrap();
    let go_on = ["candidate", "check", "test", "--continue", "--json"];
    let mut going_on = bench.command(&go_on);
    let quiet = going_on.stdout(Stdio::null()).stderr(Stdio::null());
    let mut stopped = quiet.spawn().unwrap();
    // The first trial with it ended by then, and the second did not.
    assert!(appears(&place.join("held")));
    let ask = ["-TERM", &stopped.id().to_string()].map(str::to_owned);
    assert!(Command::new("kill").args(ask).status().unwrap().success());
    assert_eq!(stopped.wait().unwrap().code(), Some(3));
    fs::remove_file(place.join("hold")).unwrap();

    let report = answer(&bench.yw(&go_on));
    assert_eq!(report["verdict"]["kind"], "broken", "{report}");
    assert_eq!(report["is_minimal"], true);
}

#[test]
fn a_check_that_tells_nothing_of_the_changes_says_so() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    three_changes(dir);
    let once = bench.place.path().join("once").display().to_string();
    let unsteady = format!("test -e {once} || {{ touch {once}; exit 1; }}");
    for (tests, exit, kind) in [
        ("exit 1", 1, "base_fails"),
        ("no-such-program", 3, "no_answer"),
        (unsteady.as_str(), 1, "unsteady"),
    ] {
        check_by(dir, tests);
        let checked = bench.yw(&["candidate", "check", "test", "--json"]);
        assert_eq!(status(&checked), exit, "{tests}");
        assert_eq!(answer(&checked)["verdict"]["kind"], kind);
    }
}

#[test]
fn what_a_newer_yw_wrote_of_a_candidate_is_left_as_it_is() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    check_by(dir, "true");
    three_changes(dir);
    let check = ["candidate", "check", "test", "--json"];
    let id = answer(&bench.yw(&check))["candidate"]["id"].clone();
    let id = id.as_str().unwrap();
    let kept = bench.place.path().join("state/candidates");
    let repository = fs::read_dir(kept).unwrap().next().unwrap().unwrap();
    let record = repository.path().join(id).join("candidate.json");
    let newer = r#"{"version": 2, "tree": {}}"#;
    fs::write(&record, newer).unwrap();
    for args in [
        &check[..3],
        &["candidate", "report", id],
        &["candidate", "remove", id],
    ] {
        let refused = bench.yw(args);
        assert_eq!(status(&refused), 2, "{args:?}");
        assert!(text(&refused.stderr).contains("checked by a newer yw"));
    }
    let listed = answer(&bench.yw(&["candidate", "list", "--json"]));
    assert_eq!(
        listed["candidates"][0]["unread"],
        "it was written down by a newer yw"
    );
    assert_eq!(fs::read_to_string(&record).unwrap(), newer);
}

#[test]
fn the_items_of_the_changes_that_break_a_candidate_are_told_once_and_not_what_was_printed() {
    let setup = Setup::new();
    let dir = setup.checkout("api", Some("api"), API_REMOTE);
    let printing =
        "test -e totals.txt && test -e taxes.txt || exit 0; printf 'in %s' private; exit 1";
    check_by(&dir, printing);
    let bob = |args: &[&str]| setup.yw(&setup.bob, &dir).args(args).output().unwrap();
    let items = ["gh:acme/api#1", "gh:acme/api#2", "gh:acme/api#3"];
    for item in items {
        assert_eq!(
            status(&bob(&["new", item, "--title", "Prices of a cart"])),
            0
        );
    }
    let revisions = ["totals", "taxes", "rates"].map(|name| change(&dir, name, "main"));
    let [totals, taxes, rates] = &revisions;
    let of_totals = json!({"id": "totals", "revision": totals, "item": items[0]});
    let of_rates = json!({"id": "rates", "revision": rates, "item": items[2]});
    let tell = |of_taxes: Value| {
        list(&dir, &json!([of_totals, of_taxes, of_rates]));
        let checked = answer(&bob(&["candidate", "check", "test", "--json"]));
        assert_eq!(checked["is_minimal"], true);
        let line = checked["next"]["tell"].as_str().unwrap();
        let args: Vec<&str> = line.split(' ').skip(1).chain(["--json"]).collect();
        let told = bob(&args);
        assert_eq!(status(&told), 0, "{}", text(&told.stderr));
        let told = answer(&told);
        let notes = told["notes"].as_array().unwrap().iter();
        let notes = notes.map(|note| json!([note["changes"], note["existing"]]));
        (notes.collect::<Vec<Value>>(), told["nowhere"].clone())
    };
    let (notes, nowhere) = tell(json!({"id": "taxes", "revision": taxes}));
    assert_eq!(notes, [json!([["totals"], false])]);
    assert_eq!(nowhere, json!(["taxes"]));
    let (notes, nowhere) = tell(json!({"id": "taxes", "revision": taxes, "item": items[1]}));
    assert_eq!(
        notes,
        [json!([["totals"], true]), json!([["taxes"], false])]
    );
    assert_eq!(nowhere, json!([]));

    let notes_on = |item: &str| {
        let shown = answer(&bob(&["item", item, "--json"]));
        shown["context"]["notes"].as_array().unwrap().clone()
    };
    for item in &items[..2] {
        let notes = notes_on(item);
        assert_eq!(notes.len(), 1, "{notes:?}");
        let said = notes[0]["text"].as_str().unwrap();
        assert!(said.starts_with("These 2 changes make 'tests' fail together:\n- totals at "));
        assert!(
            said.contains(&format!("git merge --no-edit {taxes}\n")),
            "{said}"
        );
        assert!(
            said.contains(printing) && !said.contains("in private"),
            "{said}"
        );
    }
    assert_eq!(notes_on(items[2]), Vec::<Value>::new());
}

#[test]
fn a_change_that_the_base_disagrees_with_is_told_with_those_it_needs_and_the_files_on_one_line() {
    let setup = Setup::new();
    let dir = setup.checkout("api", Some("api"), API_REMOTE);
    check_by(&dir, "true");
    let bob = |args: &[&str]| setup.yw(&setup.bob, &dir).args(args).output().unwrap();
    let items = ["gh:acme/api#1", "gh:acme/api#2"];
    for item in items {
        let new = ["new", item, "--title", "Prices of a cart"];
        assert_eq!(status(&bob(&new)), 0);
    }
    let taxes = change(&dir, "taxes", "main");
    let rates = change(&dir, "rates", "main");
    let disputed = "a\u{1b}[31m\nb.txt";
    for (branch, start) in [("totals", "rates"), ("later", "main")] {
        git(&dir, &["checkout", "-q", "-b", branch, start]);
        write(&dir, disputed, branch);
        git(&dir, &["add", "--all"]);
        git(&dir, &["commit", "-q", "-m", branch]);
    }
    git(&dir, &["checkout", "-q", "main"]);
    git(&dir, &["merge", "-q", "--ff-only", "later"]);
    let totals = git(&dir, &["rev-parse", "totals"]).trim().to_owned();
    list(
        &dir,
        &json!([
            {"id": "#11", "revision": taxes},
            {"id": "#12", "revision": rates, "item": items[0]},
            {"id": "#13", "revision": totals, "item": items[1]},
        ]),
    );
    let checked = bob(&["candidate", "check", "test"]);
    assert_eq!(status(&checked), 1);
    let (told, heard) = (text(&checked.stdout), text(&checked.stderr));
    let does = "#13 does not join the base with #12, which it needs";
    assert!(told.contains(&format!("\n{does}. ")), "{told}");
    let files = "#13 does not join those before it: they disagree on a [31m b.txt\n";
    let tried = format!("trial 2: #12, #13\nyw:   {files}");
    assert!(heard.contains(&tried), "{heard}");
    assert!(told.contains(files), "{told}");
    assert!(!format!("{told}{heard}").contains('\u{1b}'));

    let line = told.lines().last().unwrap().trim();
    let line: Vec<&str> = line.split(' ').skip(1).collect();
    assert_eq!(status(&bob(&line)), 0, "{line:?}");
    let shown = answer(&bob(&["item", items[0], "--json"]));
    let said = shown["context"]["notes"][0]["text"].as_str().unwrap();
    assert!(said.starts_with(&format!("{does}:\n- #12 at ")), "{said}");
    let needed = "(here because another one needs it)\n- #13 at ";
    assert!(said.contains(needed), "{said}");
    assert!(said.contains("Without #13 the failure is gone."), "{said}");
}

#[test]
fn nothing_is_told_where_no_change_is_to_blame_or_none_names_its_item() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    three_changes(dir);
    for (tests, why) in [
        ("true", "No changes were found that break this candidate"),
        (
            NOT_BOTH,
            "None of the changes that break this candidate names its work item",
        ),
    ] {
        check_by(dir, tests);
        let report = answer(&bench.yw(&["candidate", "check", "test", "--json"]));
        assert_eq!(report["next"]["tell"], Value::Null);
        let id = report["candidate"]["id"].as_str().unwrap();
        let refused = bench.yw(&["candidate", "tell", id]);
        assert_eq!(status(&refused), 1);
        let said = text(&refused.stderr);
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn a_candidate_is_removed_with_all_that_was_kept_of_it_and_nothing_of_the_persons() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    three_changes(dir);
    check_by(dir, "true");
    let other = answer(&bench.yw(&["candidate", "check", "test", "--json"]));
    let kept = git(dir, &["for-each-ref"]);
    check_by(dir, NOT_BOTH);
    let check = ["candidate", "check", "test", "--json"];
    let report = answer(&bench.yw(&check));
    let id = report["candidate"]["id"].as_str().unwrap();
    let place = Path::new(report["outputs"].as_str().unwrap())
        .parent()
        .unwrap();
    let remove = ["candidate", "remove", id];
    assert_eq!(status(&bench.yw(&remove)), 0);
    assert!(!place.exists());
    assert_eq!(git(dir, &["for-each-ref"]), kept);
    let listed = answer(&bench.yw(&["candidate", "list", "--json"]));
    let left = listed["candidates"].as_array().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["id"], other["candidate"]["id"]);
    assert_eq!(status(&bench.yw(&remove)), 2);

    bench.yw(&check);
    fs::write(place.join("candidate.json"), "{").unwrap();
    let refused = bench.yw(&check);
    assert_eq!(status(&refused), 2);
    let said = text(&refused.stderr);
    let way_on = said.split("yw candidate remove ").nth(1).unwrap();
    let short = way_on.split(' ').next().unwrap();
    assert_eq!(status(&bench.yw(&["candidate", "remove", short])), 0);
    assert_eq!(status(&bench.yw(&check)), 1);
}

#[test]
fn the_changes_of_a_candidate_are_listed_for_a_release_as_they_are_called() {
    let setup = Setup::new();
    let dir = setup.checkout("api", Some("api"), API_REMOTE);
    check_by(&dir, "true");
    let bob = |args: &[&str]| setup.yw(&setup.bob, &dir).args(args).output().unwrap();
    let new = ["new", "gh:acme/api#1", "--title", "Totals of a cart"];
    assert_eq!(status(&bob(&new)), 0);
    let totals = change(&dir, "totals", "main");
    let taxes = change(&dir, "taxes", "main");
    let title = "- Sums of <b> and snake_case";
    let of_totals = json!({"id": "#12", "revision": totals, "item": new[1], "title": title});
    let of_taxes = json!({"id": "#13", "revision": taxes, "title": "10. Taxes 2.0"});
    list(&dir, &json!([of_totals, of_taxes]));
    let checked = answer(&bob(&["candidate", "check", "test", "--json"]));
    let id = checked["candidate"]["id"].as_str().unwrap();
    let notes = bob(&["candidate", "report", id, "--notes"]);
    let expected = "- \\- Sums of \\<b\\> and snake\\_case (gh:acme/api#1)\n- 10\\. Taxes 2.0\n";
    assert_eq!(text(&notes.stdout), expected);
    assert_eq!(text(&notes.stderr), "");
}
