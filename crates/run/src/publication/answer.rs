//! The text of a step that opens no pull request: its answer, for the person who reads it.

use yw_domain::run::story::plain_line;

use super::account::{CHOICES, list};
use super::public::public_answer;
use crate::report::Report;

/// What a step that only answers says to the person who reads it: the summary of its `report`, then the
/// choices it made. Empty when the summary says nothing.
pub fn answer_of(report: &Report, private: &[&str]) -> String {
    let summary = public_answer(&report.summary, private);
    if summary.trim().is_empty() {
        return String::new();
    }
    let choices: Vec<String> = report
        .assumptions
        .iter()
        .map(|choice| public_answer(&plain_line(choice), private))
        .filter(|choice| !choice.is_empty())
        .collect();
    let mut text = format!("{summary}\n\n");
    list(&mut text, &format!("## {CHOICES}"), &choices);
    text.trim_end().to_owned()
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
