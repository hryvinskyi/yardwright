use std::os::unix::fs::symlink;

use tempfile::TempDir;

use super::*;

/// The records of a run whose checks run.
fn checking(root: &TempDir) -> StageRecords {
    StageRecords::make(
        root.path(),
        "0-checking".to_owned(),
        OutputStage::Checking,
        1,
    )
    .unwrap()
}

fn begin(root: &TempDir) -> Recording {
    checking(root)
        .begin("tests", OutputStream::All, "check")
        .unwrap()
}

fn told(root: &TempDir) -> Vec<RunOutput> {
    Outputs::of(root.path()).told(|_| true, None).unwrap()
}

fn part(root: &TempDir, number: OutputNumber, place: OutputPlace) -> OutputPart {
    let wanted = WantedOutput { number, place };
    Outputs::of(root.path()).part(wanted).unwrap().unwrap()
}

#[test]
fn a_long_output_is_read_from_its_end_backwards_and_nothing_of_it_is_missing() {
    let root = TempDir::new().unwrap();
    let recording = begin(&root);
    let printed: String = (0..60_000).map(|line| format!("line {line} щ\n")).collect();
    recording
        .file()
        .unwrap()
        .write_all(printed.as_bytes())
        .unwrap();
    let number = recording.number();
    recording.end(OutputEnd::Passed);

    let mut read = part(&root, number, OutputPlace::End);
    let mut parts = vec![read.text().to_owned()];
    while read.starts_at() > 0 {
        assert!(
            read.text().starts_with("line "),
            "a part begins with a line"
        );
        read = part(&root, number, OutputPlace::Before(read.starts_at()));
        parts.push(read.text().to_owned());
    }
    assert!(parts.len() > 2, "{} parts", parts.len());
    parts.reverse();
    assert_eq!(parts.concat(), printed);
}

#[test]
fn what_a_program_prints_later_follows_and_a_character_waits_for_its_rest() {
    let root = TempDir::new().unwrap();
    let recording = begin(&root);
    let number = recording.number();
    let mut file = recording.file().unwrap();
    file.write_all(b"caf\xc3").unwrap();
    let first = part(&root, number, OutputPlace::End);
    assert_eq!((first.text(), first.ends_at()), ("caf", 3));

    file.write_all(b"\xa9\n\xe2\x82").unwrap();
    let next = part(&root, number, OutputPlace::After(first.ends_at()));
    assert_eq!((next.text(), next.ends_at()), ("é\n", 6));

    recording.end(OutputEnd::Failed);
    let last = part(&root, number, OutputPlace::After(next.ends_at()));
    assert_eq!((last.text(), last.ends_at()), ("\u{fffd}", 8));
}

#[test]
fn an_output_that_is_not_on_the_list_or_whose_file_is_a_link_is_not_read() {
    let root = TempDir::new().unwrap();
    let recording = begin(&root);
    let (number, path) = (recording.number(), recording.path().to_owned());
    recording.end(OutputEnd::Passed);
    let outputs = Outputs::of(root.path());
    let read = |number| {
        outputs.part(WantedOutput {
            number,
            place: OutputPlace::End,
        })
    };
    assert_eq!(read(number.next()).unwrap(), None);
    assert!(read(number).unwrap().is_some());

    let private = root.path().join("private");
    fs::write(&private, "a secret").unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&private, &path).unwrap();
    assert!(read(number).is_err());
    let told = &told(&root)[0];
    assert_eq!((told.size, told.is_kept), (0, false));
}

#[test]
fn an_output_whose_file_the_list_puts_outside_the_records_is_not_read() {
    let root = TempDir::new().unwrap();
    let elsewhere = TempDir::new().unwrap();
    let private = elsewhere.path().join("private");
    fs::write(&private, "a secret").unwrap();
    symlink(elsewhere.path(), root.path().join("linked")).unwrap();
    begin(&root).end(OutputEnd::Passed);
    let list = root.path().join(LIST);
    let written = fs::read_to_string(&list).unwrap();
    let up = Path::new("..").join(elsewhere.path().file_name().unwrap());
    for file in [
        private.clone(),
        up.join("private"),
        PathBuf::from("linked/private"),
    ] {
        let changed = written.replace("0-checking/check-1", file.to_str().unwrap());
        assert_ne!(changed, written);
        fs::write(&list, changed).unwrap();
        let wanted = WantedOutput {
            number: OutputNumber::FIRST,
            place: OutputPlace::End,
        };
        let read = Outputs::of(root.path()).part(wanted).unwrap();
        assert_eq!((read, told(&root)[0].size), (None, 0), "{file:?}");
    }
}

