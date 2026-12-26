use serde_json::{Value, json};
use time::OffsetDateTime;

use super::*;

fn output(number: u32) -> RunOutput {
    RunOutput {
        number: OutputNumber::try_from(number).unwrap(),
        program: StepLine::parse("tests").unwrap(),
        stage: OutputStage::Checking,
        round: 1,
        stream: OutputStream::All,
        size: 12,
        is_kept: true,
        began_at: OffsetDateTime::UNIX_EPOCH,
        ended_at: None,
        end: None,
    }
}

#[test]
fn a_long_list_tells_the_outputs_of_the_programs_started_last_and_the_one_asked_for() {
    let first_and_last = |asked: Option<u32>| {
        let asked = asked.map(|number| OutputNumber::try_from(number).unwrap());
        let outputs = RunOutputs::last_of((1..=201).map(output).collect(), asked).unwrap();
        let numbers: Vec<_> = outputs.all().iter().map(|one| one.number.get()).collect();
        assert_eq!(numbers.len(), RunOutputs::MAX);
        (numbers[0], numbers[1], numbers[199])
    };
    assert_eq!(first_and_last(None), (2, 3, 201));
    assert_eq!(first_and_last(Some(1)), (1, 3, 201));
}

#[test]
fn a_list_out_of_order_or_too_long_is_refused() {
    let refused = |outputs: Vec<RunOutput>| {
        let told = serde_json::to_value(outputs).unwrap();
        serde_json::from_value::<RunOutputs>(told).is_err()
    };
    assert!(!refused(vec![output(3), output(7)]));
    assert!(refused(vec![output(7), output(7)]));
    assert!(refused((1..=201).map(output).collect()));
}

#[test]
fn a_part_says_where_it_stands_and_marks_what_is_no_text() {
    let part = OutputPart::of(OutputNumber::FIRST, 10, b"ok \xff\n").unwrap();
    assert_eq!(
        serde_json::to_value(&part).unwrap(),
        json!({"number": 1, "from": 10, "to": 15, "text": "ok \u{fffd}\n"})
    );
}

#[test]
fn a_part_that_holds_more_than_it_says_or_than_is_told_at_once_is_refused() {
    let read = |from: u64, to: u64, text: &str| {
        let told: Value = json!({"number": 1, "from": from, "to": to, "text": text});
        serde_json::from_value::<OutputPart>(told)
    };
    // Three bytes that are no text take nine.
    assert!(read(0, 3, "\u{fffd}\u{fffd}\u{fffd}").is_ok());
    assert!(read(0, 3, "1234567890").is_err());
    assert!(read(3, 0, "").is_err());
    let most = u64::try_from(OutputPart::MAX_BYTES).unwrap();
    assert!(read(0, most, "").is_ok());
    assert!(read(0, most + 1, "").is_err());
    let long = vec![b'a'; OutputPart::MAX_BYTES + 1];
    assert!(OutputPart::of(OutputNumber::FIRST, 0, &long).is_err());
}
