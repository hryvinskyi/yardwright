//! The words in which a client records what a run asked and what it was answered. A note an older
//! client wrote has nothing else to know it by.

use yw_domain::run::RunKey;

/// What the note that answers this run begins with.
pub(crate) fn answer_header(run: &str) -> String {
    format!("Answer to run {run}:\n")
}

/// Whether the text is a question of this run, as it is spelled without the number of its turn.
pub(crate) fn is_question_of(run: &str, text: &str) -> bool {
    text.strip_prefix("Run ")
        .and_then(|text| text.strip_prefix(run))
        .and_then(|text| text.strip_prefix(" asks:\n"))
        .and_then(|body| body.rsplit_once("\nAnswer with: yw run answer "))
        .and_then(|(_, instruction)| instruction.strip_prefix(run))
        == Some(" \"<your answer>\"")
}

/// Whether the text is a question of a run or the answer to one, whichever run it is. A run whose
/// words were kept without a key had a name yw made, so what a member writes of anything else is
/// their own.
pub(crate) fn is_of_a_run(text: &str) -> bool {
    let first = text.lines().next().unwrap_or_default();
    let named = |before: &str, after: &str| {
        let run = first.strip_prefix(before)?.strip_suffix(after)?;
        RunKey::parse(run).ok().filter(RunKey::is_made)
    };
    if let Some(run) = named("Run ", " asks:") {
        return is_question_of(run.as_str(), text);
    }
    named("Answer to run ", ":").is_some_and(|run| text.starts_with(&answer_header(run.as_str())))
}

#[cfg(test)]
#[path = "run_note_text_tests.rs"]
mod tests;