#[test]
fn a_program_without_an_end_works_while_its_run_is_driven_and_nobody_knows_later() {
    let root = TempDir::new().unwrap();
    let recording = begin(&root);
    let end = |is_driven| {
        let outputs = Outputs::of(root.path());
        outputs.told(|_| is_driven, None).unwrap()[0].end
    };
    assert_eq!(end(true), None);
    assert_eq!(end(false), Some(OutputEnd::Unknown));

    // It could not be started.
    drop(recording);
    assert_eq!(end(true), Some(OutputEnd::Unknown));
}

#[test]
fn whoever_takes_a_run_over_ends_what_an_earlier_process_left_without_an_end() {
    let root = TempDir::new().unwrap();
    // The process that followed them is gone, and nothing says how they ended.
    for stage in [OutputStage::Checking, OutputStage::Opening] {
        let records = StageRecords::make(root.path(), "0".to_owned(), stage, 1).unwrap();
        std::mem::forget(records.begin("tests", OutputStream::All, "check").unwrap());
    }
    let outputs = Outputs::of(root.path());
    outputs
        .end_unseen(|stage| stage == OutputStage::Checking)
        .unwrap();
    let begun = begin(&root);
    let told = told(&root);
    let ends: Vec<_> = told.iter().map(|one| (one.end, one.ended_at)).collect();
    assert_eq!(
        ends,
        [(Some(OutputEnd::Unknown), None), (None, None), (None, None)]
    );
    drop(begun);
}

#[test]
fn a_line_a_process_left_unfinished_hides_no_other_program() {
    let root = TempDir::new().unwrap();
    let cut_off = |line: &[u8]| {
        let mut list = private_list(&root.path().join(LIST)).unwrap();
        list.write_all(line).unwrap();
    };
    let first = begin(&root);
    cut_off(br#"{"ended":{"number":1,"en"#);
    first.end(OutputEnd::Passed);
    // The disk was full in the middle of a letter.
    cut_off(b"{\"began\":{\"number\":2,\"program\":\"pr\xc3");
    begin(&root).end(OutputEnd::Failed);
    let ends: Vec<_> = told(&root).iter().map(|one| one.end).collect();
    assert_eq!(ends, [Some(OutputEnd::Passed), Some(OutputEnd::Failed)]);
}

#[test]
fn an_error_stream_without_a_word_is_told_of_only_to_whoever_asks_for_it() {
    let root = TempDir::new().unwrap();
    let records = checking(&root);
    let warnings = records.begin("lint", OutputStream::Err, "stderr").unwrap();
    warnings.end(OutputEnd::Passed);
    assert_eq!(told(&root), []);
    let outputs = Outputs::of(root.path());
    let asked = outputs.told(|_| false, Some(OutputNumber::FIRST)).unwrap();
    assert_eq!(asked[0].program.as_str(), "lint");
}

#[test]
fn outputs_are_deleted_once_nothing_was_printed_for_long_enough_and_stay_on_the_list() {
    let root = TempDir::new().unwrap();
    let records = checking(&root);
    let warnings = records.begin("lint", OutputStream::Err, "stderr").unwrap();
    let path = warnings.path().to_owned();
    fs::write(&path, "one warning\n").unwrap();
    warnings.end(OutputEnd::Passed);
    let outputs = Outputs::of(root.path());
    let listed = told(&root);
    assert_eq!((listed[0].size, listed[0].is_kept), (12, true));
    let month = Duration::from_secs(30 * 24 * 60 * 60);
    let now = OffsetDateTime::now_utc();
    outputs.delete_after(month, now + month / 2).unwrap();
    assert!(path.exists());
    outputs.delete_after(month, now + month * 2).unwrap();
    assert!(!path.exists());
    outputs.delete_after(month, now + month * 2).unwrap();
    let deleted = RunOutput {
        is_kept: false,
        ..listed[0].clone()
    };
    assert_eq!(told(&root), [deleted]);
}
