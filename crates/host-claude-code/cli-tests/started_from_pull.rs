//! `yw run --pull`: a run that goes on in a pull request its member opened before it.

use super::super::diagnostics::{prepared_slot, settings};
use super::super::pipelines::approvals::{answering, notes};
use super::super::pipelines::describe;
use super::super::run_reports;
use super::*;

pub(super) const PULL: &str = "acme/api#12";
const BRANCH: &str = "refs/heads/alice/rates";

/// Has alice's open pull request 12 show this text of `rates.rs`, on top of what it showed: the commit.
pub(super) fn shows(lab: &Lab, text: &str) -> String {
    let remote = lab.remote();
    let own = lab.root.path().join("by-hand");
    if !own.exists() {
        let own = own.to_str().unwrap();
        git(
            &lab.api,
            &["worktree", "add", "-q", "--detach", own, "main"],
        );
    }
    write(&own, "rates.rs", text);
    git(&own, &["add", "rates.rs"]);
    git(&own, &["commit", "-q", "-m", "rates"]);
    let commit = git(&own, &["rev-parse", "HEAD"]).trim().to_owned();
    let to = remote.to_str().unwrap();
    git(&own, &["push", "-q", to, &format!("HEAD:{BRANCH}")]);
    git(&remote, &["update-ref", "refs/pull/12/head", &commit]);
    for (file, holds) in [
        ("prs/alice_rates", format!("12 {commit}\n")),
        ("title", "Round the rates".to_owned()),
        ("body", "Half a cent is lost.".to_owned()),
    ] {
        write(&lab.bin, file, &holds);
    }
    commit
}

/// The commit that the pull request shows.
fn shown(lab: &Lab) -> String {
    git(&lab.remote(), &["rev-parse", BRANCH]).trim().to_owned()
}

/// Whether the pull request shows the fix the agent makes, on top of the commit it showed `before`.
pub(super) fn has_the_fix(lab: &Lab, before: &str) -> bool {
    let remote = lab.remote();
    git(&remote, &["merge-base", "--is-ancestor", before, BRANCH]);
    git(&remote, &["show", &format!("{BRANCH}:refund.rs")]).contains("skip_zero")
}

/// Alice claims the item by hand, with the pull request recorded on the claim, which this is.
fn in_review(lab: &Lab, item: &str) -> Value {
    let review = [
        "claim",
        "review",
        item,
        "--pr",
        PULL,
        "--head",
        "alice/rates",
    ];
    for args in [&["claim", item][..], &review] {
        let done = lab.yw(args);
        assert!(done.status.success(), "{args:?}: {}", text(&done.stderr));
    }
    lab.item_json(item)["claim"].clone()
}

/// What tells one claim of an item from another, and that it waits in review with the pull request.
fn is_the_claim(claim: &Value, seen: &Value) -> bool {
    let same = |key: &str| claim[key] == seen[key];
    same("claimed_at") && same("review") && same("branches") && claim["state"] == "in_review"
}

/// Carries out an order to start a run of the item in the pull request, seen at the commit `head`.
fn ordered(lab: &Lab, item: u64, head: &str, number: u32) -> (String, Value) {
    let from = json!({"pull": {"pr": PULL, "head": head, "way": "go_on"}});
    carried_out(lab, item, &from, &["--pull=12"], number)
}

/// Carries out an order to start a run of the item `from` there, as `yw run listen` does with a command of
/// these `options`: the run's key and how the order went.
pub(super) fn carried_out(
    lab: &Lab,
    item: u64,
    from: &Value,
    options: &[&str],
    number: u32,
) -> (String, Value) {
    let read = browser(lab).read(&format!("/ui/api/kanban/items/{item}"));
    let key = format!("r-{number:012}");
    let order = json!({
        "listener": "a".repeat(32), "kind": "start", "item": item, "areas": [],
        "seen": read.unwrap()["digest"], "from": from, "run": key,
    });
    let dir = lab.root.path().join(format!("order-{number}"));
    write(&dir, "order.json", &order.to_string());
    let path = format!("--order={}", dir.display());
    lab.yw(&[&["run", &item.to_string(), &path], options].concat());
    let word = fs::read(dir.join("word.json")).unwrap();
    (key, serde_json::from_slice(&word).unwrap())
}

