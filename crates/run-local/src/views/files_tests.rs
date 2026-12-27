use std::fs;
use std::time::{Duration, SystemTime};

use tempfile::TempDir;
use time::OffsetDateTime;

use yw_run::output::{OutputEnd, OutputStage, OutputStream};

use super::*;
use crate::outputs::StageRecords;

const MONTH: Duration = Duration::from_secs(30 * 24 * 60 * 60);

fn cart() -> ViewName {
    ViewName::parse("cart").unwrap()
}

#[test]
fn a_picture_lies_beside_the_records_by_its_name_and_side_until_another_takes_its_place() {
    let run = TempDir::new().unwrap();
    let files = ViewFiles::beside(&run.path().join("records"));
    assert_eq!(files.file(&cart(), Side::Before), None);
    files.put(&cart(), Side::Before, b"before").unwrap();
    files.put(&cart(), Side::After, b"after").unwrap();
    files.put(&cart(), Side::After, b"later").unwrap();
    let read = |side| fs::read(files.file(&cart(), side).unwrap()).unwrap();
    assert_eq!(
        (read(Side::Before), read(Side::After)),
        (b"before".to_vec(), b"later".to_vec())
    );
    let folder = fs::canonicalize(run.path().join("views")).unwrap();
    assert_eq!(
        files.file(&cart(), Side::After),
        Some(folder.join("cart-after.png"))
    );

    files.take_out(&cart(), Side::After).unwrap();
    assert_eq!(files.file(&cart(), Side::After), None);
    assert!(files.file(&cart(), Side::Before).is_some());
    files.remove().unwrap();
}

#[test]
fn pictures_go_by_the_date_of_the_last_output_also_when_no_output_is_left() {
    // Without the list of the outputs only the pictures say how old they are.
    for is_listed in [true, false] {
        let run = TempDir::new().unwrap();
        let records = run.path().join("records");
        let files = ViewFiles::beside(&records);
        if is_listed {
            let stage = OutputStage::Checking;
            let made = StageRecords::make(&records, "0".to_owned(), stage, 1).unwrap();
            let recording = made.begin("tests", OutputStream::All, "check").unwrap();
            let printed = recording.path().to_owned();
            recording.end(OutputEnd::Passed);
            fs::remove_file(printed).unwrap();
        }
        files.put(&cart(), Side::After, b"after").unwrap();
        if is_listed {
            // The run worked on long after its last picture was taken.
            let folder = fs::File::open(run.path().join("views")).unwrap();
            folder.set_modified(SystemTime::now() - MONTH * 2).unwrap();
        }
        let now = OffsetDateTime::now_utc();
        let delete = |now| ViewFiles::delete_old(&records, MONTH, now).unwrap();
        delete(now + MONTH / 2);
        assert!(files.file(&cart(), Side::After).is_some(), "{is_listed}");
        delete(now + MONTH * 2);
        assert!(!run.path().join("views").exists(), "{is_listed}");
        delete(now + MONTH * 2);
    }
}
