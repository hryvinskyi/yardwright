//! Writing on the work items of changes that these break a candidate.

use std::collections::BTreeMap;

use serde::Serialize;
use sha2::{Digest as _, Sha256};

use yw_candidate::{CandidateId, ChangeName, Failure as Cause, Found, Verdict};
use yw_client::api::NoteRequest;
use yw_domain::ids::{ItemId, NoteId};
use yw_domain::item::{ItemKey, NoteText, SendingKey};

use super::journal::unreadable;
use super::record::Record;
use super::report::{does, needed_for};
use super::reproducing::reproduced;
use super::shown::{ShownChange, short};
use crate::context::Context;
use crate::failure::Failure;

/// What was written, and what could not be.
#[derive(Serialize)]
struct Told<'a> {
    candidate: &'a CandidateId,
    notes: Vec<ToldItem<'a>>,
    /// The changes that name no work item.
    nowhere: Vec<&'a ChangeName>,
}

#[derive(Serialize)]
struct ToldItem<'a> {
    item: ItemId,
    changes: Vec<&'a ChangeName>,
    note: NoteId,
    /// Whether an earlier command wrote it.
    existing: bool,
}

impl Told<'_> {
    fn text(&self) -> String {
        let notes = self.notes.iter().map(|told| {
            let ToldItem { item, note, .. } = told;
            if told.existing {
                format!("#{item} was told before (note {note}).")
            } else {
                format!("Noted on #{item} (note {note}).")
            }
        });
        let nowhere = self.nowhere.iter();
        let nowhere = nowhere.map(|name| format!("{name} names no work item, so it was not told."));
        let lines: Vec<String> = notes.chain(nowhere).collect();
        lines.join("\n")
    }
}

/// Writes one note on each work item of the changes that `record` says break the candidate. The same command
/// writes no second one.
///
/// # Errors
/// A [`Failure`] when no changes were found that break it, none of them names a work item, or the server
/// takes no note.
pub(super) async fn tell(record: &Record, ctx: &Context) -> Result<(), Failure> {
    let Some(Verdict::Broken { failure, found, .. }) = &record.verdict else {
        return Err(Failure::refused(
            "nothing_to_tell",
            "No changes were found that break this candidate, so there is nothing to tell their work items.",
        ));
    };
    let changes = record.candidate.changes.iter();
    let changes: Vec<&ShownChange> = changes
        .filter(|change| found.changes.contains(&change.name))
        .collect();
    if changes.iter().all(|change| change.item.is_none()) {
        return Err(Failure::refused(
            "nowhere_to_tell",
            "None of the changes that break this candidate names its work item, so there is nowhere to write it.",
        ));
    }
    let mut named = Vec::new();
    let mut nowhere = Vec::new();
    for change in &changes {
        match &change.item {
            Some(item) => named.push((&change.name, item_of(record, change, item)?)),
            None => nowhere.push(&change.name),
        }
    }
    let connection = ctx.connect().await?;
    let mut items: BTreeMap<ItemId, Vec<&ChangeName>> = BTreeMap::new();
    for (change, key) in named {
        let item = connection.resolve(&key).await?;
        items.entry(item).or_default().push(change);
    }
    let text = note(record, failure, found, &changes);
    let mut told = Told {
        candidate: &record.candidate.id,
        notes: Vec::new(),
        nowhere,
    };
    for (item, changes) in items {
        let request = NoteRequest {
            text: text.clone(),
            publish: false,
            files: Vec::new(),
            key: Some(key_of(record, failure, found, item)?),
        };
        let noted = connection.client.note(item, &request).await;
        let noted = noted.map_err(|error| {
            connection.failed(error).followed_by(
                "The same command writes the notes that are missing, and no other twice.",
            )
        })?;
        told.notes.push(ToldItem {
            item,
            changes,
            note: noted.note.id,
            existing: noted.existing,
        });
    }
    ctx.printer.show(&told, || told.text());
    Ok(())
}

/// The `item` that the `record` keeps with the `change`.
fn item_of(record: &Record, change: &ShownChange, item: &str) -> Result<ItemKey, Failure> {
    ItemKey::parse(item).map_err(|error| {
        let what = format!("{} is kept with the item '{item}': {error}.", change.name);
        unreadable(what).telling(format!(
            "What is kept of candidate {} names a work item that cannot be read.",
            record.candidate.id.short()
        ))
    })
}

