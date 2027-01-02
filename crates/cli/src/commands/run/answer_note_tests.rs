//! How an answer of a run is told in a note, and what goes into its file.

use std::collections::BTreeSet;

use yw_client::ErrorDetails;
use yw_domain::run::pipeline::{PipelineName, StepOutcome};

use super::*;

fn answer(step: &str, number: u32, text: &str) -> StepAnswer {
    StepAnswer {
        step: PipelineName::parse(step).unwrap(),
        number,
        text: text.to_owned(),
        outcome: None,
        verdict: None,
    }
}

fn note(text: &str) -> AnswerNote {
    let run = RunKey::parse("r-0123456789ab").unwrap();
    AnswerNote::of(&run, &answer("plan", 1, text))
}

const HEADING: &str = "Answer of run r-0123456789ab, step plan:\n";

#[test]
fn an_answer_that_fits_stands_whole_in_its_note_and_one_a_character_longer_goes_into_a_file() {
    let room = NoteText::LONGEST - HEADING.len();
    // A letter of two bytes counts as one.
    let fits = "é".repeat(room);
    let whole = note(&fits);
    assert_eq!(whole.text, format!("{HEADING}{fits}"));
    assert_eq!(whole.file, None);

    let longer = format!("{fits}é");
    let begun = note(&longer);
    let file = begun.file.unwrap();
    assert_eq!(file.name, "answer-r-0123456789ab.md");
    assert_eq!(file.content, longer);
    let says = "\n\nThe rest is in the file answer-r-0123456789ab.md of this note.";
    let beginning = begun.text.strip_prefix(HEADING).unwrap();
    let beginning = beginning.strip_suffix(says).unwrap();
    // It has no place to be cut at, so the note is filled.
    assert!(longer.starts_with(beginning));
    assert_eq!(begun.text.chars().count(), NoteText::LONGEST);
}

#[test]
fn whoever_reads_an_answer_is_told_what_it_comes_to() {
    let run = RunKey::parse("r-0123456789ab").unwrap();
    let sorted = StepAnswer {
        outcome: StepOutcome::parse("bug").ok(),
        ..answer("sort", 1, "It rounds twice.")
    };
    assert_eq!(
        AnswerNote::of(&run, &sorted).text,
        "Answer of run r-0123456789ab, step sort, which comes to `bug`:\nIt rounds twice."
    );
}

#[test]
fn a_note_whose_file_the_server_does_not_take_is_filled_and_says_where_the_whole_answer_is() {
    let longer = "é".repeat(NoteText::LONGEST);
    let instead = note(&longer).file.unwrap().refused;
    let beginning = instead.strip_prefix(HEADING).unwrap();
    let (beginning, says) = beginning.split_once("\n\n").unwrap();
    assert!(longer.starts_with(beginning));
    assert_eq!(
        says,
        "The rest is not on the server, which took no file for it. The whole answer is on the \
         machine of the run, in yw's state directory: run.json in the directory r-0123456789ab \
         under runs/."
    );
    assert_eq!(instead.chars().count(), NoteText::LONGEST);
}

#[test]
fn a_note_goes_without_its_file_only_when_the_server_would_refuse_that_again() {
    let refused = |status, code: &str| ClientError::Refused {
        status,
        code: code.to_owned(),
        message: "A sentence.".to_owned(),
        details: Box::new(ErrorDetails::default()),
    };
    let away = ClientError::Network {
        server: "https://yw.example.com".to_owned(),
    };
    for (error, takes_none) in [
        (refused(409, "files_full"), true),
        (refused(409, "too_many_files"), true),
        (refused(413, "file_too_large"), true),
        (refused(429, "too_many_attempts"), false),
        (away, false),
    ] {
        assert_eq!(is_file_refused(&error), takes_none, "{error:?}");
    }
}

#[test]
fn the_beginning_of_a_longer_answer_ends_where_a_line_or_a_word_of_it_does() {
    for between in ["\n", " "] {
        let words = ["refund"; 400].join(between);
        let begun = note(&words);
        assert!(begun.text.chars().count() <= NoteText::LONGEST);
        let beginning = begun.text.strip_prefix(HEADING).unwrap();
        let (beginning, _) = beginning.rsplit_once("\n\nThe rest is").unwrap();
        assert!(beginning.ends_with("refund"), "{beginning}");
        assert!(words.starts_with(&format!("{beginning}{between}")));
        // One more word would not have fitted.
        let more = begun.text.chars().count() + "refund".len() + between.len();
        assert!(more > NoteText::LONGEST);
    }
}

#[test]
fn a_note_and_its_file_go_under_keys_that_no_other_answer_has() {
    let long = "refund ".repeat(400);
    let keys = |run: &str, step: &str, number: u32| {
        let run = RunKey::parse(run).unwrap();
        let note = AnswerNote::of(&run, &answer(step, number, &long));
        [note.key, note.file.unwrap().key]
    };
    let first = keys("r-0123456789ab", "plan", 1);
    assert_eq!(first, keys("r-0123456789ab", "plan", 1));
    let all: BTreeSet<_> = [
        first,
        keys("r-0123456789ac", "plan", 1),
        keys("r-0123456789ab", "agree", 1),
        keys("r-0123456789ab", "plan", 2),
    ]
    .into_iter()
    .flatten()
    .collect();
    assert_eq!(all.len(), 8);
}
