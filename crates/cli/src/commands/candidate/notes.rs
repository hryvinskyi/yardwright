//! The changes of a candidate for the description of a release.

use serde::Serialize;

use yw_candidate::{CandidateId, Verdict};

use super::listing::in_short;
use super::record::Record;
use super::shown::ShownChange;
use crate::context::Context;

/// What Markdown gives a meaning to within a line.
const MARKS: [char; 11] = ['\\', '`', '*', '_', '[', ']', '<', '>', '&', '~', '|'];

/// What Markdown gives a meaning to where a line begins.
const FIRST: [char; 3] = ['#', '-', '+'];

#[derive(Serialize)]
struct Notes<'a> {
    candidate: &'a CandidateId,
    notes: String,
}

/// Prints the changes of `record`, and warns where these did not pass together.
pub(super) fn print(record: &Record, ctx: &Context) {
    let candidate = &record.candidate;
    let lines: Vec<String> = candidate.changes.iter().map(line).collect();
    let notes = Notes {
        candidate: &candidate.id,
        notes: lines.join("\n"),
    };
    ctx.printer.show(&notes, || notes.notes.clone());
    if record.verdict != Some(Verdict::Passed) {
        ctx.printer.warn(&format!(
            "candidate {} did not pass: {}",
            candidate.id.short(),
            in_short(record.verdict.as_ref())
        ));
    }
}

fn line(change: &ShownChange) -> String {
    let title = Some(change.title.as_str()).filter(|title| !title.is_empty());
    let title = literal(title.unwrap_or(change.name.as_str()));
    match &change.item {
        Some(item) => format!("- {title} ({item})"),
        None => format!("- {title}"),
    }
}

/// `text` as Markdown that shows just these characters.
fn literal(text: &str) -> String {
    let mut literal = String::with_capacity(text.len());
    // A number with one of these behind it begins a numbered list.
    let number = text.chars().take_while(char::is_ascii_digit).count();
    let is_numbered = |place, one| number > 0 && place == number && matches!(one, '.' | ')');
    for (place, one) in text.chars().enumerate() {
        let is_first = place == 0 && FIRST.contains(&one);
        if MARKS.contains(&one) || is_first || is_numbered(place, one) {
            literal.push('\\');
        }
        literal.push(one);
    }
    literal
}
