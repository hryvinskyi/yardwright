use super::*;
use crate::runs::listen::bob_holds_billing;

#[test]
fn a_question_hold_can_be_recorded_and_lifted_when_item_holds_are_truncated() {
    use yw_client::api::{HoldRequest, HoldUntil, ReasonRequest};
    use yw_client::server_url::ServerUrl;
    use yw_client::token::Token;
    use yw_client::{Client, ClientOptions};
    use yw_domain::ids::{HoldId, ItemId};

    let lab = lab(true);
    let reference = lab.item(84, "Ask a question amid other holds");
    let item = ItemId(lab.item_json(&reference)["item"]["id"].as_u64().unwrap());
    lab.server
        .refuse_once("POST", &format!("/v1/items/{item}/notes"));
    write(&lab.bin, "ask-implement", "");
    let started = succeeded(lab.yw(&["run", &reference]));
    let key = Lab::key(&started);
    assert!(text(&started.stdout).contains("not known to be on its item, resume to put it there"));

    let client = Client::new(
        ServerUrl::parse(&lab.server.url()).unwrap(),
        Token::parse(&lab.alice.token).unwrap(),
        ClientOptions::default(),
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        for n in 0..40 {
            client
                .hold(
                    item,
                    &HoldRequest {
                        until: HoldUntil::NeedsPerson {},
                        text: format!("Wait for decision {n}: {}", "x".repeat(165)),
                        key: None,
                    },
                )
                .await
                .unwrap();
        }
    });
    assert!(
        lab.item_json(&reference)["context"]["holds_left_out"]
            .as_u64()
            .unwrap()
            > 0
    );

    succeeded(lab.yw(&["run", "resume", &key]));
    let path = journal(&lab, &key);
    let mut record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let hold = HoldId(
        record["hold"]
            .as_u64()
            .unwrap_or_else(|| panic!("the run's hold was not recorded: {}", record["hold"])),
    );
    record["hold"] = Value::Null;
    fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    succeeded(lab.yw(&["run", "stop", &key]));
    let answer = runtime.block_on(client.lift(
        item,
        hold,
        &ReasonRequest {
            reason: "Finished".to_owned(),
        },
    ));
    assert_eq!(answer.unwrap_err().code(), "hold_not_found");
}

#[test]
fn an_answer_is_recorded_before_lifting_the_hold() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 81);
    let before = lab.item_json(&item);
    let id = before["item"]["id"].as_u64().unwrap();
    lab.server
        .refuse_once("POST", &format!("/v1/items/{id}/notes"));
    let refused = lab.yw(&["run", "answer", &key, "Use a zero rate."]);
    assert!(!refused.status.success());
    assert_eq!(
        lab.item_json(&item)["context"]["holds"],
        before["context"]["holds"]
    );
    assert_eq!(lab.calls("implement"), 1);
    succeeded(lab.yw(&["run", "answer", &key, "Use a zero rate."]));
    assert_eq!(lab.calls("implement"), 2);
}

/// The question leaves the board as it is answered, so nobody can answer it there any more.
#[test]
fn a_typed_answer_is_kept_when_what_follows_it_fails() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 85);
    let detail = lab.item_json(&item);
    let id = detail["item"]["id"].as_u64().unwrap();
    let hold = detail["context"]["holds"][0]["id"].as_u64().unwrap();
    lab.server
        .refuse_response_once("DELETE", &format!("/v1/items/{id}/holds/{hold}"));
    let cut_off = lab.yw(&["run", "answer", &key, "Use a zero rate."]);
    assert!(!cut_off.status.success());
    let goes_on = format!("yw run resume {key}");
    assert!(
        text(&cut_off.stderr).contains(&goes_on),
        "{}",
        text(&cut_off.stderr)
    );
    assert_eq!(lab.item_json(&item)["context"]["holds"], json!([]));
    assert_eq!(lab.calls("implement"), 1);

    let resumed = succeeded(lab.yw(&["run", "resume", &key]));
    assert_eq!(lab.calls("implement"), 2, "{}", text(&resumed.stdout));
    let prompt = fs::read_to_string(lab.bin.join("implement-prompt-2")).unwrap();
    assert!(prompt.contains("Use a zero rate."), "{prompt}");
}

