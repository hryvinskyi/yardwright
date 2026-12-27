use super::*;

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
