//! What the server hears of a run and of its steps from the process at its work, and what the run
//! does when the server cannot hear it.

use std::os::unix::fs::PermissionsExt;

use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use yw_domain::report::MachineId;
use yw_domain::run::step::{RunStep, RunStepBody};
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::run::{ChecksTally, RunReport, RunState};

use super::profiles::configured;
use super::publication::{says_instead, tells_a_story};
use super::tool_servers::TRACKER;
use super::*;

/// The requests that reported the run `key`, oldest first.
fn sent(lab: &Lab, key: &str) -> Vec<RunReport> {
    let route = format!("PUT /v1/runs/{key}\n");
    lab.server
        .request_log()
        .iter()
        .filter(|request| request.starts_with(&route))
        .map(|request| serde_json::from_str(request.split_once("\n\n").unwrap().1).unwrap())
        .collect()
}

/// What the server keeps of the run `key` of `item`.
pub(super) fn kept(lab: &Lab, item: &str, key: &str) -> RunReport {
    let id = lab.item_json(item)["item"]["id"].as_u64().unwrap();
    lab.server.reported_run(&lab.alice, id, key).unwrap()
}

fn file(lab: &Lab, key: &str) -> PathBuf {
    lab.journal(key).with_file_name("report.json")
}

/// What the agent of the next runs says while it works, once it started a helper it does not wait
/// for.
fn says(lab: &Lab, words: &str) {
    let helper = json!({
        "type": "system", "subtype": "task_started", "task_id": "h-1", "tool_use_id": null,
        "subagent_type": "Explore", "description": "Find who charges fees", "prompt": "Name them.",
    });
    let content = json!([{"type": "text", "text": words}]);
    let line = json!({
        "type": "assistant", "message": {"content": content}, "parent_tool_use_id": null,
    });
    fs::write(
        lab.bin.join("prints-implement"),
        format!("{helper}\n{line}\n"),
    )
    .unwrap();
}

/// The steps the server keeps of the run `key`, each in a few words. None is missing.
fn steps(lab: &Lab, key: &str) -> Vec<String> {
    let steps = lab.server.run_steps(&lab.alice, key).unwrap();
    let numbers = steps.iter().map(|step| step.seq);
    assert!(numbers.eq(1..=u64::try_from(steps.len()).unwrap()));
    steps.iter().map(in_short).collect()
}

fn in_short(step: &RunStep) -> String {
    match &step.body {
        RunStepBody::Entered {
            state,
            round,
            program,
        } => {
            let state = serde_json::to_value(state).unwrap();
            let program = program.iter().map(|program| format!(" by {program}"));
            let words = format!("{} {round}", state.as_str().unwrap());
            words + &program.collect::<String>()
        }
        RunStepBody::Said { text, .. } => format!("said: {}", text.start()),
        RunStepBody::Checked { name, passed, .. } => format!("{name}: {passed}"),
        RunStepBody::Asked { text } => format!("asked: {}", text.start()),
        RunStepBody::Lost => "lost".to_owned(),
        RunStepBody::HelperStarted { title, .. } => format!("helper: {title}"),
        RunStepBody::HelperEnded { state, .. } => format!("helper {state:?}"),
        RunStepBody::Called { title, .. } => format!("called: {title}"),
        RunStepBody::Answered { failed, .. } => format!("answered, failed: {failed}"),
        other => panic!("{other:?}"),
    }
}

/// How often the server was spoken to of the run `key`.
fn requests_of(lab: &Lab, key: &str) -> usize {
    let log = lab.server.request_log();
    let named = |request: &&String| request.lines().next().unwrap().contains(key);
    log.iter().filter(named).count()
}

