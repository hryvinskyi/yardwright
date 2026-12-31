//! `yw candidate propose`, what people decide on a proposal, and its publication, with a real server, real
//! git and a real program.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use yw_test_server::{Publisher, two_repositories};

use crate::candidate::{appears, change, list};
use crate::support::{API_REMOTE, Setup, git, json as answer, status, text, write};

const BOTH: &str = Publisher::BOTH;

/// The project of `Setup`, where `bob` checks candidates in a checkout and `alice`, an admin, has none.
struct Shop {
    setup: Setup,
    checkout: PathBuf,
    publisher: Publisher,
}

impl Shop {
    /// One whose candidate `release` changes a migration, and whose program can do the `operations`.
    fn new(operations: &str) -> Self {
        let setup = Setup::new();
        let checkout = setup.checkout("api", Some("api"), API_REMOTE);
        let publisher = Publisher::new(&setup.elsewhere());
        let shop = Self {
            setup,
            checkout,
            publisher,
        };
        let manifest = shop.program(operations);
        shop.release_by(&manifest, "true");
        shop
    }

    /// One whose candidate `release` is published by a program that does what the `script` says, for one
    /// change. That candidate passed, and it is proposed.
    fn proposing(script: &str) -> (Self, String) {
        let shop = Self::new(BOTH);
        shop.publisher.does(script).unwrap();
        let rates = change(&shop.checkout, "rates", "main");
        list(&shop.checkout, &json!([{"id": "#12", "revision": rates}]));
        let id = shop.checked();
        let proposed = shop.bob(&["candidate", "propose", &id]);
        assert_eq!(status(&proposed), 0, "{}", text(&proposed.stderr));
        (shop, id)
    }

    /// As [`Self::proposing`], and the candidate is approved.
    fn approving(script: &str) -> (Self, String) {
        let (shop, id) = Self::proposing(script);
        shop.approve(&id);
        (shop, id)
    }

    fn approve(&self, id: &str) {
        let approved = self.alice(&["candidate", "approve", id, "--yes"]);
        assert_eq!(status(&approved), 0, "{}", text(&approved.stderr));
    }

    fn publish(&self, id: &str) -> Output {
        self.bob(&["candidate", "publish", id, "--json"])
    }