#[test]
fn an_answered_run_waits_with_its_answer_while_somebody_else_holds_an_area_of_it() {
    let lab = lab(true);
    let item = lab.item(118, "Wait for a refund decision");
    write(&lab.bin, "ask-implement", "");
    let key = Lab::key(&succeeded(lab.yw(&["run", &item, "--area", "api:billing"])));
    succeeded(lab.yw(&["release", &item]));
    bob_holds_billing(&lab);
    let goes_on = format!("yw run resume {key}");
    let ends = format!("yw run stop {key}");
    for tries in [
        ["run", "answer", &key, "Use a zero rate."].as_slice(),
        &["run", "resume", &key],
    ] {
        let refused = lab.yw(tries);
        let said = text(&refused.stderr);
        assert!(!refused.status.success(), "{said}");
        for part in ["bob", "The answer is saved", &goes_on, &ends] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert_eq!(lab.calls("implement"), 1);
    }

    // His claim goes stale.
    lab.server.advance(time::Duration::days(1));
    succeeded(lab.yw(&["run", "resume", &key]));
    let prompt = fs::read_to_string(lab.bin.join("implement-prompt-2")).unwrap();
    assert!(prompt.contains("Use a zero rate."), "{prompt}");
}

#[test]
fn a_first_question_is_posted_despite_truncated_item_notes() {
    let lab = lab(true);
    let item = lab.item(82, "Wait for a refund decision");
    for n in 0..8 {
        succeeded(lab.yw(&["note", &item, &format!("note {n}: {}", "x".repeat(1850))]));
    }
    let before = lab.item_json(&item);
    assert!(before["context"]["notes_left_out"].as_u64().unwrap() > 0);
    write(&lab.bin, "ask-implement", "");
    let started = succeeded(lab.yw(&["run", &item]));
    let key = Lab::key(&started);
    let after = lab.item_json(&item);
    assert_eq!(after["context"]["holds"].as_array().unwrap().len(), 1);
    assert!(
        after["context"]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|note| note["text"]
                .as_str()
                .unwrap()
                .contains(&format!("Run {key} asks:")))
    );
}

#[test]
fn a_recorded_answer_cannot_be_replaced_and_the_same_text_is_allowed_on_another_turn() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 83);
    let item_detail = lab.item_json(&item);
    let id = item_detail["item"]["id"].as_u64().unwrap();
    let hold = item_detail["context"]["holds"][0]["id"].as_u64().unwrap();
    let answer = |text| lab.yw(&["run", "answer", &key, text]);
    lab.server
        .refuse_once("DELETE", &format!("/v1/items/{id}/holds/{hold}"));
    assert!(!answer("Use a zero rate.").status.success());
    assert!(!answer("Use a nonzero rate.").status.success());
    assert_eq!(lab.calls("implement"), 1);
    write(&lab.bin, "ask-implement", "");
    succeeded(answer("Use a zero rate."));
    let pending = lab.item_json(&item);
    assert_eq!(pending["context"]["holds"].as_array().unwrap().len(), 1);
    succeeded(answer("Use a zero rate."));
    let completed = lab.item_json(&item);
    let notes = completed["context"]["notes"].as_array().unwrap();
    assert_eq!(
        notes
            .iter()
            .filter(|note| note["text"].as_str().unwrap().contains("Use a zero rate."))
            .count(),
        2
    );
    assert_eq!(lab.calls("implement"), 3);
}

#[test]
fn remote_answers_continue_a_run_through_two_questions() {
    let lab = lab(true);
    let item = lab.item(108, "Skip refunds of zero");
    let offers = r#"[{"question":"Which fee?","choices":["None","The usual one"]}]"#;
    write(&lab.bin, "ask-implement", offers);
    let child = remote_watcher(&lab, &["run", "--wait-for-answers", &item]);
    let note = question_note(&lab, &item, 1);
    let asked = "asks:\n1. Which fee?\n   a) None\n   b) The usual one\n\nAnswer with";
    assert!(note.contains(asked), "{note}");
    let key = run_of(&note);
    write(&lab.bin, "ask-implement", "");
    record_remote_answer(&lab, &item, &key, 1, "The fee should be zero.");
    question_note(&lab, &item, 2);
    assert_eq!(
        lab.calls("implement"),
        2,
        "the previous turn must not repeat"
    );
    record_remote_answer(&lab, &item, &key, 2, "Include the case in the tests.");
    let output = finish_remote_watcher(child);
    assert!(text(&output.stdout).contains("waits for you on"));
    for stream in [&output.stdout, &output.stderr] {
        assert!(!text(stream).contains("The fee should be zero."));
        assert!(!text(stream).contains("Include the case in the tests."));
    }
    assert!(
        fs::read_to_string(lab.bin.join("implement-prompt-3"))
            .unwrap()
            .contains("Include the case in the tests.")
    );
    assert_eq!(
        (lab.calls("implement"), lab.calls("review"), lab.creates()),
        (3, 1, 1)
    );
}

