//! Notes found by a question, and what is around a document.

use yw_client::api::{FoundNote, FoundNotes, NotesSearch, RelatedDocuments, SearchCoverage};
use yw_domain::document::DocumentRole;
use yw_domain::run::story::plain_line;

use super::base::{Base, DATA};
use super::show;
use crate::cli::{KbRelatedArgs, KbSearchArgs};
use crate::context::Context;
use crate::failure::Failure;

pub(super) async fn search(args: KbSearchArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let ways = [vec![args.question], args.also].concat();
    let search = NotesSearch {
        q: one_question(&ways),
        role: args.role.map(DocumentRole::from),
        folder: args.folder,
        limit: args.limit,
    };
    let found = base.search(&search).await?;
    show(ctx, &found, || found_text(&found));
    Ok(())
}

pub(super) async fn related(
    args: KbRelatedArgs,
    base: &Base,
    ctx: &Context,
) -> Result<(), Failure> {
    let found = base.related(&args.document).await?;
    show(ctx, &found, || related_text(&found));
    Ok(())
}

/// A question that is put in several ways, as the server takes it: each on a line of its own.
pub fn one_question(ways: &[String]) -> String {
    let ways = ways.iter().map(|way| way.replace(['\n', '\r'], " "));
    ways.collect::<Vec<_>>().join("\n")
}

fn found_text(found: &FoundNotes) -> String {
    let mut parts = Vec::new();
    if found.notes.is_empty() {
        parts.push("No note was found.".to_owned());
    } else {
        parts.push(DATA.to_owned());
        parts.extend(found.notes.iter().map(note_text));
    }
    parts.extend(unseen(&found.coverage));
    parts.join("\n\n")
}

fn note_text(note: &FoundNote) -> String {
    let mut about = note.document.path.to_string();
    about.push_str(match note.role {
        DocumentRole::Living => "",
        DocumentRole::Decision => ", a decision",
        DocumentRole::Journal => ", a journal",
    });
    if note.superseded {
        about.push_str(", superseded by another one");
    }
    if !note.headings.is_empty() {
        about.push_str(&format!(": {}", way_to(&note.headings)));
    }
    let mut lines = vec![about, note.excerpt.clone()];
    if !note.also.is_empty() {
        let also = note.also.iter().map(|headings| {
            if headings.is_empty() {
                "its beginning".to_owned()
            } else {
                way_to(headings)
            }
        });
        let also: Vec<_> = also.collect();
        lines.push(format!("Also there: {}", also.join("; ")));
    }
    lines.join("\n")
}

fn way_to(headings: &[String]) -> String {
    plain_line(&headings.join(" > "))
}

/// What a search could not look through, if anything.
fn unseen(coverage: &SearchCoverage) -> Option<String> {
    let without = coverage.sections_without_meaning;
    let meaning = match not_asked(&coverage.meaning) {
        Some(why) => Some(format!(
            "{why}: notes were looked for by their words alone."
        )),
        None if without > 0 => Some(format!(
            "{without} of {} sections are found by their words alone so far.",
            coverage.sections
        )),
        None => None,
    };
    let lines = to_come(coverage).into_iter().chain(meaning);
    let lines: Vec<String> = lines.collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Why the meaning was not looked for; `None` when it was.
fn not_asked(meaning: &str) -> Option<&'static str> {
    match meaning {
        "used" => None,
        "off" => Some("This server has no model"),
        "loading" => Some("The server's model is being loaded, ask again in a minute"),
        "late" => Some("The server's model was busy, ask again"),
        "failed" => Some("The server's model failed, and its log says why"),
        _ => Some("The server did not use its model"),
    }
}

fn to_come(coverage: &SearchCoverage) -> Option<String> {
    let notes = coverage.notes_to_come;
    (notes > 0).then(|| {
        format!("Notes that the server has still to look through, as they are new or were changed: {notes}.")
    })
}

fn related_text(found: &RelatedDocuments) -> String {
    let mut lines: Vec<String> = Vec::new();
    for one in &found.related {
        let why = one.why.iter().map(|why| match why.as_str() {
            "links_here" => "links here".to_owned(),
            "linked_from_here" => "linked from here".to_owned(),
            "close" => "says something close".to_owned(),
            other => plain_line(other),
        });
        let why: Vec<_> = why.collect();
        lines.push(format!("{}  {}", one.document.path, why.join(", ")));
    }
    if lines.is_empty() {
        lines.push(format!("Nothing is near {}.", found.document.path));
    }
    if found.more {
        lines.push("There may be more links than these.".to_owned());
    }
    lines.extend(to_come(&found.coverage));
    let without = found.coverage.sections_without_meaning;
    match not_asked(&found.coverage.meaning) {
        Some(why) => lines.push(format!("{why}: what says something close was not looked for.")),
        None if without > 0 => lines.push(format!(
            "What says something close may be missing: {without} of {} sections are not ready for that yet.",
            found.coverage.sections
        )),
        None => {}
    }
    lines.join("\n")
}
