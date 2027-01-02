//! The form in which a run is written down.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tempfile::TempDir;
use time::OffsetDateTime;

use yw_domain::item::SendingKey;
use yw_domain::run::agents::{AgentProgramName, RunAgent};
use yw_domain::run::sessions::RunSessions;
use yw_domain::run::turns::{FilesWentBack, GoBack, GoBackTo, TurnNumber};
use yw_domain::run::wishes::{ChosenAgents, WordsWish};
use yw_domain::run::words::{RunWords, SaidToRun, WordPictures};
use yw_run::{Spent, Step};
use yw_run_local::RunFile;

use super::*;
use crate::commands::run::journal::record::{CiOutcome, Destination, Policy};
use crate::commands::run::sample::{
    after_turns, answered, asked_to_look, followed, in_session, published, record, sorted,
    to_go_back, went_back, with_settings,
};

#[path = "envelope_begun_tests.rs"]
mod begun_tests;

/// A journal in `dir` whose run is written as `text`; as nothing yet when that is none.
fn journal(dir: &TempDir, text: Option<&str>) -> Journal {
    let key = RunKey::parse("r-0123456789ab").unwrap();
    let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
    if let Some(text) = text {
        private_file::write(&journal.dir.join(RUN), text, &journal.principal).unwrap();
    }
    journal
}

#[test]
fn a_run_that_follows_no_pipeline_of_its_own_is_written_as_every_yw_reads_it() {
    let dir = TempDir::new().unwrap();
    let journal = journal(&dir, None);
    let record = record(vec![], true);
    journal.write(&record).unwrap();
    let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
    assert_eq!(text, serde_json::to_string_pretty(&record).unwrap());
    assert_eq!(journal.read().unwrap(), record);
}

#[test]
fn a_run_with_a_pipeline_of_its_own_is_no_record_to_a_yw_that_knows_no_envelope() {
    let dir = TempDir::new().unwrap();
    let journal = journal(&dir, None);
    let record = followed(vec![]);
    journal.write(&record).unwrap();
    let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
    assert!(serde_json::from_str::<Record>(&text).is_err());
    let envelope = json!({
        "contract": 1, "run": "r-0123456789ab", "item": 1, "state": "implementing",
        "pipeline": "bug", "record": record,
    });
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), envelope);
    assert_eq!(journal.read().unwrap(), record);
}

/// The same record of a run that began its first session.
fn in_its_first(mut record: Record) -> Record {
    let agent = RunAgent {
        program: AgentProgramName::parse("Some Agent").unwrap(),
        model: None,
        effort: None,
    };
    let began_at = OffsetDateTime::UNIX_EPOCH;
    record.progress.sessions = Some(RunSessions::begun(None, agent, began_at));
    record
}

/// The same record once the person of its run asked for a new session.
fn asked_anew(mut record: Record) -> Record {
    let said = SaidToRun {
        key: SendingKey::parse("w-1").unwrap(),
        text: RunWords::parse("Start over.").unwrap(),
        pictures: WordPictures::default(),
        wish: Some(WordsWish::new(true, None).unwrap()),
    };
    let told = record
        .progress
        .run
        .after(Step::Told(said), Spent::default());
    record.progress.run = told.unwrap();
    record
}

/// The same record once its person had the usual agent of the machine go on with its run.
fn led_by_another(mut record: Record) -> Record {
    let file = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
    let mut settings = RunFile::parse(file).unwrap().settings;
    settings.chosen = Some(ChosenAgents { profile: None });
    record.policy = Some(Policy {
        settings,
        base_chosen: false,
        implementer: "Some Agent".to_owned(),
        reviewer: "Some Agent".to_owned(),
        isolations: BTreeMap::new(),
        extensions: Vec::new(),
    });
    record
}

/// A yw that knows no reviews on request reads no such state, and would take the same words for its agent.
#[test]
fn a_run_that_was_asked_for_a_review_is_left_alone_by_a_yw_that_knows_none_also_once_that_is_over()
{
    for (steps, state) in [
        (vec![], "preparing"),
        (vec![Step::Stopped], "waiting_for_person"),
    ] {
        let dir = TempDir::new().unwrap();
        let journal = journal(&dir, None);
        let published = in_its_first(published(CiOutcome::Accepted, false));
        let record = asked_to_look(published, steps);
        journal.write(&record).unwrap();
        let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            (&written["contract"], &written["state"]),
            (&json!(2), &json!(state))
        );
        assert_eq!(journal.read().unwrap(), record);
    }
}

/// A yw that knows no sessions would go on with the conversation or the agent before, or drop the wish.
#[test]
fn a_run_of_several_sessions_or_agents_or_that_is_to_have_them_is_left_alone_by_a_yw_that_knows_none()
 {
    for (record, contract) in [
        (in_its_first(record(vec![], true)), None),
        (in_its_first(followed(vec![])), Some(1)),
        (in_session(record(vec![], true), 2, 40), Some(2)),
        (in_session(followed(vec![]), 2, 40), Some(2)),
        (asked_anew(in_its_first(record(vec![], true))), Some(2)),
        (led_by_another(in_its_first(record(vec![], true))), Some(2)),
    ] {
        let dir = TempDir::new().unwrap();
        let journal = journal(&dir, None);
        journal.write(&record).unwrap();
        let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["contract"].as_u64(), contract, "{text}");
        let is_alone = serde_json::from_str::<Record>(&text).is_ok();
        assert_eq!(is_alone, contract.is_none(), "{text}");
        assert_eq!(journal.read().unwrap(), record);
    }
}