    /// `bob` begins to publish the candidate, and does not wait for the end.
    fn publishing(&self, id: &str) -> Child {
        let mut yw = self.setup.process_as("bob", &self.checkout);
        yw.args(["candidate", "publish", id, "--json"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        yw.spawn().unwrap()
    }

    /// The file `name` beside the program.
    fn beside(&self, name: &str) -> PathBuf {
        self.publisher.beside(name)
    }

    /// Lets the program go on, or do something else, that looks for this file.
    fn put(&self, name: &str) {
        self.publisher.put(name).unwrap();
    }

    /// How many times the program was asked to do this.
    fn calls(&self, method: &str) -> usize {
        self.publisher.calls(method)
    }

    /// For which keys the program did something, once for each time.
    fn deploys(&self) -> Vec<String> {
        self.publisher.deploys()
    }

    /// The proposal of the candidate as the server tells it.
    fn proposal(&self, id: &str) -> Value {
        answer(&self.alice(&["candidate", "proposal", id, "--json"]))
    }

    /// Puts a program beside the checkouts, and answers its manifest.
    fn program(&self, operations: &str) -> PathBuf {
        self.publisher.install(operations).unwrap()
    }

    /// Has the candidate `release` be checked by the command `tests` and published by the program of the
    /// `manifest`.
    fn release_by(&self, manifest: &Path, tests: &str) {
        let file = format!(
            "[[candidates]]\nname = \"release\"\nbase = \"main\"\nrecipient = \"production\"\n\
             [candidates.changes]\ncommand = \"cat .git/changes.json\"\n\
             [[candidates.checks]]\nname = \"tests\"\ncommand = \"{tests}\"\n\
             [candidates.publication]\nmanifest = \"{}\"\ntimeout = \"1s\"\n\
             way_back = \"Run ./rollback on the server.\"\n\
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

/// Whether it `is_so` before a minute was over.
fn becomes(is_so: impl Fn() -> bool) -> bool {
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(60) {
        if is_so() {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Asks a command to stop as a terminal does, and answers what it came to.
fn stopped(command: Child) -> Output {
    let ask = ["-TERM", &command.id().to_string()].map(str::to_owned);
    assert!(Command::new("kill").args(ask).status().unwrap().success());
    command.wait_with_output().unwrap()
}

/// The exit status of a command that was refused, and the code.
fn refusal(output: &Output) -> (i32, String) {
    let code = answer(output)["error"]["code"].as_str().unwrap().to_owned();
    (status(output), code)
}

#[test]
fn whoever_approves_a_candidate_sees_all_of_it_first_and_it_is_theirs_to_say() {
    let shop = Shop::new(BOTH);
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
    let by_another = shop.bob(&approve[..3]);
    let told = text(&by_another.stdout);
    let before = format!("Candidate {id} was approved by alice before. ");
    assert!(told.starts_with(&before), "{told}");
}

#[test]
fn a_candidate_that_was_declined_or_taken_back_is_proposed_anew() {
    let shop = Shop::new(BOTH);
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
    let shop = Shop::new(BOTH);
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

    shop.program(BOTH);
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
    let shop = Shop::new(BOTH);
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
        &["candidate", "publish", "0123456789ab"],
    ] {
        assert_eq!(within("YW_CANDIDATE", args), here, "{args:?}");
    }
    let from_a_run = within("YW_RUN", &["candidate", "withdraw", "0123456789ab"]);
    assert_eq!(from_a_run, (2, "no_such_proposal".to_owned()));
}

#[test]
fn only_what_was_approved_goes_out_and_only_as_it_was_approved() {
    let (shop, id) = Shop::proposing(
        r#"case $(of method) in
publish) does; taken ;;
published) if [ -e works ]; then is_live; elif is_done; then taken; else absent; fi ;;
esac"#,
    );
    let refused = |code: &str| (1, code.to_owned());
    assert_eq!(refusal(&shop.publish(&id)), refused("not_approved"));
    assert_eq!(shop.calls("published"), 0);

    shop.approve(&id);
    let listed = fs::read_to_string(shop.checkout.join(".git/changes.json")).unwrap();
    let newer = change(&shop.checkout, "rates-2", "rates");
    list(&shop.checkout, &json!([{"id": "#12", "revision": newer}]));
    let outdated = shop.publish(&id);
    assert_eq!(refusal(&outdated), refused("candidate_outdated"));
    let told = answer(&outdated)["error"]["message"].to_string();
    let moved = format!("and is at {} now", &newer[..12]);
    assert!(told.contains("#12 was checked at "), "{told}");
    assert!(told.contains(&moved), "{told}");
    assert_eq!(shop.calls("publish"), 0);

    write(&shop.checkout, ".git/changes.json", &listed);
    let not_yet = shop.publish(&id);
    assert_eq!(refusal(&not_yet), (3, "not_live_yet".to_owned()));
    let under_way = shop.proposal(&id);
    assert_eq!(under_way["proposal"]["state"], "publishing");
    assert_eq!(under_way["outside"]["taken"], "deploys/41");

    let remove = || shop.bob(&["candidate", "remove", &id, "--json"]);
    assert_eq!(refusal(&remove()), refused("publication_under_way"));

    shop.put("works");
    let published = shop.bob(&["candidate", "publish", &id]);
    assert_eq!(status(&published), 0, "{}", text(&published.stderr));
    let told = text(&published.stdout);
    let head = format!("Candidate {id} (release) for production: published as 1.4.2 (bob, ");
    assert!(told.starts_with(&head), "{told}");
    assert!(told.contains("\nThe way back:\n"), "{told}");
    let looks = shop.calls("published");
    let once_more = shop.publish(&id);
    assert_eq!(status(&once_more), 0);
    assert_eq!(answer(&once_more)["proposal"]["end"]["version"], "1.4.2");
    assert_eq!(shop.calls("published"), looks);
    assert_eq!(
        shop.deploys(),
        [shop.proposal(&id)["key"].as_str().unwrap()]
    );
    assert_eq!(status(&remove()), 0, "nothing needs it any more");
}

#[test]
fn only_the_proposal_that_was_named_is_published_and_none_that_took_its_place() {
    let (shop, id) = Shop::approving(
        r#"case $(of method) in
publish) does; taken ;;
published) if is_done; then is_live; else absent; fi ;;
esac"#,
    );
    let number = || shop.proposal(&id)["proposal"]["id"].to_string();
    let first = number();
    assert_eq!(status(&shop.bob(&["candidate", "withdraw", &id])), 0);
    assert_eq!(status(&shop.bob(&["candidate", "propose", &id])), 0);
    shop.approve(&id);
    let second = number();
    let publish =
        |number: &str| shop.bob(&["candidate", "publish", &id, "--proposal", number, "--json"]);
    let replaced = |output: &Output| {
        assert_eq!(refusal(output), (1, "proposal_replaced".to_owned()));
        let told = format!(
            "Candidate {id} has another proposal by now: {second} took the place of {first}. \
             Look at it first: yw candidate proposal {id}"
        );
        assert_eq!(answer(output)["error"]["message"], told);
    };
    replaced(&publish(&first));
    assert_eq!((shop.calls("published"), shop.calls("publish")), (0, 0));
    assert_eq!(shop.proposal(&id)["proposal"]["state"], "approved");

    let published = publish(&second);
    assert_eq!(status(&published), 0, "{}", text(&published.stdout));
    // That the other one was published is no answer to who asks for the first.
    replaced(&publish(&first));
}

#[test]
fn whoever_approves_is_told_what_the_version_that_works_there_would_lose() {
    let live = r#"case $(of method) in
publish) does; taken ;;
published) if is_done; then is_live; else absent; fi ;;
esac"#;
    let shop = Shop::new(BOTH);
    shop.publisher.does(live).unwrap();
    let [rates, totals, prices] =
        ["rates", "totals", "prices"].map(|name| change(&shop.checkout, name, "main"));
    let passed = |changes: Value| {
        list(&shop.checkout, &changes);
        shop.checked()
    };
    let propose = |id: &str| {
        let proposed = shop.bob(&["candidate", "propose", id]);
        assert_eq!(status(&proposed), 0, "{}", text(&proposed.stderr));
        text(&proposed.stdout)
    };
    let rates = json!({"id": "#12", "revision": rates});
    let first = passed(json!([rates, {"id": "#13", "revision": totals}]));
    let told = propose(&first);
    assert!(!told.contains("compared"), "{told}");
    shop.approve(&first);
    assert_eq!(status(&shop.publish(&first)), 0);

    let next = passed(json!([rates, {"id": "#14", "revision": prices}]));
    let loses = format!(
        "\nNot all that candidate {first} brought is in it:\n  - #13 at {} (not here, or not all of it): Bring totals\n",
        &totals[..12]
    );
    let told = propose(&next);
    assert!(told.contains(&loses), "{told}");
    let shown = shop.alice(&["candidate", "proposal", &next]);
    assert!(text(&shown.stdout).ends_with(&loses));
}

#[test]
fn what_the_program_did_before_it_died_is_not_done_again() {
    let (shop, id) = Shop::approving(
        r#"case $(of method) in
publish) does; exit 1 ;;
published) if is_done; then is_live; else absent; fi ;;
esac"#,
    );
    let first = shop.publishing(&id);
    assert!(becomes(|| !shop.deploys().is_empty()));
    assert_eq!(refusal(&stopped(first)), (3, "stopped".to_owned()));
    assert_eq!(shop.proposal(&id)["proposal"]["state"], "publishing");
    let second = shop.publish(&id);
    assert_eq!(status(&second), 0, "{}", text(&second.stdout));
    assert_eq!(answer(&second)["proposal"]["state"], "closed");
    assert_eq!(shop.deploys().len(), 1);
}