/// Whether the run is over with a failure, by its journal.
fn has_failed(lab: &Lab, key: &str) -> bool {
    let kept: Value = serde_json::from_slice(&fs::read(lab.journal(key)).unwrap()).unwrap();
    kept["record"]["progress"]["run"]["state"]["failed"].is_object()
}

#[test]
fn a_run_begun_in_a_pull_request_adds_its_work_there_and_leaves_what_its_author_wrote() {
    let lab = lab(true);
    append(&lab, "[run.labels]\npr = 'factory'\n");
    let before = shows(&lab, "fn rates() { round() }\n");
    let (reference, _) = new_item(&lab, 241);

    let ran = lab.yw(&["run", &reference, "--pull", "12"]);
    let said = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert!(said.contains(&format!("waits for you on {PULL}")), "{said}");
    assert!(has_the_fix(&lab, &before));
    assert_eq!(lab.creates(), 0);
    let read = |file: &str| fs::read_to_string(lab.bin.join(file)).unwrap();
    assert_eq!(read("title"), "Round the rates");
    assert_eq!(read("body"), "Half a cent is lost.");
    assert!(!lab.bin.join("labels-added").exists());

    let claim = lab.item_json(&reference)["claim"].clone();
    assert_eq!(claim["review"]["prs"], json!([PULL]), "{claim}");
    assert_eq!(claim["branches"]["api"], "alice/rates", "{claim}");
    let prompt = read("implement-prompt-1");
    for part in [
        "Skip refunds of zero",
        "Round the rates",
        "Half a cent is lost.",
        "+fn rates() { round() }",
    ] {
        assert!(prompt.contains(part), "{part}: {prompt}");
    }
    let report = run_reports::kept(&lab, &reference, &Lab::key(&ran));
    let began = serde_json::to_value(report.began).unwrap();
    let from = json!({"pull": {"pr": PULL, "way": "go_on"}});
    assert_eq!(began, json!({"from": from}));
}

#[test]
fn what_an_agent_answers_in_place_of_work_in_a_pull_request_stands_on_the_item() {
    let lab = answering();
    describe(
        &lab,
        "sorted",
        "contract = 2\ntitle = 'Sorted first'\n\
         [[steps]]\nname = 'sort'\ndoes = 'answer'\ninstructions = 'Say what it is.'\n\
         outcomes = ['mend', 'tell']\n\
         [[steps]]\nname = 'fix'\ndoes = 'work'\nwhen = { sort = ['mend'] }\n\
         [[steps]]\nname = 'checks'\ndoes = 'checks'\nwhen = { sort = ['mend'] }\n",
    );
    let said = r#""It rounds as agreed.","outcome":"tell""#;
    write(&lab.bin, "answers-1", said);
    let before = shows(&lab, "fn rates() { round() }\n");
    let (reference, _) = new_item(&lab, 243);

    let ran = lab.yw(&["run", &reference, "--pull", "12", "--pipeline", "sorted"]);
    let out = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert!(out.contains(&format!("waits for you on {PULL}")), "{out}");
    assert_eq!(shown(&lab), before);
    let note = format!(
        "Answer of run {}, step sort, which comes to `tell`:\nIt rounds as agreed.",
        Lab::key(&ran)
    );
    assert!(notes(&lab, &reference).contains(&note), "{out}");
    assert!(
        out.contains("The answer of step `sort` comes to `tell`."),
        "{out}"
    );
}