/// A run whose agent asked something, and which waits for the answer: its item and its key.
fn asking(lab: &Lab, number: u32) -> (String, String) {
    let item = lab.item(number, "Skip refunds of zero");
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let asked = lab.yw(&["run", &item]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    (item, Lab::key(&asked))
}

#[test]
fn the_server_hears_where_a_run_stands_until_its_pull_request_is_merged() {
    let lab = lab(true);
    says(&lab, "I skip a refund of zero.");
    tells_a_story(&lab);
    says_instead(
        &lab,
        "The fee is shown.",
        r#"'"$PWD"'/refund.rs shows @bob the fee. Fixes #42"#,
    );
    let item = lab.item(90, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);

    let waits = kept(&lab, &item, &key);
    assert_eq!(waits.standing.state, RunState::WaitingForPerson);
    assert_eq!(waits.standing.round, 1);
    assert_eq!(waits.standing.checks, ChecksTally::new(1, 1).ok());
    let sessions = waits.sessions.unwrap();
    assert_eq!(sessions.all()[0].agent.program.as_str(), "Claude Code");
    let claimed = &lab.item_json(&item)["claim"]["claimed_at"];
    let claimed = OffsetDateTime::parse(claimed.as_str().unwrap(), &Rfc3339).unwrap();
    assert_eq!(waits.items.all()[0].claimed_at, Some(claimed));
    let state = lab.journal(&key).ancestors().nth(4).unwrap().to_owned();
    let id = fs::read(state.join("machine-id")).unwrap();
    let id: MachineId = serde_json::from_slice(&id).unwrap();
    let works_on = |report: &RunReport| report.machine.as_ref().map(|machine| machine.id.clone());
    let reports = sent(&lab, &key);
    assert!(
        reports
            .iter()
            .all(|report| works_on(report) == Some(id.clone()))
    );
    let numbers: Vec<_> = reports.iter().map(|report| report.seq).collect();
    assert!(numbers.is_sorted_by(|a, b| a < b), "{numbers:?}");
    let changes = [
        "Refunds of zero are free.".to_owned(),
        "refund.rs shows @bob the fee. Fixes issue 42".to_owned(),
    ];
    let checks = ["tests".to_owned()];
    let story = Story::new(
        "Skip refunds of zero",
        "They cost a fee.",
        &changes,
        &checks,
    );
    let story = story.map(|story| PublishedStory {
        story,
        pull: "acme/api#7".parse().unwrap(),
        shared: false,
    });
    for report in &reports {
        let is_published = report.standing.state == RunState::WaitingForPerson;
        assert_eq!(report.story, story.clone().filter(|_| is_published));
    }
    let mut done = vec![
        "preparing 1",
        "implementing 1 by Claude Code",
        "helper: Find who charges fees",
        "said: I skip a refund of zero.",
        "helper Stopped",
        "said: The browser tests were not run here.",
        "checking 1",
        "tests: true",
        "reviewing 1 by Claude Code",
        "said: Approved. It found nothing to change.",
        "publishing 1",
        "waiting_for_person 1",
    ];
    assert_eq!(steps(&lab, &key), done);

    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    report_merge(&lab);
    let settled = lab.yw(&["run", "status"]);
    assert!(settled.status.success(), "{}", text(&settled.stderr));
    let merged = kept(&lab, &item, &key);
    assert_eq!(merged.standing.state, RunState::Merged);
    assert_eq!(merged.story, story);
    done.push("merged 1");
    assert_eq!(steps(&lab, &key), done);
    let before = requests_of(&lab, &key);
    lab.yw(&["run", "status"]);
    assert_eq!(requests_of(&lab, &key), before, "nothing new was said");
}

#[test]
fn a_run_goes_on_without_a_tool_server_that_did_not_start_and_its_steps_name_it() {
    let lab = lab(true);
    configured(&lab, TRACKER);
    let servers = json!([{"name": "tracker", "status": "failed"}]);
    let started = json!({
        "type": "system", "subtype": "init", "cwd": "/work", "mcp_servers": servers,
    });
    write(&lab.bin, "prints-implement", &format!("{started}\n"));
    let item = lab.item(99, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let out = text(&ran.stdout);
    let why = text(&ran.stderr);
    assert!(out.contains("waits for you on acme/api#"), "{out}{why}");
    let told = steps(&lab, &Lab::key(&ran));
    assert_eq!(
        told[1..4],
        [
            "implementing 1 by Claude Code",
            "called: Connect the tool server tracker",
            "answered, failed: true",
        ]
    );
}

#[test]
fn a_run_stopped_while_the_server_is_away_is_reported_once_the_server_is_back() {
    let lab = lab(true);
    let item = lab.item(91, "Skip refunds of zero");
    fs::write(lab.bin.join("hang-implement"), "").unwrap();
    let mut running = lab
        .process(&["run", &item])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(running.stdout.take().unwrap());
    let mut first = String::new();
    out.read_line(&mut first).unwrap();
    let key = Lab::key_in(&first);
    let waited = Instant::now();
    while !lab.bin.join("agent").exists() && waited.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(50));
    }

    lab.server.stop();
    let asked = Command::new("kill")
        .args(["-TERM", &running.id().to_string()])
        .status()
        .unwrap();
    assert!(asked.success());
    running.wait().unwrap();
    lab.server.start_again().unwrap();
    assert_eq!(
        kept(&lab, &item, &key).standing.state,
        RunState::Implementing
    );

    let listed = lab.yw(&["run", "status"]);
    assert!(listed.status.success(), "{}", text(&listed.stderr));
    assert_eq!(kept(&lab, &item, &key).standing.state, RunState::Stopped);
    assert_eq!(steps(&lab, &key).last().unwrap(), "stopped 1");
}

