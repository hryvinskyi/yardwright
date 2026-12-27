//! The form in which a run is written down.

use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::commands::run::sample::{followed, record};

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

#[test]
fn of_a_contract_this_yw_does_not_know_the_head_is_read_and_nothing_in_it_steers_a_terminal() {
    let dir = TempDir::new().unwrap();
    let head = json!({
        "contract": 2, "run": "r-0123456789ab", "item": 42, "also": ["new"],
        "state": "waits\u{1b}[2J for\n\u{202e}approval", "pipeline": "plan\u{7}-first",
        "record": {"title": "Of another form"},
    });
    let journal = journal(&dir, Some(&head.to_string()));
    let Err(Unread::Newer(newer)) = journal.read() else {
        panic!("{:?}", journal.read());
    };
    let read = (newer.contract, newer.run.as_str(), newer.item.get());
    assert_eq!(read, (2, "r-0123456789ab", 42));
    assert_eq!(newer.state, "waits[2J for approval");
    assert_eq!(newer.pipeline, "plan-first");
}
