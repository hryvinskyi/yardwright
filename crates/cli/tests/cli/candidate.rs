//! `yw candidate`: what a person and a program learn of changes that are to go out together.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
fn list(checkout: &Path, changes: &Value) {
    let listed = json!({ "changes": changes }).to_string();
    write(checkout, ".git/changes.json", &listed);
}

/// A branch from `start` with one commit, and that commit.
fn change(checkout: &Path, branch: &str, start: &str) -> String {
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
    let taxes = change(dir, "taxes", "totals");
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
         1. #12 at {first}: Bring totals\n   needs #11 (the list of changes says so)\n\
         2. #13 at {second}: Taxes of a cart\n   needs #12 (git: its history holds the other)\n\
         In the base already:\n   #11 at {on}: start\n\
         Left out: #14\n\
         Made ready by: install\nChecked by: lint, tests\nAt most: 25 trials in 90 minutes\n\
         No change names its work item, so what blocks them there is not known.\n\
         Nothing was joined or checked.\n"
    );
    assert_eq!(text(&shown.stdout), expected);
    let one = |name: &str, revision: &str, title: &str, needs: Value| json!({"name": name, "revision": revision, "title": title, "item": null, "needs": needs});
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
                one("#12", &totals, "Bring totals", by_list),
                one("#13", &taxes, "Taxes of a cart", by_git),
            ],
            "in_base": [one("#11", &main, "start", json!([]))],
            "left_out": ["#14"],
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
    std::fs::remove_file(dir.join(".git/yw/release.toml")).unwrap();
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