#[test]
fn remote_watchers_do_not_drive_the_same_answer_twice() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 109);
    let first = remote_watcher(&lab, &["run", "watch", &key]);
    let second = remote_watcher(&lab, &["run", "watch", &key]);
    record_remote_answer(&lab, &item, &key, 1, "Apply a zero rate.");
    finish_remote_watcher(first);
    finish_remote_watcher(second);
    assert_eq!(
        (lab.calls("implement"), lab.calls("review"), lab.creates()),
        (2, 1, 1)
    );
}

fn remote_watcher(lab: &Lab, args: &[&str]) -> std::process::Child {
    use std::process::Stdio;

    lab.process(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn finish_remote_watcher(child: std::process::Child) -> std::process::Output {
    succeeded(wait_for_watcher(child))
}

/// The output of a watcher that ends by itself. It waits five seconds after each step the server
/// gave no decision on, so the time it may take leaves room for several of them on a busy machine.
fn wait_for_watcher(mut child: std::process::Child) -> std::process::Output {
    let deadline = Instant::now() + Duration::from_mins(1);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            let output = child.wait_with_output().unwrap();
            panic!(
                "watch did not finish: {} {}",
                text(&output.stdout),
                text(&output.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    child.wait_with_output().unwrap()
}

fn question_note(lab: &Lab, item: &str, turn: u32) -> String {
    let deadline = Instant::now() + Duration::from_secs(15);
    let suffix = format!("Question turn {turn}.");
    loop {
        let detail = lab.item_json(item);
        let context = &detail["context"];
        if !context["holds"].as_array().unwrap().is_empty()
            && let Some(note) = context["notes"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|note| note["text"].as_str().filter(|text| text.ends_with(&suffix)))
        {
            return note.to_owned();
        }
        assert!(Instant::now() < deadline, "the run did not ask turn {turn}");
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// Answers `run` here. Its question is on the server a moment before the process that asked it lets
/// the run go, and the answer is given again until then.
fn answered_by_hand(lab: &Lab, run: &str, answer: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let answered = lab.yw(&["run", "answer", run, answer]);
        if Instant::now() >= deadline || !text(&answered.stderr).contains("is at work in process") {
            succeeded(answered);
            return;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn record_remote_answer(lab: &Lab, item: &str, run: &str, turn: u32, text: &str) {
    use yw_client::api::RunNoteKind;
    use yw_client::server_url::ServerUrl;
    use yw_client::token::Token;
    use yw_client::{Client, ClientOptions};
    use yw_domain::ids::ItemId;

    let item = ItemId(lab.item_json(item)["item"]["id"].as_u64().unwrap());
    let client = Client::new(
        ServerUrl::parse(&lab.server.url()).unwrap(),
        Token::parse(&lab.alice.token).unwrap(),
        ClientOptions::default(),
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let note = format!("Answer to run {run}:\n{text}");
    runtime
        .block_on(client.note_run_turn(item, run, turn, RunNoteKind::Answer, &note))
        .unwrap();
}

#[test]
fn a_watcher_outlasts_a_server_that_gives_no_decision_on_any_step_of_an_answer() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 110);
    let pending = lab.item_json(&item);
    let id = pending["item"]["id"].as_u64().unwrap();
    let hold = pending["context"]["holds"][0]["id"].as_u64().unwrap();
    record_remote_answer(&lab, &item, &key, 1, "Use a zero rate.");
    lab.server.refuse_once("GET", "/v1/run-questions");
    lab.server.refuse_once("GET", "/v1/status");
    lab.server
        .refuse_response_once("DELETE", &format!("/v1/items/{id}/holds/{hold}"));

    let output = finish_remote_watcher(remote_watcher(&lab, &["run", "watch", &key]));
    assert!(text(&output.stdout).contains("waits for you on"));
    assert_eq!(
        (lab.calls("implement"), lab.calls("review"), lab.creates()),
        (2, 1, 1)
    );
}

#[test]
fn a_question_the_server_did_not_take_is_put_on_the_item_again_while_the_run_waits() {
    let lab = lab(true);
    let item = lab.item(117, "Skip refunds of zero");
    let id = lab.item_json(&item)["item"]["id"].as_u64().unwrap();
    lab.server
        .refuse_once("POST", &format!("/v1/items/{id}/notes"));
    write(&lab.bin, "ask-implement", "");
    let child = remote_watcher(&lab, &["run", "--wait-for-answers", &item]);
    let key = run_of(&question_note(&lab, &item, 1));
    record_remote_answer(&lab, &item, &key, 1, "Use a zero rate.");
    let told = text(&finish_remote_watcher(child).stdout);
    let asked = format!("1. Is a refund of zero charged a fee?\nAnswer with yw run answer {key}");
    assert_eq!(told.matches(&asked).count(), 1, "{told}");
    assert_eq!(lab.calls("implement"), 2);
}

#[test]
fn a_watcher_stays_with_a_run_that_was_answered_by_hand_and_asks_again() {
    let lab = lab(true);
    let item = lab.item(118, "Skip refunds of zero");
    write(&lab.bin, "ask-implement", "");
    let child = remote_watcher(&lab, &["run", "--wait-for-answers", &item]);
    let key = run_of(&question_note(&lab, &item, 1));
    write(&lab.bin, "ask-implement", "");
    answered_by_hand(&lab, &key, "Use a zero rate.");
    question_note(&lab, &item, 2);
    record_remote_answer(&lab, &item, &key, 2, "Include the case in the tests.");
    let output = finish_remote_watcher(child);
    assert!(text(&output.stdout).contains("waits for you on"));
    assert_eq!(lab.calls("implement"), 3);
}

#[test]
fn a_run_that_would_wait_for_answers_does_not_start_on_a_server_that_keeps_none() {
    let lab = lab(true);
    let item = lab.item(119, "Skip refunds of zero");
    lab.server.omit_route_once("GET", "/v1/run-questions");
    let refused = lab.yw(&["run", "--wait-for-answers", &item]);
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("older than this client"));
    assert_eq!(lab.calls("implement"), 0);
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
}

#[test]
fn a_run_is_stopped_while_its_watcher_is_about_to_take_the_answer() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 123);
    record_remote_answer(&lab, &item, &key, 1, "Use a zero rate.");
    let checks = lab.server.requests_to("/v1/status");
    let child = remote_watcher(&lab, &["run", "watch", &key]);
    let deadline = Instant::now() + Duration::from_secs(20);
    lab.server.delay_answers(Duration::from_millis(1500));
    while lab.server.requests_to("/v1/status") == checks {
        assert!(
            Instant::now() < deadline,
            "the watcher did not check the claim"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(50));
    lab.server.delay_answers(Duration::ZERO);

    let stopped = succeeded(lab.yw(&["run", "stop", &key]));
    assert!(text(&stopped.stdout).contains("stopped"));
    wait_for_watcher(child);
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn a_watcher_ends_at_a_server_that_keeps_no_answers() {
    let lab = lab(true);
    let (_, key) = waiting(&lab, 122);
    lab.server.omit_route_once("GET", "/v1/run-questions");
    let ended = wait_for_watcher(remote_watcher(&lab, &["run", "watch", &key]));
    assert!(!ended.status.success());
    assert!(text(&ended.stderr).contains("older than this client"));
}

#[test]
fn an_answer_waits_while_a_related_claim_is_stale() {
    let lab = lab(true);
    let related = lab.item(120, "Round the refund");
    succeeded(lab.yw(&["claim", &related]));
    let item = lab.item(121, "Skip refunds of zero");
    write(&lab.bin, "ask-implement", "");
    let key = Lab::key(&succeeded(lab.yw(&["run", "--related", &related, &item])));
    record_remote_answer(&lab, &item, &key, 1, "Use a zero rate.");
    lab.server.advance(time::Duration::hours(2));

    let refused = wait_for_watcher(remote_watcher(&lab, &["run", "watch", &key]));
    let why = text(&refused.stderr);
    let id = lab.item_json(&related)["item"]["id"].clone();
    let renew = format!("Renew it by yw claim {id}, then use yw run watch {key}.");
    assert!(why.contains(&renew), "{why}");
    assert_eq!(lab.calls("implement"), 1);

    succeeded(lab.yw(&["claim", &related]));
    finish_remote_watcher(remote_watcher(&lab, &["run", "watch", &key]));
    assert_eq!(lab.calls("implement"), 2);
}

/// The key of the run that wrote this question note.
fn run_of(note: &str) -> String {
    let rest = note.strip_prefix("Run ").unwrap();
    rest.split_once(" asks:").unwrap().0.to_owned()
}

#[test]
fn remote_watcher_leaves_the_run_available_to_stop_while_waiting() {
    let lab = lab(true);
    let (_item, key) = waiting(&lab, 111);
    let child = remote_watcher(&lab, &["run", "watch", &key]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while lab.server.requests_to("/v1/run-questions") == 0 {
        assert!(Instant::now() < deadline, "watch did not ask for answers");
        std::thread::sleep(Duration::from_millis(100));
    }

    succeeded(lab.yw(&["run", "stop", &key]));
    finish_remote_watcher(child);
    assert_eq!(
        (lab.calls("implement"), lab.calls("review"), lab.creates()),
        (1, 0, 0)
    );
}

#[test]
fn remote_watch_renews_a_stale_claim_that_still_belongs_to_the_run() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 112);
    record_remote_answer(&lab, &item, &key, 1, "Use a zero rate.");
    let id = lab.item_json(&item)["item"]["id"].as_u64().unwrap();
    lab.server.advance(time::Duration::hours(2));
    let status: Value =
        serde_json::from_slice(&succeeded(lab.yw(&["status", "--json"])).stdout).unwrap();
    assert!(
        status["stale"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["item"]["id"] == id)
    );

    let result = finish_remote_watcher(remote_watcher(&lab, &["run", "watch", &key]));
    assert!(text(&result.stdout).contains("waits for you on"));
    assert_eq!(
        (lab.calls("implement"), lab.calls("review"), lab.creates()),
        (2, 1, 1)
    );
}

#[test]
fn remote_watch_refuses_a_replacement_claim_from_the_same_member() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 113);
    record_remote_answer(&lab, &item, &key, 1, "Use a zero rate.");
    let original = lab.item_json(&item)["claim"]["claimed_at"].clone();
    succeeded(lab.yw(&["release", &item]));
    lab.server.advance(time::Duration::seconds(1));
    succeeded(lab.yw(&["claim", &item]));
    let replacement = lab.item_json(&item);
    assert_ne!(replacement["claim"]["claimed_at"], original);
    assert!(
        !replacement["context"]["holds"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let result = wait_for_watcher(remote_watcher(&lab, &["run", "watch", &key]));
    assert!(!result.status.success());
    let why = text(&result.stderr);
    let id = replacement["item"]["id"].to_string();
    for command in [
        format!("yw run stop {key}"),
        format!("yw release {id}"),
        format!("yw run {id} --from {key}"),
    ] {
        assert!(why.contains(&command), "{command}: {why}");
    }
    assert_eq!(
        (lab.calls("implement"), lab.calls("review"), lab.creates()),
        (1, 0, 0)
    );

    // It left no commit to begin from.
    succeeded(lab.yw(&["run", "stop", &key]));
    succeeded(lab.yw(&["release", &id]));
    succeeded(lab.yw(&["run", &id]));
    assert_eq!(lab.calls("implement"), 2);
}

fn waiting_after_an_interrupted_reclaim(lab: &Lab, number: u32, applied: bool) -> (String, String) {
    let (item, key) = waiting(lab, number);
    let before = lab.item_json(&item);
    let id = before["item"]["id"].as_u64().unwrap();
    let route = format!("/v1/items/{id}/claim");
    record_remote_answer(lab, &item, &key, 1, "Use a zero rate.");
    if applied {
        lab.server.refuse_response_once("POST", &route);
    } else {
        lab.server.refuse_once("POST", &route);
    }
    let asked = lab.server.requests_to(&route);
    let mut watcher = remote_watcher(lab, &["run", "watch", &key]);
    let deadline = Instant::now() + Duration::from_secs(20);
    while lab.server.requests_to(&route) == asked {
        assert!(Instant::now() < deadline, "the run did not claim its item");
        std::thread::sleep(Duration::from_millis(50));
    }
    watcher.kill().unwrap();
    watcher.wait().unwrap();
    let after = lab.item_json(&item);
    assert_eq!(after["claim"]["claimed_at"], before["claim"]["claimed_at"]);
    assert!(after["context"]["holds"].as_array().unwrap().is_empty());
    assert_eq!(lab.calls("implement"), 1);
    (item, key)
}

#[test]
fn web_answer_recovers_when_claim_renewal_is_temporarily_unavailable() {
    check_resumed_web_answer(114, false);
}

#[test]
fn web_answer_recovers_when_the_successful_renewal_receipt_is_lost() {
    check_resumed_web_answer(115, true);
}

fn check_resumed_web_answer(number: u32, applied: bool) {
    let lab = lab(true);
    let (_, key) = waiting_after_an_interrupted_reclaim(&lab, number, applied);
    let resumed = finish_remote_watcher(remote_watcher(&lab, &["run", "watch", &key]));
    assert!(text(&resumed.stdout).contains("waits for you on"));
    assert_eq!(
        (lab.calls("implement"), lab.calls("review"), lab.creates()),
        (2, 1, 1)
    );
}

#[test]
fn a_resumed_run_claims_an_item_that_nobody_holds_any_more_and_goes_on_with_its_saved_answer() {
    let lab = lab(true);
    let (item, key) = waiting_after_an_interrupted_reclaim(&lab, 117, false);
    let id = lab.item_json(&item)["item"]["id"].as_u64().unwrap();
    let watched = || {
        let watched = wait_for_watcher(remote_watcher(&lab, &["run", "watch", &key]));
        let said = text(&watched.stderr);
        assert!(!watched.status.success(), "{said}");
        assert!(said.contains(&format!("yw run resume {key}")), "{said}");
        assert!(!said.contains("yw run stop"), "{said}");
    };
    succeeded(lab.yw(&["release", &item]));
    lab.server.advance(time::Duration::seconds(1));
    watched();
    // Its new claim is made, and the run does not hear of it.
    lab.server
        .refuse_response_once("POST", &format!("/v1/items/{id}/claim"));
    let resume = || wait_for_watcher(remote_watcher(&lab, &["run", "resume", &key]));
    let unheard = resume();
    let said = text(&unheard.stderr);
    assert!(!unheard.status.success(), "{said}");
    assert!(said.contains("The answer is saved"), "{said}");
    assert_eq!(lab.calls("implement"), 1);
    watched();

    let result = resume();
    assert!(result.status.success(), "{}", text(&result.stderr));
    assert_eq!(
        (lab.calls("implement"), lab.calls("review"), lab.creates()),
        (2, 1, 1)
    );
}

#[test]
fn a_saved_answer_does_not_take_over_a_claim_that_replaced_the_runs_own() {
    let lab = lab(true);
    let (item, key) = waiting_after_an_interrupted_reclaim(&lab, 116, false);
    let original = lab.item_json(&item)["claim"]["claimed_at"].clone();
    succeeded(lab.yw(&["release", &item]));
    lab.server.advance(time::Duration::seconds(1));
    succeeded(lab.yw(&["claim", &item]));
    let replacement = lab.item_json(&item);
    assert_ne!(replacement["claim"]["claimed_at"], original);
    for goes_on in ["watch", "resume"] {
        let result = wait_for_watcher(remote_watcher(&lab, &["run", goes_on, &key]));
        let said = text(&result.stderr);
        assert!(!result.status.success(), "{goes_on}: {said}");
        assert!(said.contains("a newer one"), "{goes_on}: {said}");
        assert_eq!(lab.item_json(&item)["claim"], replacement["claim"]);
    }
    assert_eq!(
        (lab.calls("implement"), lab.calls("review"), lab.creates()),
        (1, 0, 0)
    );
}