/// Both would push to its branch, and the work of one would not reach the other.
#[test]
fn a_run_that_waits_with_a_pull_request_keeps_every_other_one_from_going_on_there() {
    let lab = lab(true);
    let before = shows(&lab, "fn rates() { round() }\n");
    let (first, theirs) = new_item(&lab, 238);
    let (second, item) = new_item(&lab, 239);
    let ran = lab.yw(&["run", &first, "--pull", "12"]);
    assert!(has_the_fix(&lab, &before), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let kept = runs(&lab);

    let ran = lab.yw(&["run", &second, "--pull", "12"]);
    let (_, word) = ordered(&lab, item, shown(&lab).as_str(), 1);
    for why in [&text(&ran.stderr), word["why"].as_str().unwrap()] {
        for part in [&key, PULL, &format!("#{theirs}"), "waits for you"] {
            assert!(why.contains(part), "{part}: {why}");
        }
    }
    assert_eq!(runs(&lab), kept);
    assert_eq!(lab.item_json(&second)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn a_run_of_a_newer_yw_keeps_another_from_its_pull_request_and_is_told_of_where_it_names_none() {
    let lab = lab(true);
    let before = shows(&lab, "fn rates() { round() }\n");
    let (reference, _) = new_item(&lab, 253);
    let theirs = "r-00000000000a";
    let mut newer = json!({
        "contract": 99, "run": theirs, "item": 4242, "state": "waiting", "pipeline": "bug",
        "pull": PULL,
    });
    let config = Checkout::discover(&lab.api).unwrap().unwrap();
    let project = CredentialKey {
        server: config.config().server.clone(),
        project: "acme".parse().unwrap(),
    };
    let state = StateDir::new(&lab.root.path().join("alice/state"), &project);
    let journal = state.runs().join(theirs).join("run.json");
    let is_written = |newer: &Value| {
        let owner = Principal::from_env(&|_| None);
        private_file::write(&journal, &newer.to_string(), &owner).unwrap();
    };

    is_written(&newer);
    let ran = lab.yw(&["run", &reference, "--pull", "12"]);
    let why = text(&ran.stderr);
    assert!(
        why.contains(theirs) && why.contains("needs a newer yw"),
        "{why}"
    );
    assert_eq!(runs(&lab).len(), 1);

    newer.as_object_mut().unwrap().remove("pull");
    is_written(&newer);
    let ran = lab.yw(&["run", &reference, "--pull", "12"]);
    let said = text(&ran.stdout);
    assert!(said.contains(&format!("{theirs} of #4242")), "{said}");
    assert!(has_the_fix(&lab, &before));
}

#[test]
fn a_run_stopped_before_it_published_gives_its_member_their_claim_and_takes_it_again_to_go_on() {
    for in_pool in [false, true] {
        let lab = lab(true);
        let _ends = Ends(&lab);
        if in_pool {
            prepared_slot(&lab);
            settings(&lab, "worktree = 'pool'");
        }
        let before = shows(&lab, "fn rates() { round() }\n");
        let (reference, item) = new_item(&lab, 242);
        let seen = in_review(&lab, &reference);
        let claim = || lab.item_json(&reference)["claim"].clone();

        let key = at_work_by(&lab, &["run", &reference, "--pull", "12"]);
        let owner = if in_pool { json!(key) } else { Value::Null };
        assert_eq!(claim()["run"], owner);
        assert!(is_the_claim(&claim(), &seen), "{}", claim());

        // The server does not hear that the claim is given back until it is asked again.
        let back = format!("/v1/items/{item}/claim/pass-back");
        lab.server.refuse_once("POST", &back);
        let stopped = lab.yw(&["run", "stop", &key]);
        assert!(stopped.status.success(), "{}", text(&stopped.stderr));
        assert_eq!(shown(&lab), before);
        assert_eq!(claim()["run"], owner);
        let listed = text(&lab.yw(&["run", "status"]).stdout);
        assert!(listed.contains("was stopped"), "{listed}");
        assert_eq!(claim()["run"], Value::Null);
        let by_hand = lab.yw(&["claim", &reference]);
        assert!(by_hand.status.success(), "{}", text(&by_hand.stderr));
        assert!(is_the_claim(&claim(), &seen), "{}", claim());

        fs::remove_file(lab.bin.join("hang-implement")).unwrap();
        let resumed = lab.yw(&["run", "resume", &key]);
        assert!(resumed.status.success(), "{}", text(&resumed.stderr));
        let prompt = fs::read_to_string(lab.bin.join("implement-prompt-2")).unwrap();
        assert!(prompt.contains("Skip refunds of zero"), "{prompt}");
        assert!(prompt.contains("Round the rates"), "{prompt}");
        assert!(has_the_fix(&lab, &before));
        assert_eq!(lab.creates(), 0);
        assert_eq!(claim()["run"], owner);
        assert!(is_the_claim(&claim(), &seen), "{}", claim());
    }
}

#[test]
fn a_run_whose_member_let_the_item_go_meanwhile_does_not_go_on() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    prepared_slot(&lab);
    settings(&lab, "worktree = 'pool'");
    shows(&lab, "fn rates() { round() }\n");
    let (reference, item) = new_item(&lab, 243);
    in_review(&lab, &reference);
    let key = at_work_by(&lab, &["run", &reference, "--pull", "12"]);
    lab.yw(&["run", "stop", &key]);
    for args in [
        &["claim", "review", &reference, "--drop-pr", PULL][..],
        &["release", &reference],
    ] {
        let done = lab.yw(args);
        assert!(done.status.success(), "{args:?}: {}", text(&done.stderr));
    }

    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(!resumed.status.success(), "{}", text(&resumed.stdout));
    let why = text(&resumed.stderr);
    let beside = format!("yw run {item} --pull 12 --beside.");
    for part in [&format!("nobody holds #{item} any more"), &beside] {
        assert!(why.contains(part), "{part}: {why}");
    }
    assert_eq!(lab.calls("implement"), 1);
    assert_eq!(lab.item_json(&reference)["claim"], Value::Null);

    fs::remove_file(lab.bin.join("hang-implement")).unwrap();
    let ran = lab.yw(&["run", &item.to_string(), "--pull", "12", "--beside"]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(lab.creates(), 1);
}

/// Until then nothing of the other item is in the pull request, and its claim says that it is worked on.
#[test]
fn a_claim_beside_the_item_waits_with_the_pull_request_once_the_run_published_there() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let before = shows(&lab, "fn rates() { round() }\n");
    let (beside, _) = new_item(&lab, 251);
    let (reference, _) = new_item(&lab, 252);
    let claimed = lab.yw(&["claim", &beside]);
    assert!(claimed.status.success(), "{}", text(&claimed.stderr));
    let claim = || lab.item_json(&beside)["claim"].clone();
    let seen = claim();
    let start = ["run", &reference, "--pull", "12", "--related", &beside];

    let key = at_work_by(&lab, &start);
    assert_eq!(claim()["state"], "working", "{}", claim());
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert_eq!(claim()["state"], "working", "{}", claim());

    fs::remove_file(lab.bin.join("hang-implement")).unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(has_the_fix(&lab, &before));
    let waits = claim();
    assert_eq!(waits["claimed_at"], seen["claimed_at"]);
    assert_eq!(waits["state"], "in_review", "{waits}");
    assert_eq!(waits["review"]["prs"], json!([PULL]), "{waits}");
}

#[test]
fn a_pull_request_that_got_a_commit_since_it_was_looked_at_leaves_nothing_of_the_start() {
    let lab = lab(true);
    let seen = shows(&lab, "fn rates() { round() }\n");
    shows(&lab, "fn rates() { round_up() }\n");
    let (reference, item) = new_item(&lab, 244);
    let trees = git(&lab.api, &["worktree", "list"]);

    let (_, word) = ordered(&lab, item, &seen, 1);
    assert_eq!(word["word"], "refused", "{word}");
    let why = word["why"].as_str().unwrap();
    assert!(why.contains("look at it again"), "{why}");
    assert!(runs(&lab).is_empty());
    assert_eq!(lab.item_json(&reference)["claim"], Value::Null);
    assert_eq!(git(&lab.api, &["worktree", "list"]), trees);
}

#[test]
fn a_start_refused_while_its_tree_is_made_is_over_and_keeps_nobody_from_the_next_one() {
    for is_ordered in [false, true] {
        let lab = lab(true);
        let before = shows(&lab, "fn rates() { round() }\n");
        let (reference, item) = new_item(&lab, 245);
        let elsewhere = lab.root.path().join("elsewhere");
        let tree = elsewhere.to_str().unwrap();
        let open = ["worktree", "add", "-q", "-b", "alice/rates", tree, &before];
        git(&lab.api, &open);

        let (key, says) = if is_ordered {
            let (key, word) = ordered(&lab, item, &before, 1);
            let why = word["why"].as_str().unwrap();
            assert!(why.contains("open in another worktree"), "{why}");
            assert!(!why.contains("elsewhere"), "{why}");
            (key, word["here"].as_str().unwrap().to_owned())
        } else {
            let ran = lab.yw(&["run", &reference, "--pull", "12"]);
            let said = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
            (Lab::key(&ran), said)
        };
        assert!(says.contains(tree), "{says}");
        assert!(has_failed(&lab, &key), "{key}");
        assert_eq!(lab.item_json(&reference)["claim"], Value::Null);

        git(&lab.api, &["worktree", "remove", tree]);
        if is_ordered {
            let (_, word) = ordered(&lab, item, &before, 2);
            assert_eq!(word["word"], "begun", "{word}");
        } else {
            lab.yw(&["run", &reference, "--pull", "12"]);
        }
        assert!(has_the_fix(&lab, &before));
    }
}

/// The server may have passed it before the answer was lost, and nobody goes on with that run.
#[test]
fn a_run_that_did_not_hear_whether_it_has_the_claim_is_over_and_the_claim_is_its_members() {
    let lab = lab(true);
    prepared_slot(&lab);
    settings(&lab, "worktree = 'pool'");
    let before = shows(&lab, "fn rates() { round() }\n");
    let (reference, item) = new_item(&lab, 246);
    let seen = in_review(&lab, &reference);
    let take_on = format!("/v1/items/{item}/claim/take-on");
    lab.server.refuse_response_once("POST", &take_on);

    let ran = lab.yw(&["run", &reference, "--pull", "12"]);
    let key = Lab::key(&ran);
    assert!(has_failed(&lab, &key), "{key}");
    let claim = lab.item_json(&reference)["claim"].clone();
    assert_eq!(claim["run"], Value::Null, "{claim}");
    assert!(is_the_claim(&claim, &seen), "{claim}");
    assert_eq!(lab.calls("implement"), 0);

    lab.yw(&["run", &reference, "--pull", "12"]);
    assert!(has_the_fix(&lab, &before));
}

/// Nothing but the process of a terminal knows of such a run, and it ends with the failure.
#[test]
fn a_start_in_a_terminal_that_breaks_off_before_it_has_the_item_is_over() {
    let lab = lab(true);
    settings(&lab, "worktree = 'pool'");
    write(
        &lab.api,
        ".git/yw/worktrees.toml",
        "[worktrees]\ncount = 1\nprepare = 'false'\nreset = 'true'\nbase = 'main'\n",
    );
    shows(&lab, "fn rates() { round() }\n");
    let (reference, _) = new_item(&lab, 247);

    let ran = lab.yw(&["run", &reference, "--pull", "12"]);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    let key = Lab::key(&ran);
    assert!(has_failed(&lab, &key), "{key}");
    assert_eq!(lab.item_json(&reference)["claim"], Value::Null);
}

/// The claims are read before anything is written down of the run.
#[test]
fn a_pull_request_on_whose_branch_somebody_else_works_leaves_nothing_of_the_start() {
    let lab = lab(true);
    shows(&lab, "fn rates() { round() }\n");
    let (reference, _) = new_item(&lab, 248);
    let (other, theirs) = new_item(&lab, 249);
    let bob = lab.server.member(&lab.alice, "bob", Role::Member).unwrap();
    let as_bob = |args: &[&str]| {
        let home = lab.root.path().join("bob");
        let mut command = lab.process(args);
        command
            .env("HOME", &home)
            .env("YW_CONFIG_DIR", home.join("config"))
            .env("YW_STATE_DIR", home.join("state"))
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .stdout(Stdio::null());
        let mut child = command.spawn().unwrap();
        writeln!(child.stdin.take().unwrap(), "{}", bob.token).unwrap();
        let done = child.wait_with_output().unwrap();
        assert!(done.status.success(), "{args:?}: {}", text(&done.stderr));
    };
    as_bob(&["login", "--server", &lab.server.url()]);
    as_bob(&["claim", &other, "--branch", "alice/rates"]);

    let ran = lab.yw(&["run", &reference, "--pull", "12"]);
    let why = text(&ran.stderr);
    assert!(why.contains("bob"), "{why}");
    assert!(why.contains(&format!("#{theirs}")), "{why}");
    assert!(runs(&lab).is_empty());
    assert_eq!(lab.item_json(&reference)["claim"], Value::Null);
}

#[test]
fn a_run_that_adds_nothing_to_a_pull_request_says_so_and_gives_its_member_their_claim() {
    let lab = lab(true);
    prepared_slot(&lab);
    settings(&lab, "worktree = 'pool'");
    let before = shows(&lab, "fn rates() { round() }\n");
    let (reference, _) = new_item(&lab, 250);
    let seen = in_review(&lab, &reference);
    fs::write(lab.bin.join("does-1"), "true\n").unwrap();

    let ran = lab.yw(&["run", &reference, "--pull", "12"]);
    let said = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert!(said.contains("it added no commit to the work"), "{said}");
    assert_eq!(shown(&lab), before);
    assert_eq!(lab.creates(), 0);
    let claim = lab.item_json(&reference)["claim"].clone();
    assert_eq!(claim["run"], Value::Null, "{claim}");
    assert!(is_the_claim(&claim, &seen), "{claim}");
}