/// A yw that knows no returns would go on with the talk and the files that the run left, and hear the words
/// that asked for the return as any others. One that only passes over the turns goes on where the run is.
#[test]
fn a_run_that_is_to_go_back_or_did_is_left_alone_by_a_yw_that_knows_no_returns_and_one_with_turns_is_not()
 {
    let turns = || after_turns(in_its_first(record(vec![], true)), &[(1, "Did one.")]);
    let to = GoBackTo::After(TurnNumber::new(1).unwrap());
    let going = || to_go_back(turns(), GoBack { to, files: false });
    let went = went_back(going(), FilesWentBack::Kept);
    for (record, contract) in [(turns(), None), (going(), Some(2)), (went, Some(2))] {
        let dir = TempDir::new().unwrap();
        let journal = journal(&dir, None);
        journal.write(&record).unwrap();
        let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["contract"].as_u64(), contract, "{text}");
        assert_eq!(journal.read().unwrap(), record);
    }
}

/// A yw that has every run publish would ask where the work of this one goes, and have another one started.
#[test]
fn a_run_with_no_change_and_no_place_for_one_is_left_alone_by_a_yw_that_has_every_run_publish_until_it_is_over()
 {
    let goes_somewhere = |mut record: Record| {
        record.destination = Some(Destination::new("acme/widgets", "main"));
        record
    };
    for (record, contract) in [
        (in_its_first(answered(false)), 4),
        (in_session(answered(false), 2, 40), 4),
        (goes_somewhere(in_its_first(answered(false))), 1),
        (in_its_first(answered(true)), 1),
    ] {
        let dir = TempDir::new().unwrap();
        let journal = journal(&dir, None);
        journal.write(&record).unwrap();
        let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["contract"], contract, "{text}");
        assert_eq!(journal.read().unwrap(), record);
    }
}

/// A yw that knows checks by a command only reads no such settings.
#[test]
fn a_run_with_a_check_by_a_program_plugged_in_is_left_alone_by_a_yw_that_knows_none_whatever_else_it_is()
 {
    let by_extension = "[[run.extensions]]\nmanifest = '/opt/licences/extension.toml'\n\
        [[run.checks]]\nname = 'licences'\nextension = 'example.licences'\n";
    for other in [
        record(vec![], true),
        in_its_first(answered(false)),
        published(CiOutcome::Accepted, false),
    ] {
        let dir = TempDir::new().unwrap();
        let journal = journal(&dir, None);
        let record = with_settings(other, by_extension);
        journal.write(&record).unwrap();
        let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["contract"], 5, "{text}");
        assert_eq!(journal.read().unwrap(), record);
    }
}

/// A yw that knows no such places would run the command here.
#[test]
fn a_run_with_commands_for_another_place_is_left_alone_by_a_yw_that_runs_them_all_here() {
    let elsewhere = "[[run.extensions]]\nmanifest = '/opt/places/extension.toml'\n\
        [[run.executors]]\nname = 'php'\nextension = 'example.places'\n\
        [[run.checks]]\nname = 'suite'\ncommand = 'true'\non = 'php'\n";
    for other in [record(vec![], true), in_its_first(sorted("bug"))] {
        let dir = TempDir::new().unwrap();
        let journal = journal(&dir, None);
        let record = with_settings(other, elsewhere);
        journal.write(&record).unwrap();
        let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["contract"], 7, "{text}");
        assert_eq!(journal.read().unwrap(), record);
    }
}

/// A yw that has every run take every step cannot read the pipeline, also once the run is over.
#[test]
fn a_run_that_chooses_its_way_is_left_alone_by_a_yw_that_takes_every_step() {
    for record in [
        sorted("bug"),
        sorted("question"),
        in_its_first(sorted("bug")),
    ] {
        let dir = TempDir::new().unwrap();
        let journal = journal(&dir, None);
        journal.write(&record).unwrap();
        let text = fs::read_to_string(journal.dir.join(RUN)).unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(written["contract"], 6, "{text}");
        assert_eq!(journal.read().unwrap(), record);
    }
}

#[test]
fn of_a_contract_this_yw_does_not_know_the_head_is_read_and_nothing_in_it_steers_a_terminal() {
    let dir = TempDir::new().unwrap();
    let mut head = json!({
        "contract": 8, "run": "r-0123456789ab", "item": 42, "also": ["new"],
        "pull": "acme/widgets#7", "state": "waits\u{1b}[2J for\n\u{202e}approval", "pipeline": "plan\u{7}-first",
        "record": {"title": "Of another form"},
    });
    let newer_in = |head: &Value| {
        let journal = journal(&dir, Some(&head.to_string()));
        let Err(Unread::Newer(newer)) = journal.read() else {
            panic!("{:?}", journal.read());
        };
        newer
    };
    let newer = newer_in(&head);
    let read = (newer.contract, newer.run.as_str(), newer.item.get());
    assert_eq!(read, (8, "r-0123456789ab", 42));
    assert_eq!(newer.state, "waits[2J for approval");
    assert_eq!(newer.pipeline, "plan-first");
    assert_eq!(newer.pull, Some("acme/widgets#7".parse().unwrap()));

    head.as_object_mut().unwrap().remove("pull");
    assert_eq!(newer_in(&head).pull, None);
}