#[test]
fn while_the_program_of_a_killed_command_may_work_nobody_asks_it_again() {
    let (shop, id) = Shop::approving(
        r#"case $(of method) in
publish) touch begun; until_there go; does; taken ;;
published) if is_done; then is_live; else absent; fi ;;
esac"#,
    );
    let mut killed = shop.publishing(&id);
    assert!(appears(&shop.beside("begun")));
    killed.kill().unwrap();
    killed.wait().unwrap();
    let too_early = shop.publish(&id);
    assert_eq!(refusal(&too_early), (1, "publication_runs".to_owned()));
    let told = answer(&too_early)["error"]["message"].to_string();
    assert!(told.contains("Bob publishes candidate "), "{told}");

    // The last second of the time in which nobody else may ask, and the command is silent long since.
    shop.setup.server.advance(time::Duration::seconds(359));
    let looks = shop.calls("published");
    let second = shop.publishing(&id);
    assert!(becomes(|| shop.calls("published") >= looks + 2));
    assert_eq!(shop.calls("publish"), 1);
    shop.put("go");
    let second = second.wait_with_output().unwrap();
    assert_eq!(status(&second), 0, "{}", text(&second.stdout));
    assert_eq!(shop.calls("publish"), 1);
    assert_eq!(shop.deploys().len(), 1);
}

#[test]
fn a_version_that_works_is_not_said_to_be_out_before_the_server_wrote_that_down() {
    let (shop, id) = Shop::approving(
        r#"case $(of method) in
publish) does; taken ;;
published) if is_done; then touch looked; until_there go; is_live; else absent; fi ;;
esac"#,
    );
    let number = &shop.proposal(&id)["proposal"]["id"];
    let record = format!("/v1/proposals/{number}/publication/record");
    let first = shop.publishing(&id);
    assert!(appears(&shop.beside("looked")));
    let server = &shop.setup.server;
    let told = server.requests_to(&record);
    server.refuse_once("POST", &record);
    shop.put("go");
    assert!(becomes(|| server.requests_to(&record) > told));
    let first = stopped(first);
    assert_eq!(refusal(&first), (3, "outcome_not_recorded".to_owned()));
    let told = answer(&first)["error"]["message"].to_string();
    assert!(told.contains("works at production as 1.4.2"), "{told}");
    assert_eq!(shop.proposal(&id)["proposal"]["state"], "publishing");

    let second = shop.publish(&id);
    assert_eq!(status(&second), 0, "{}", text(&second.stdout));
    assert_eq!(answer(&second)["proposal"]["end"]["version"], "1.4.2");
    assert_eq!(shop.calls("publish"), 1);
}