#[test]
fn a_lost_answer_and_a_lost_record_of_what_was_said_leave_no_run_silent() {
    let lab = lab(true);
    let (item, key) = asking(&lab, 92);
    let asked = kept(&lab, &item, &key);
    assert_eq!(asked.standing.state, RunState::WaitingForAnswer);

    fs::remove_file(file(&lab, &key)).unwrap();
    lab.server
        .refuse_response_once("PUT", &format!("/v1/runs/{key}"));
    let answered = lab.yw(&["run", "answer", &key, "No fee is charged."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));

    let last = kept(&lab, &item, &key);
    assert_eq!(last.standing.state, RunState::WaitingForPerson);
    assert!(last.seq > asked.seq, "{} after {}", last.seq, asked.seq);
}

#[test]
fn a_server_that_keeps_no_runs_is_told_once_and_the_run_goes_on() {
    let lab = lab(true);
    let (item, key) = asking(&lab, 93);
    let before = sent(&lab, &key).len();
    lab.server
        .omit_route_once("PUT", &format!("/v1/runs/{key}"));

    let answered = lab.yw(&["run", "answer", &key, "No fee is charged."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert!(text(&answered.stdout).contains("waits for you on acme/api#"));
    assert_eq!(sent(&lab, &key).len(), before + 1);
    assert_eq!(
        kept(&lab, &item, &key).standing.state,
        RunState::WaitingForAnswer
    );
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert_eq!(log.matches("report_unsupported").count(), 1, "{log}");
}

#[test]
fn a_server_that_keeps_no_words_for_runs_is_asked_once_and_the_run_goes_on() {
    let lab = lab(true);
    let (_, key) = asking(&lab, 97);
    let path = format!("/v1/runs/{key}/words");
    let before = lab.server.requests_to(&path);
    lab.server.omit_route_once("GET", &path);
    let answered = lab.yw(&["run", "answer", &key, "No fee is charged."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert!(text(&answered.stdout).contains("waits for you on acme/api#"));
    assert_eq!(lab.server.requests_to(&path), before + 1);
}

#[test]
fn a_server_that_fails_to_say_whether_anything_was_said_is_asked_again_and_the_run_goes_on() {
    let lab = lab(true);
    let (_, key) = asking(&lab, 98);
    let path = format!("/v1/runs/{key}/words");
    let before = lab.server.requests_to(&path);
    lab.server.refuse_once("GET", &path);
    let answered = lab.yw(&["run", "answer", &key, "No fee is charged."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert!(text(&answered.stdout).contains("waits for you on acme/api#"));
    assert!(lab.server.requests_to(&path) > before + 1);
}

#[test]
fn a_run_cut_off_tells_that_steps_were_lost_and_goes_on_after_the_last_whole_one() {
    let lab = lab(true);
    let item = lab.item(94, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-implement"), "").unwrap();
    let crashed = lab.yw(&["run", &item]);
    assert!(!crashed.status.success());
    let key = Lab::key(&crashed);
    let file = lab.journal(&key).with_file_name("steps.jsonl");
    let whole = fs::read_to_string(&file).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
    fs::write(&file, format!("{whole}{{\"seq\":3,\"at\":")).unwrap();

    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    let told = steps(&lab, &key);
    let started = ["preparing 1", "implementing 1 by Claude Code", "lost"];
    assert_eq!(told[..3], started);
    assert_eq!(told[4..].first().unwrap(), "checking 1");
    assert_eq!(told.last().unwrap(), "waiting_for_person 1");
}

#[test]
fn steps_go_on_after_the_servers_when_this_machine_lost_its_own_or_an_answer() {
    let lab = lab(true);
    let (_, key) = asking(&lab, 95);
    let mut told = steps(&lab, &key);
    let asked = [
        "waiting_for_answer 1",
        "asked: Is a refund of zero charged a fee?",
    ];
    assert_eq!(told[told.len() - 2..], asked);

    fs::remove_file(lab.journal(&key).with_file_name("steps.jsonl")).unwrap();
    lab.server
        .refuse_response_once("POST", &format!("/v1/runs/{key}/steps"));
    let answered = lab.yw(&["run", "answer", &key, "No fee is charged."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    told.extend([
        "lost".to_owned(),
        "implementing 1 by Claude Code".to_owned(),
    ]);
    let all = steps(&lab, &key);
    assert_eq!(all[..told.len()], told);
    assert_eq!(all.last().unwrap(), "waiting_for_person 1");
}

#[test]
fn a_run_tells_what_it_changed_once_its_work_is_committed() {
    let lab = lab(true);
    let (_, key) = asking(&lab, 97);
    assert_eq!(lab.server.run_changes(&lab.alice, &key).unwrap(), None);
    let answered = lab.yw(&["run", "answer", &key, "No fee is charged."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    let changes = lab.server.run_changes(&lab.alice, &key).unwrap().unwrap();
    let paths = changes.files().iter().map(|file| file.path.as_str());
    assert!(paths.clone().any(|path| path == "refund.rs"), "{changes:?}");
    let last = steps(&lab, &key);
    assert_eq!(last.last().unwrap(), "waiting_for_person 1");
}

#[test]
fn a_server_that_keeps_no_changes_is_told_once_and_still_hears_where_the_run_stands() {
    let lab = lab(true);
    let (item, key) = asking(&lab, 98);
    lab.server
        .omit_route_once("PUT", &format!("/v1/runs/{key}/changes"));
    let answered = lab.yw(&["run", "answer", &key, "No fee is charged."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert_eq!(lab.server.run_changes(&lab.alice, &key).unwrap(), None);
    let last = kept(&lab, &item, &key);
    assert_eq!(last.standing.state, RunState::WaitingForPerson);
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert_eq!(log.matches("changes_unsupported").count(), 1, "{log}");
}

#[test]
fn a_server_that_takes_no_steps_is_told_once_and_still_hears_where_the_run_stands() {
    let lab = lab(true);
    let (item, key) = asking(&lab, 96);
    let before = steps(&lab, &key);
    lab.server
        .omit_route_once("POST", &format!("/v1/runs/{key}/steps"));
    let answered = lab.yw(&["run", "answer", &key, "No fee is charged."]);
    assert!(answered.status.success(), "{}", text(&answered.stderr));
    assert_eq!(steps(&lab, &key), before);
    let last = kept(&lab, &item, &key);
    assert_eq!(last.standing.state, RunState::WaitingForPerson);
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    assert_eq!(log.matches("steps_unsupported").count(), 1, "{log}");
}
