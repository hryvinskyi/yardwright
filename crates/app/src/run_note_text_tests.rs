use super::*;

#[test]
fn a_runs_question_and_answer_are_known_by_their_words_and_a_note_that_speaks_of_a_run_is_not() {
    let run = "r-00000000da7a";
    let asks = format!(
        "Run {run} asks:\n1. Which rate?\nAnswer with: yw run answer {run} \"<your answer>\""
    );
    let answers = format!("Answer to run {run}:\nThe zero rate.");
    for (text, of_a_run) in [
        (asks.as_str(), true),
        (&answers, true),
        (&asks.replace(run, "nightly"), false),
        (&answers.replace(run, "nightly"), false),
        (&asks.replace("\nAnswer with", "\nAnswer"), false),
        (
            &asks.replace("answer r-00000000da7a", "answer r-00000000feed"),
            false,
        ),
        (&format!("{asks}\nI would take zero."), false),
        (&answers.replace(":\n", ": "), false),
        ("Answer to run the tests again:\nyes.", false),
    ] {
        assert_eq!(is_of_a_run(text), of_a_run, "{text}");
    }
}
