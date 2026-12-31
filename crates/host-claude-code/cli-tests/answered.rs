//! Runs that end with an answer: what becomes of the item, its claim and the tree, also when the run is
//! cut short on the way.

use std::process::Output;
use std::sync::mpsc::channel;

use yw_domain::run::RunState;

use super::super::diagnostics::{prepared_slot, settings};
use super::super::run_reports::kept;
use super::approvals::{answering, answers, holds, id, notes, says_beside, status, succeeded};
use super::*;

/// An answer, and no work.
pub(in super::super) const RESEARCH: &str = r#"contract = 1
title = "An answer, no change"
[[steps]]
name = "research"
does = "answer"
instructions = "Answer the question of the item."
"#;

/// What an agent does that tells the server where it works: it is about to edit, and its machine syncs.
const LOOKS: &str = r#"
  printf '{"cwd":"%s","session_id":"guest","transcript_path":"/tmp/guest.jsonl","permission_mode":"default","hook_event_name":"PreToolUse","tool_name":"Write","tool_input":{"file_path":"src/search/result.rs","content":""},"tool_use_id":"edit"}' "$PWD" |
    "@YW@" hook claude-code pre-tool-use > "$here/looked"
  "@YW@" sync --force --host claude-code --session guest > /dev/null
"#;

/// The lab whose agent answers, with the pipeline `research`.
pub(in super::super) fn researching() -> Lab {
    let lab = answering();
    describe(&lab, "research", RESEARCH);
    lab
}

