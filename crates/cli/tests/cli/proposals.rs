//! `yw candidate propose` and what people decide on a proposal, with a real server and real git.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::json;

use yw_test_server::two_repositories;

use crate::candidate::{change, list};
use crate::support::{API_REMOTE, Setup, git, json as answer, status, text, write};

/// The project of `Setup`, where `bob` checks candidates in a checkout and `alice`, an admin, has none.
struct Shop {
    setup: Setup,
    checkout: PathBuf,
}

impl Shop {
    /// One whose candidate `release` changes a migration, and whose program can do the `operations`.
    fn new(operations: &str) -> Self {
        let setup = Setup::new();
        let checkout = setup.checkout("api", Some("api"), API_REMOTE);
        let shop = Self { setup, checkout };
        let manifest = shop.program(operations);
        shop.release_by(&manifest, "true");
        shop
    }

    /// Puts a program beside the checkouts, and answers its manifest.
    fn program(&self, operations: &str) -> PathBuf {
        let folder = self.setup.elsewhere();
        let program = folder.join("deploy");
        fs::write(&program, "#!/bin/sh\nexit 1\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let manifest = folder.join("extension.toml");
        let known = format!(
            "contract = 1\nid = \"example.deploy\"\nversion = \"2.1.0\"\nprotocols = [1]\n\
             program = \"deploy\"\noperations = [{operations}]\n"
        );
        fs::write(&manifest, known).unwrap();
        manifest
    }

    /// Has the candidate `release` be checked by the command `tests` and published by the program of the
    /// `manifest`.
    fn release_by(&self, manifest: &Path, tests: &str) {
        let file = format!(
            "[[candidates]]\nname = \"release\"\nbase = \"main\"\nrecipient = \"production\"\n\
             [candidates.changes]\ncommand = \"cat .git/changes.json\"\n\
             [[candidates.checks]]\nname = \"tests\"\ncommand = \"{tests}\"\n\
             [candidates.publication]\nmanifest = \"{}\"\nway_back = \"Run ./rollback on the server.\"\n\
             [[candidates.publication.by_hand]]\nfiles = [\"rates*\"]\nwhat = \"Restore the snapshot.\"\n",
            manifest.display()
        );
        write(&self.checkout, ".git/yw/release.toml", &file);
    }

    fn bob(&self, args: &[&str]) -> Output {
        let mut yw = self.setup.yw(&self.setup.bob, &self.checkout);
        yw.args(args).output().unwrap()
    }

    fn alice(&self, args: &[&str]) -> Output {
        self.setup.run("alice", args)
    }

    /// Checks the candidate, and answers the beginning of its name.
    fn checked(&self) -> String {
        let checked = answer(&self.bob(&["candidate", "check", "release", "--json"]));
        let id = checked["candidate"]["id"].as_str().unwrap();
        id[..12].to_owned()
    }

    /// How many proposals the server has.
    fn proposed(&self) -> usize {
        let all = answer(&self.alice(&["candidate", "proposals", "--all", "--json"]));
        all["proposals"].as_array().unwrap().len()
    }
}

/// The exit status of a command that was refused, and the code.
fn refusal(output: &Output) -> (i32, String) {
    let code = answer(output)["error"]["code"].as_str().unwrap().to_owned();
    (status(output), code)
}

#[test]
fn whoever_approves_a_candidate_sees_all_of_it_first_and_it_is_theirs_to_say() {
    let shop = Shop::new("\"publish\", \"published\"");
    let main = git(&shop.checkout, &["rev-parse", "main"])
        .trim()
        .to_owned();
    let rates = change(&shop.checkout, "rates", "main");
    list(
        &shop.checkout,
        &json!([{"id": "#12", "revision": rates, "item": "gh:acme/api#12"}]),
    );
    let new = ["new", "gh:acme/api#12", "--title", "Rates of a cart"];
    assert_eq!(status(&shop.bob(&new)), 0);
    let id = shop.checked();
    let id = id.as_str();
    let propose = ["candidate", "propose", id, "--json"];
    let first = answer(&shop.bob(&propose));
    let second = answer(&shop.bob(&propose));
    assert_eq!(first["changed"], true);
    assert_eq!(second["changed"], false);
    assert_eq!(second["key"], first["key"]);

    let shown = shop.alice(&["candidate", "proposal", id]);
    let told = text(&shown.stdout);
    let (main, rates) = (&main[..12], &rates[..12]);
    for line in [
        format!("Candidate {id} (release) for production: waits to be approved\n"),
        format!("\nOn main at {main}, together {rates}:\n"),
        format!("\n1. #12 at {rates} (adds 1 commit): Bring rates (item gh:acme/api#12)\n"),
        "\nPublished by example.deploy 2.1.0\nWho may approve it: alice\n".to_owned(),
        "\nThe way back:\n  yw knows of no version that worked there before\n  \
         Run ./rollback on the server.\n  An older version does not take this back. By hand:\n    \
         Restore the snapshot.\n    - rates.txt (#12)\n"
            .to_owned(),
    ] {
        assert!(told.contains(&line), "{line} is not in {told}");
    }

    let approve = ["candidate", "approve", id, "--json"];
    let unasked = shop.alice(&approve);
    assert_eq!(refusal(&unasked), (2, "not_a_terminal".to_owned()));
    assert!(text(&unasked.stderr).contains("Restore the snapshot."));
    let agreed = [&approve[..], &["--yes"]].concat();
    let not_theirs = shop.bob(&agreed);
    assert_eq!(refusal(&not_theirs), (1, "not_an_approver".to_owned()));
    let open = answer(&shop.alice(&["candidate", "proposals", "--json"]));
    assert_eq!(open["proposals"][0]["state"], "waiting");
    let approved = answer(&shop.alice(&agreed));
    assert_eq!(approved["changed"], true);
    assert_eq!(approved["proposal"]["approved"]["by"], "alice");
    let once_more = shop.alice(&approve);
    assert_eq!(status(&once_more), 0, "{}", text(&once_more.stderr));
    assert_eq!(answer(&once_more)["changed"], false);
}

#[test]
fn a_candidate_that_was_declined_or_taken_back_is_proposed_anew() {
    let shop = Shop::new("\"publish\", \"published\"");
    let rates = change(&shop.checkout, "rates", "main");
    list(&shop.checkout, &json!([{"id": "#12", "revision": rates}]));
    let id = shop.checked();
    let id = id.as_str();
    let propose = || answer(&shop.bob(&["candidate", "propose", id, "--json"]));
    let first = propose();
    let decline = ["candidate", "decline", id, "Not before\nthe holidays."];
    assert_eq!(status(&shop.alice(&decline)), 0);
    let told = shop.bob(&["candidate", "proposal", id]);
    let told = text(&told.stdout);
    assert!(told.contains(": declined (alice, "), "{told}");
    assert!(told.contains("\n  Not before\n  the holidays.\n"), "{told}");
    let approve = ["candidate", "approve", id, "--yes", "--json"];
    let closed = shop.alice(&approve);
    assert_eq!(refusal(&closed), (1, "proposal_closed".to_owned()));

    let second = propose();
    assert_eq!(second["changed"], true);
    assert_ne!(second["key"], first["key"]);
    assert_eq!(status(&shop.alice(&approve)), 0);
    assert_eq!(status(&shop.bob(&["candidate", "withdraw", id])), 0);
    let left = shop.bob(&["candidate", "proposals"]);
    assert!(text(&left.stdout).starts_with("No candidate waits to be approved or published."));
    let unknown = shop.bob(&["candidate", "withdraw", "0123456789ab", "--json"]);
    assert_eq!(refusal(&unknown), (2, "no_such_proposal".to_owned()));
}

#[test]
fn only_what_passed_here_and_can_be_published_is_proposed() {
    let shop = Shop::new("\"publish\", \"published\"");
    let listed = ["rates", "totals"].map(|name| {
        let revision = change(&shop.checkout, name, "main");
        json!({"id": name, "revision": revision})
    });
    list(&shop.checkout, &json!(listed));
    let manifest = shop.program("\"publish\"");
    let refused = |id: &str| refusal(&shop.bob(&["candidate", "propose", id, "--json"]));
    shop.release_by(&manifest, "false");
    let failing = shop.checked();
    assert_eq!(refused(&failing), (1, "candidate_not_passed".to_owned()));

    shop.release_by(&manifest, "true");
    let passed = shop.checked();
    let half = shop.bob(&["candidate", "propose", &passed]);
    assert_eq!(status(&half), 2);
    let told = text(&half.stderr);
    assert!(told.contains("cannot publish"), "{told}");
    assert!(told.contains("published"), "{told}");

    shop.program("\"publish\", \"published\"");
    let mut settings = two_repositories();
    settings["recipients"] = json!([{"name": "staging", "approvers": ["alice"]}]);
    shop.setup
        .server
        .settings(&shop.setup.alice, settings)
        .unwrap();
    assert_eq!(refused(&passed), (2, "unknown_recipient".to_owned()));

    let refs = git(&shop.checkout, &["for-each-ref", "--format=%(refname)"]);
    for name in refs.lines().filter(|name| name.starts_with("refs/yw/")) {
        git(&shop.checkout, &["update-ref", "-d", name]);
    }
    git(&shop.checkout, &["prune", "--expire=now"]);
    assert_eq!(refused(&passed), (1, "candidate_not_passed".to_owned()));
    assert_eq!(shop.proposed(), 0);
}

#[test]
fn the_code_of_the_changes_decides_on_no_candidate() {
    let shop = Shop::new("\"publish\", \"published\"");
    let approve = ["candidate", "approve", "0123456789ab", "--yes"];
    let within = |variable: &str, args: &[&str]| {
        let mut yw = shop.setup.yw(&shop.setup.alice, &shop.checkout);
        refusal(
            &yw.env(variable, "x")
                .args(args)
                .arg("--json")
                .output()
                .unwrap(),
        )
    };
    let here = (1, "not_from_here".to_owned());
    assert_eq!(within("YW_RUN", &approve), here);
    for args in [
        &approve[..],
        &["candidate", "propose", "0123456789ab"],
        &["candidate", "decline", "0123456789ab", "No."],
        &["candidate", "withdraw", "0123456789ab"],
    ] {
        assert_eq!(within("YW_CANDIDATE", args), here, "{args:?}");
    }
    let from_a_run = within("YW_RUN", &["candidate", "withdraw", "0123456789ab"]);
    assert_eq!(from_a_run, (2, "no_such_proposal".to_owned()));
}
