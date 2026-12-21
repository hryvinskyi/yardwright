use super::*;

#[test]
fn an_adopted_legacy_question_matches_the_numbered_text_of_its_turn() {
    let recorded = "Run r-example asks:\n1. Please decide.\nAnswer with: yw run answer r-example \"<your answer>\"";
    let turn = RunNote::parse("r-example", 2, RunNoteKind::Question).unwrap();
    assert!(turn.matches_text(&format!("{recorded}\n\nQuestion turn 2."), recorded));
    assert!(!turn.matches_text(&format!("{recorded}\n\nQuestion turn 1."), recorded));
}