/// The key of the note on `item`. It is another one once something else was found.
fn key_of(
    record: &Record,
    failure: &Cause,
    found: &Found,
    item: ItemId,
) -> Result<SendingKey, Failure> {
    let id = &record.candidate.id;
    let told = (id, failure, &found.changes, found.is_minimal(), item);
    let told = serde_json::to_vec(&told).map_err(|error| unreadable(error.to_string()))?;
    Ok(SendingKey::from_bytes(Sha256::digest(told).into()))
}

/// What is written of `changes`, which cause `failure`.
fn note(record: &Record, failure: &Cause, found: &Found, changes: &[&ShownChange]) -> String {
    let candidate = &record.candidate;
    let all = match changes.len() {
        1 => "This change".to_owned(),
        count => format!("These {count} changes"),
    };
    let head = format!("{}:", does(&all, failure, found));
    let lines: Vec<String> = changes
        .iter()
        .map(|change| {
            let line = change.line();
            if found.needed.contains(&change.name) {
                format!("- {line} (here because another one needs it)")
            } else {
                format!("- {line}")
            }
        })
        .collect();
    let mut tail = String::new();
    if !found.is_minimal() {
        tail.push_str("Whether it takes all of them is not known.\n");
    } else if let Some(told) = needed_for(found) {
        tail.push_str(&format!("{told}\n"));
    }
    tail.push_str(&format!(
        "Tried on {} at {} as candidate {} {} for {}.\n",
        candidate.base.name,
        short(&candidate.base.revision),
        candidate.name,
        candidate.id.short(),
        candidate.recipient
    ));
    let by_hand = format!(
        "To see it by hand, at the top of a checkout that has these commits:\n  {}",
        reproduced(record).join("\n  ")
    );
    let elsewhere = format!(
        "On {}, yw candidate report {} tells how to see it by hand.",
        record.machine.name,
        candidate.id.short()
    );
    fitted(&head, &lines, &tail, [&by_hand, &elsewhere])
}

/// The parts of a note put together. Where they are more than a note holds, the second of `ends` stands in
/// place of the first, and then the last lines are only counted.
fn fitted(head: &str, lines: &[String], tail: &str, ends: [&str; 2]) -> String {
    let whole = |lines: &str, end: &str| {
        let text = format!("{head}\n{lines}\n{tail}{end}");
        text.replace(
            |one: char| one.is_control() && !matches!(one, '\n' | '\t'),
            "",
        )
    };
    let fits = |text: &String| text.chars().count() <= NoteText::LONGEST;
    let all = lines.join("\n");
    if let Some(text) = ends.into_iter().map(|end| whole(&all, end)).find(fits) {
        return text;
    }
    let [_, end] = ends;
    let more = |left: usize| format!("- and {left} more");
    let frame = whole(&more(lines.len()), end).chars().count();
    let room = NoteText::LONGEST.saturating_sub(frame);
    let ends_at = lines.iter().scan(0, |at, line| {
        *at += line.chars().count() + 1;
        Some(*at)
    });
    let shown = ends_at.take_while(|at| *at <= room).count();
    let mut some = lines.to_vec();
    some.truncate(shown);
    some.push(more(lines.len() - shown));
    whole(&some.join("\n"), end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_of_many_changes_holds_as_many_as_fit_and_counts_the_others() {
        let lines: Vec<String> = (0..90)
            .map(|one| format!("- change {one:02} of ninety"))
            .collect();
        let commands = "x".repeat(NoteText::LONGEST);
        let text = fitted(
            "These 90 changes:",
            &lines,
            "",
            [&commands, "On alice-mac."],
        );
        assert!(NoteText::parse(&text).is_ok());
        let shown = text
            .lines()
            .filter(|line| line.contains("of ninety"))
            .count();
        assert!(
            text.ends_with(&format!("\n- and {} more\nOn alice-mac.", 90 - shown)),
            "{text}"
        );
        assert!(text.chars().count() + lines[0].len() >= NoteText::LONGEST);
    }
}