/// The same lab in a checkout that has no remote. Git is the real one there, and every call of `gh` fails.
pub(in super::super) fn without_a_remote() -> Lab {
    let lab = researching();
    git(&lab.api, &["remote", "remove", "origin"]);
    for (name, script) in [
        ("git", r#"exec /usr/bin/git "$@""#),
        (
            "gh",
            r#"echo "$*" >> "$(dirname "$0")/forge-calls"; exit 1"#,
        ),
    ] {
        fs::write(lab.bin.join(name), format!("#!/bin/sh\n{script}\n")).unwrap();
    }
    lab
}

/// Runs the item by the pipeline `research`, and sends the run's process `signal` once the server did
/// what `route` asks of it and before the process hears so.
fn signalled(lab: &Lab, item: &str, route: &str, signal: &'static str) -> Output {
    let (started, run) = channel::<u32>();
    lab.server.meanwhile("POST", route, move || {
        let process = run.recv().unwrap().to_string();
        let sent = Command::new("kill").args([signal, &process]).status();
        assert!(sent.unwrap().success());
    });
    let run = lab
        .process(&["run", item, "--pipeline", "research"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    started.send(run.id()).unwrap();
    run.wait_with_output().unwrap()
}

fn answer_of(key: &str) -> String {
    format!("Answer of run {key}, step research:\nRound each line.")
}

/// Checks that the item has the answer and a hold, both once, and that nobody holds it and no tree is
/// left.
fn is_handed_over(lab: &Lab, item: &str, key: &str) {
    assert_eq!(notes(lab, item), [answer_of(key)]);
    is_left_to_a_person(lab, item, key);
}

/// Checks that the run is over with one hold on the item, which nobody holds, and that no tree is left.
fn is_left_to_a_person(lab: &Lab, item: &str, key: &str) {
    assert_eq!(holds(lab, item), 1);
    assert_eq!(lab.item_json(item)["claim"], Value::Null);
    assert!(!tree(lab, key).exists());
    assert_eq!(kept(lab, item, key).standing.state, RunState::Answered);
    assert_eq!(status(lab, key)["reason"], "answered");
}

#[test]
fn a_run_that_answers_leaves_its_item_to_a_person_and_nothing_on_the_forge() {
    let lab = researching();
    every_run(&lab, "refs = true");
    says_beside(&lab, 1, "The price list could not be opened.");
    let item = lab.item(411, "Why is the bill a cent off?");
    let ran = lab.yw(&["run", &item, "--pipeline", "research"]);
    let out = succeeded(&ran);
    let key = Lab::key(&ran);
    let says = "answered in a note on its item, without a pull request";
    assert!(out.contains(says), "{out}");
    let beside = "\nIts agent answered: The price list could not be opened.\n";
    assert_eq!(out.matches(beside).count(), 1, "{out}");
    is_handed_over(&lab, &item, &key);
    let hold = lab.item_json(&item)["context"]["holds"][0].clone();
    assert_eq!(
        hold["text"],
        format!(
            "Run {key} answered: read its note. Drop the item if nothing is left to do, or lift this \
             hold to have it worked on."
        )
    );
    assert_eq!(hold["kind"], "needs_person", "{hold}");
    assert_eq!(lab.calls_of("forge"), "");
    let branches = git(&lab.remote(), &["branch", "--format=%(refname:short)"]);
    assert_eq!(branches, "main\n");

    // Its person lifts the hold, and nothing said to the run holds the item again.
    let lift = ["lift", &item, &hold["id"].to_string(), "--reason", "Read"];
    succeeded(&lab.yw(&lift));
    for (asked, nothing) in [("resume", "to go on with"), ("stop", "to stop")] {
        let told = succeeded(&lab.yw(&["run", asked, &key]));
        assert_eq!(
            told,
            format!("Run {key} {says}: there is nothing {nothing}.\n")
        );
    }
    for (asked, why) in [
        (
            &["run", "bring-in-base", &key][..],
            format!("Run {key} {says}. The base"),
        ),
        (
            &["run", "tell", &key, "Look at the discount too."],
            format!("run {key} is over"),
        ),
    ] {
        let refused = lab.yw(asked);
        assert!(!refused.status.success(), "{asked:?}");
        let said = text(&refused.stderr).to_lowercase();
        assert!(said.contains(&why.to_lowercase()), "{said}");
    }
    assert_eq!(holds(&lab, &item), 0);
}

#[test]
fn a_run_that_answers_needs_no_remote_and_no_forge_also_when_it_is_cut_short_or_asks_its_person() {
    let lab = without_a_remote();
    let item = lab.item(461, "Why is the bill a cent off?");
    let ran = lab.yw(&[
        "run",
        &item,
        "--pipeline",
        "research",
        "--branch",
        "alice/cents",
    ]);
    succeeded(&ran);
    is_handed_over(&lab, &item, &Lab::key(&ran));

    let item = lab.item(462, "Why is the bill a cent off?");
    fs::write(lab.bin.join("crash-answer"), "").unwrap();
    let ran = lab.yw(&["run", &item, "--pipeline", "research"]);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    let key = Lab::key(&ran);
    assert_eq!(notes(&lab, &item), [""; 0]);
    succeeded(&lab.yw(&["run", "resume", &key]));
    is_handed_over(&lab, &item, &key);

    let item = lab.item(463, "Why is the bill a cent off?");
    let ran = lab.yw(&["run", &item, "--pipeline", "studied"]);
    succeeded(&ran);
    let key = Lab::key(&ran);
    let answered = lab.calls("answer");
    for says in ["Not the total: each line.", "Approve"] {
        succeeded(&lab.yw(&["run", "answer", &key, says]));
        assert_eq!(lab.calls("answer"), answered + 1, "{says}");
    }
    is_left_to_a_person(&lab, &item, &key);
    assert_eq!(lab.calls_of("forge"), "");
}

/// Nobody pushes its branch, and the remote can have somebody's work by that name.
#[test]
fn a_run_that_answers_in_a_tree_of_the_pool_never_has_its_branch_on_its_claim() {
    let lab = researching();
    let slot = prepared_slot(&lab);
    settings(&lab, "worktree = 'pool'");
    let path = lab.bin.join("claude");
    let script = fs::read_to_string(&path).unwrap();
    let answers = "if [ $what = answer ]; then\n";
    assert!(script.contains(answers));
    let looks = format!(
        "{answers}{}",
        LOOKS.replace("@YW@", env!("CARGO_BIN_EXE_yw"))
    );
    fs::write(&path, script.replacen(answers, &looks, 1)).unwrap();

    let item = lab.item(471, "Why is the bill a cent off?");
    let ran = lab.yw(&["run", &item, "--pipeline", "studied"]);
    succeeded(&ran);
    let asked = || {
        ["worktrees/beat", "heartbeat", "edit-check"]
            .map(|route| lab.server.requests_to(&format!("/v1/{route}")))
    };
    let before = asked();
    let again = [
        "run",
        "answer",
        &Lab::key(&ran),
        "Not the total: each line.",
    ];
    succeeded(&lab.yw(&again));
    for (now, before) in asked().into_iter().zip(before) {
        assert!(
            now > before,
            "{:?}: {:?}",
            asked(),
            fs::read_to_string(lab.bin.join("looked"))
        );
    }
    assert_ne!(git(&slot, &["branch", "--show-current"]), "");
    assert_eq!(lab.item_json(&item)["claim"]["branches"], json!({}));
}

#[test]
fn a_run_cut_short_while_it_hands_its_item_over_goes_on_from_there_and_does_nothing_twice() {
    let lab = researching();
    for (number, route, is_killed) in [
        (421, "notes", false),
        (422, "release-owned", false),
        (423, "notes", true),
        (424, "holds", true),
        (425, "release-owned", true),
    ] {
        let case = format!("{route}, killed: {is_killed}");
        let item = lab.item(number, "Why is the bill a cent off?");
        let path = format!("/v1/items/{}/{route}", id(&lab, &item));
        let ran = if is_killed {
            let ran = signalled(&lab, &item, &path, "-KILL");
            if route == "notes" {
                // Nothing of it is on the branch that somebody may have pushed by that name.
                assert_eq!(lab.item_json(&item)["claim"]["branches"], json!({}));
            }
            ran
        } else {
            lab.server.refuse_once("POST", &path);
            lab.yw(&["run", &item, "--pipeline", "research"])
        };
        assert!(!ran.status.success(), "{case}: {}", text(&ran.stdout));
        let key = Lab::key(&ran);
        let told = kept(&lab, &item, &key).standing.state;
        assert_ne!(told, RunState::Answered, "{case}");
        assert_eq!(status(&lab, &key)["reason"], "handover_pending", "{case}");

        let answers = lab.calls("answer");
        let sent = || {
            ["notes", "holds"].map(|route| {
                let path = format!("/v1/items/{}/{route}", id(&lab, &item));
                lab.server.requests_to(&path)
            })
        };
        let before = sent();
        succeeded(&lab.yw(&["run", "resume", &key]));
        is_handed_over(&lab, &item, &key);
        assert_eq!(lab.calls("answer"), answers, "{case}");
        if route == "release-owned" {
            assert_eq!(sent(), before, "{case}: what was done is not sent again");
        }
    }
}

#[test]
fn a_run_that_answered_has_no_work_to_stop_and_whoever_stops_it_has_its_item_handed_over() {
    let lab = researching();
    let item = lab.item(431, "Why is the bill a cent off?");
    let notes = format!("/v1/items/{}/notes", id(&lab, &item));
    let asked = signalled(&lab, &item, &notes, "-TERM");
    succeeded(&asked);
    is_handed_over(&lab, &item, &Lab::key(&asked));

    let item = lab.item(432, "Why is the bill a cent off?");
    let holds = format!("/v1/items/{}/holds", id(&lab, &item));
    lab.server.refuse_once("POST", &holds);
    let key = Lab::key(&lab.yw(&["run", &item, "--pipeline", "research"]));
    let stopped = succeeded(&lab.yw(&["run", "stop", &key]));
    let says = format!("Run {key} has answered, so it has no work to stop.");
    assert!(stopped.starts_with(&says), "{stopped}");
    is_handed_over(&lab, &item, &key);
}

#[test]
fn claims_the_run_did_not_take_stay_with_their_person_and_the_items_beside_it_get_no_note() {
    let lab = researching();
    let claimed = |number: u32| {
        let item = lab.item(number, "Why is the bill a cent off?");
        succeeded(&lab.yw(&["claim", &item]));
        let claim = lab.item_json(&item)["claim"].clone();
        (item, claim["claimed_at"].clone())
    };
    let is_still_held = |item: &str, since: &Value| {
        let claim = lab.item_json(item)["claim"].clone();
        assert_eq!(
            (&claim["state"], &claim["claimed_at"]),
            (&Value::from("working"), since)
        );
    };
    let (own, since) = claimed(441);
    let ran = lab.yw(&["run", &own, "--pipeline", "research"]);
    succeeded(&ran);
    assert_eq!(notes(&lab, &own), [answer_of(&Lab::key(&ran))]);
    assert_eq!(holds(&lab, &own), 1);
    is_still_held(&own, &since);

    let (beside, since) = claimed(442);
    let item = lab.item(443, "Why is the bill a cent off?");
    let ran = lab.yw(&["run", &item, "--pipeline", "research", "--related", &beside]);
    succeeded(&ran);
    is_handed_over(&lab, &item, &Lab::key(&ran));
    is_still_held(&beside, &since);
    assert_eq!((notes(&lab, &beside), holds(&lab, &beside)), (vec![], 0));
}

/// Has alice keep as many files waiting for a note of the item as the server lets her, so that it takes
/// no other for one.
fn takes_no_more_files(lab: &Lab, item: &str) {
    use yw_client::api::NewFile;
    use yw_client::server_url::ServerUrl;
    use yw_client::token::Token;
    use yw_client::{Client, ClientOptions};
    use yw_domain::item::{AttachedFile, FileName, SendingKey};

    let url = ServerUrl::parse(&lab.server.url()).unwrap();
    let token = Token::parse(&lab.alice.token).unwrap();
    let client = Client::new(url, token, ClientOptions::default()).unwrap();
    let item = lab.item_json(item)["item"]["id"].as_u64().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for number in 0..AttachedFile::MOST_DRAFTS {
        let file = NewFile {
            name: FileName::parse("bill.csv").unwrap(),
            key: SendingKey::from_bytes([u8::try_from(number).unwrap(); 32]),
            draft: true,
        };
        let sent = client.attach_file(yw_domain::ids::ItemId(item), &file, b"1.00".to_vec());
        runtime.block_on(sent).unwrap();
    }
}

#[test]
fn a_long_answer_reaches_its_person_though_the_server_takes_no_file_for_it() {
    let lab = researching();
    let long = "Round each line of the bill.\n".repeat(100);
    let long = long.trim_end();
    answers(&lab, 1, long);
    let item = lab.item(451, "Why is the bill a cent off?");
    takes_no_more_files(&lab, &item);
    let ran = lab.yw(&["run", &item, "--pipeline", "research"]);
    succeeded(&ran);
    let key = Lab::key(&ran);
    is_left_to_a_person(&lab, &item, &key);
    let [note] = &notes(&lab, &item)[..] else {
        panic!("{:?}", notes(&lab, &item));
    };
    let begins = format!("Answer of run {key}, step research:\nRound each line of the bill.\n");
    assert!(note.starts_with(&begins), "{note}");
    let rest = note.lines().last().unwrap();
    assert!(rest.contains("run.json"), "{rest}");
    // The whole answer is where the note says.
    let kept = fs::read_to_string(lab.journal(&key)).unwrap();
    assert!(kept.contains(&Value::from(long).to_string()), "{kept}");
}
