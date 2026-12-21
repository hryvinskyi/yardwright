use super::*;
use yw_domain::ids::MemberId;

#[path = "run_note_legacy_tests.rs"]
mod legacy;

#[test]
fn each_note_turn_is_scoped_to_its_author_item_run_and_kind() {
    let key = |member, item, run, turn, kind| {
        RunNote::parse(run, turn, kind)
            .unwrap()
            .source_key(MemberId(member), ItemId(item))
            .unwrap()
    };
    let question = key(1, 2, "r-example", 1, RunNoteKind::Question);
    for changed in [
        key(9, 2, "r-example", 1, RunNoteKind::Question),
        key(1, 9, "r-example", 1, RunNoteKind::Question),
        key(1, 2, "r-another", 1, RunNoteKind::Question),
        key(1, 2, "r-example", 2, RunNoteKind::Question),
        key(1, 2, "r-example", 1, RunNoteKind::Answer),
    ] {
        assert_ne!(question, changed);
    }
}

#[test]
fn a_question_turn_can_adopt_its_legacy_note_without_adopting_an_answer() {
    let legacy = "Run r-example asks:\n1. Please decide.\nAnswer with: yw run answer r-example \"<your answer>\"";
    let text = format!("{legacy}\n\nQuestion turn 1.");
    let question = RunNote::parse("r-example", 1, RunNoteKind::Question).unwrap();
    assert!(question.matches_text(&text, legacy));
    let later = RunNote::parse("r-example", 2, RunNoteKind::Question).unwrap();
    assert!(!later.matches_text(&text, legacy));
    let answer = RunNote::parse("r-example", 1, RunNoteKind::Answer).unwrap();
    assert!(!answer.matches_text(&text, legacy));
}
