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

/// What the search could not look through, if anything.
fn unseen(coverage: &SearchCoverage) -> Option<String> {
    let mut lines = Vec::new();
    if let Some(line) = to_come(coverage.notes_to_come) {
        lines.push(line);
    }
    let meaning = match coverage.meaning.as_str() {
        "used" if coverage.sections_without_meaning > 0 => Some(format!(
            "{} of {} sections are found by their words alone so far.",
            coverage.sections_without_meaning, coverage.sections
        )),
        "used" => None,
        "off" => Some("This server has no model, so notes are found by their words alone.".to_owned()),
        "loading" => Some("The server's model is being loaded: this looked for the words alone. Ask again in a minute to look for the meaning too.".to_owned()),
        "late" => Some("The server's model was busy: this looked for the words alone. Ask again to look for the meaning too.".to_owned()),
        "failed" => Some("The server's model failed: this looked for the words alone. Whoever runs the server finds the reason in its log.".to_owned()),
        _ => Some("This looked for the words alone.".to_owned()),
    };
    lines.extend(meaning);
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn to_come(notes: u64) -> Option<String> {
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
        lines.push("There are more links than these.".to_owned());
    }
    lines.extend(to_come(found.notes_to_come));
    lines.join("\n")
}