#[test]
fn a_machine_publishes_only_what_it_checked_itself() {
    let (shop, id) = Shop::approving("exit 1");
    let kept = shop.setup.home(&shop.setup.bob).join("state/candidates");
    let repository = fs::read_dir(&kept).unwrap().next().unwrap();
    let whole = shop.proposal(&id)["proposal"]["candidate"].clone();
    let record = repository.unwrap().path().join(whole.as_str().unwrap());
    let record = record.join("candidate.json");
    let mut changed: Value = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    let main = git(&shop.checkout, &["rev-parse", "main"]);
    changed["candidate"]["changes"][0]["revision"] = json!(main.trim());
    fs::write(&record, changed.to_string()).unwrap();
    let differs = shop.publish(&id);
    assert_eq!(refusal(&differs), (1, "proposal_differs".to_owned()));
    let told = answer(&differs)["error"]["message"].to_string();
    assert!(told.contains("These differ: list of changes."), "{told}");

    assert_eq!(status(&shop.bob(&["candidate", "remove", &id])), 0);
    let nothing_kept = shop.publish(&id);
    assert_eq!(
        refusal(&nothing_kept),
        (2, "no_candidate_record".to_owned())
    );
    let told = answer(&nothing_kept)["error"]["message"].to_string();
    assert!(told.contains("yw candidate check release"), "{told}");
    assert_eq!(shop.calls("published"), 0);
}

#[test]
fn what_the_program_refused_stays_approved_and_what_failed_is_over() {
    let (shop, id) = Shop::approving(
        r#"case $(of method) in
publish) if [ -e open ]; then does; taken; else answer '{"outcome":"refused","reason":"The branch is locked."}'; fi ;;
published) if is_done; then answer '{"outcome":"failed","reason":"Out of memory."}'; else absent; fi ;;
esac"#,
    );
    let refused = shop.publish(&id);
    assert_eq!(refusal(&refused), (1, "publication_refused".to_owned()));
    let shown = shop.proposal(&id);
    assert_eq!(shown["proposal"]["state"], "approved");
    assert_eq!(shown["refused"], "The branch is locked.");
    shop.put("open");
    let failed = (1, "publication_failed".to_owned());
    assert_eq!(refusal(&shop.publish(&id)), failed);
    assert_eq!(refusal(&shop.publish(&id)), failed);
    let end = &shop.proposal(&id)["proposal"]["end"];
    assert_eq!(end["fault"]["why"], "Out of memory.", "{end}");
    assert_eq!(shop.calls("publish"), 2);
}

#[test]
fn a_publication_that_nobody_can_tell_the_end_of_is_given_up_in_words() {
    let (shop, id) = Shop::approving(
        r#"case $(of method) in
publish) touch begun; until_there go ;;
published) absent ;;
esac"#,
    );
    let first = shop.publishing(&id);
    assert!(appears(&shop.beside("begun")));
    assert_eq!(refusal(&stopped(first)), (3, "stopped".to_owned()));
    let withdraw = ["candidate", "withdraw", &id, "--json"];
    let bare = |more: &[&str]| shop.alice(&[&withdraw[..], more].concat());
    let words = ["The shop is gone."];
    let agreed = ["The shop is gone.", "--yes"];
    let still_asked = (1, "publication_still_asked".to_owned());
    assert_eq!(refusal(&bare(&agreed)), still_asked);
    shop.setup.server.advance(time::Duration::minutes(6));
    let without_words = (2, "withdrawal_needs_words".to_owned());
    assert_eq!(refusal(&bare(&[])), without_words);
    let unasked = bare(&words);
    assert_eq!(refusal(&unasked), (2, "not_a_terminal".to_owned()));
    let told = text(&unasked.stderr);
    assert!(told.contains("it may do that a second time"), "{told}");
    let given_up = bare(&agreed);
    assert_eq!(status(&given_up), 0, "{}", text(&given_up.stdout));
    let fault = &answer(&given_up)["proposal"]["end"]["fault"];
    assert_eq!(fault["kind"], "not_known", "{fault}");
    let closed = (1, "proposal_closed".to_owned());
    assert_eq!(refusal(&shop.publish(&id)), closed);
}
