//! `yw kb`: the documents of the project.
//!
//! What a document says was written by somebody else, so it is shown without what would act on a terminal, and
//! beside a line that calls it data: an agent may read it here.

pub mod base;
pub mod finding;

use std::fs;
use std::io::{self, IsTerminal as _, Read};
use std::path::{Path, PathBuf};

use serde::Serialize;

use yw_client::api::{
    ChangeOutcome, Conflict, DocumentChange, DocumentFacts, DocumentInVersion, DocumentPlace,
    DocumentsQuery, EraseVersions, KnownVersion, ListedConflict, NamedParagraph, NoteEdit,
    NoteParagraph, OrNewer, WrittenBy,
};
use yw_domain::document::{ConflictEnd, DocumentKind, DocumentRole, Editions, VersionCause};
use yw_domain::ids::ConflictId;
use yw_domain::run::story::{plain_line, seen_text};

use crate::cli::{
    KbCommand, KbConflictsArgs, KbEditArgs, KbEraseArgs, KbGetArgs, KbHistoryArgs, KbListArgs,
    KbMoveArgs, KbPutArgs, KbRemoveArgs, KbRestoreArgs, KbSettleArgs,
};
use crate::commands::consent::agreed;
use crate::commands::files::{unreadable, write_new};
use crate::context::Context;
use crate::failure::Failure;
use crate::output::moment;
use base::{Base, DATA, Quoting};

/// Runs a command about the documents of the project.
///
/// # Errors
/// The [`Failure`] of the command.
pub async fn run(command: KbCommand, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let base = Base::of(&connection, ctx)?;
    let answer = match command {
        KbCommand::List(args) => list(args, &base, ctx).await,
        KbCommand::Search(args) => finding::search(args, &base, ctx).await,
        KbCommand::Related(args) => finding::related(args, &base, ctx).await,
        KbCommand::Get(args) => get(args, &base, ctx).await,
        KbCommand::Put(args) => put(args, &base, ctx).await,
        KbCommand::Edit(args) => edit(args, &base, ctx).await,
        KbCommand::History(args) => history(args, &base, ctx).await,
        KbCommand::Move(args) => move_to(args, &base, ctx).await,
        KbCommand::Remove(args) => remove(args, &base, ctx).await,
        KbCommand::Restore(args) => restore(args, &base, ctx).await,
        KbCommand::Conflicts(args) => conflicts(args, &base, ctx).await,
        KbCommand::Settle(args) => settle(args, &base, ctx).await,
        KbCommand::Erase(args) => erase(args, &base, ctx).await,
    };
    answer.map_err(with_way_on)
}

/// The refusal with what the command line offers about it.
fn with_way_on(refused: Failure) -> Failure {
    let way = match refused.code.as_str() {
        "text_lost" => "Add --accept-loss.",
        "document_exists" => "Name it with --from.",
        "paragraph_unknown" | "paragraph_ambiguous" => {
            "yw kb get --paragraphs shows the paragraphs with their fingerprints and headings."
        }
        _ => return refused,
    };
    refused.followed_by(way)
}

/// Prints an answer that has words of others.
fn show<T: Serialize>(ctx: &Context, answer: &T, human: impl FnOnce() -> String) {
    let answer = Quoting::of(answer);
    ctx.printer.show_foreign(&answer, || seen_text(&human()));
}

#[derive(Serialize)]
struct Listed {
    documents: Vec<DocumentInVersion>,
}

async fn list(args: KbListArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let mut query = DocumentsQuery {
        folder: args.folder,
        removed: args.removed,
        ..DocumentsQuery::default()
    };
    let mut documents = Vec::new();
    loop {
        let mut part = base.list(&query).await?;
        documents.append(&mut part.documents);
        if part.next.is_none() {
            break;
        }
        query.after = part.next;
    }
    show(
        ctx,
        &Listed {
            documents: documents.clone(),
        },
        || {
            if documents.is_empty() {
                return "There are no such documents.".to_owned();
            }
            let lines = documents.iter().map(|one| {
                let DocumentInVersion { document, shown } = one;
                let (path, version) = (&document.path, document.version);
                format!("{path}  version {version}, {}", signed(shown))
            });
            lines.collect::<Vec<_>>().join("\n")
        },
    );
    Ok(())
}

/// A document with its text.
#[derive(Serialize)]
struct Text<'t> {
    #[serde(flatten)]
    facts: &'t DocumentFacts,
    text: &'t str,
}

/// Where a document was written.
#[derive(Serialize)]
struct Saved<'s> {
    #[serde(flatten)]
    facts: &'s DocumentFacts,
    to: &'s Path,
}

async fn get(args: KbGetArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    if args.paragraphs {
        return paragraphs(&args, base, ctx).await;
    }
    let facts = base.facts(&args.document, args.version).await?;
    let path = &facts.at.shown.path;
    if args.to.is_none() && path.kind() == DocumentKind::File {
        let message = format!("'{path}' is a file; write it to this machine with --to.");
        return Err(Failure::config("not_a_note", message));
    }
    let content = base.content(&facts).await?;
    if let Some(to) = args.to {
        let to = if to.is_dir() {
            to.join(path.name())
        } else {
            to
        };
        write_new(&to, &content)?;
        show(
            ctx,
            &Saved {
                facts: &facts,
                to: &to,
            },
            || {
                let version = facts.at.shown.id;
                format!("Wrote version {version} of {path} to {}.", to.display())
            },
        );
        return Ok(());
    }
    let text = String::from_utf8_lossy(&content);
    show(
        ctx,
        &Text {
            facts: &facts,
            text: &text,
        },
        || format!("{}\n{DATA}\n\n{text}", facts_text(&facts)),
    );
    Ok(())
}

fn facts_text(facts: &DocumentFacts) -> String {
    let DocumentInVersion { document, shown } = &facts.at;
    let role = match facts.role {
        DocumentRole::Living => "",
        DocumentRole::Decision => ", a decision",
        DocumentRole::Journal => ", a journal",
    };
    let mut text = format!(
        "{}{role}: version {}, {}.",
        shown.path,
        shown.id,
        signed(shown)
    );
    if document.version != shown.id {
        text.push_str(&format!(" The latest version is {}.", document.version));
    }
    if document.path != shown.path {
        text.push_str(&format!(" It is now {}.", document.path));
    }
    if let Some(at) = document.removed_at {
        text.push_str(&format!(" It was removed on {}.", moment(at)));
    }
    text
}

#[derive(Serialize)]
struct Paragraphs {
    paragraphs: Vec<NoteParagraph>,
}

async fn paragraphs(args: &KbGetArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let paragraphs = base.all_paragraphs(&args.document).await?;
    let answer = Paragraphs { paragraphs };
    show(ctx, &answer, || {
        let parts = answer.paragraphs.iter().map(|one| {
            let mut place = one.headings.join(" > ");
            if one.nth > 0 {
                place.push_str(&format!(" (number {} of its kind)", one.nth));
            }
            format!("{}  {}\n{}", one.fingerprint, plain_line(&place), one.text)
        });
        let parts: Vec<_> = parts.collect();
        format!("{DATA}\n\n{}", parts.join("\n\n"))
    });
    Ok(())
}

async fn put(args: KbPutArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let content = match &args.file {
        Some(path) => {
            let file = fs::File::open(path).map_err(|error| unreadable(path, &error))?;
            bounded(file).map_err(|error| unreadable(path, &error))?
        }
        None => standard_input()?,
    };
    let put = base.put(args.document, args.from, args.accept_loss, content);
    let change = put.await?;
    show(ctx, &change, || changed(&change));
    Ok(())
}

/// As much as a document may hold, and a byte more when there is more, for the server to refuse.
fn bounded(source: impl Read) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    let most = DocumentKind::File.most_bytes() + 1;
    source.take(most).read_to_end(&mut content)?;
    Ok(content)
}

fn standard_input() -> Result<Vec<u8>, Failure> {
    let input = io::stdin();
    if input.is_terminal() {
        let message = "Nothing was sent: standard input is a terminal. Pipe the text in, or name it on the command line.";
        return Err(Failure::config("no_input", message));
    }
    bounded(input.lock()).map_err(|error| unreadable(Path::new("standard input"), &error))
}

async fn edit(args: KbEditArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let text = |given: Option<String>| match given {
        Some(text) => Ok(text),
        None => String::from_utf8(standard_input()?)
            .map_err(|_| Failure::config("not_text", "Standard input is not a text in UTF-8.")),
    };
    let paragraph = |fingerprint| NamedParagraph {
        fingerprint,
        headings: (!args.heading.is_empty()).then(|| args.heading.clone()),
        nth: args.nth,
    };
    let edit = match (args.replace, args.after, args.remove) {
        (Some(fingerprint), _, _) => NoteEdit::Replace {
            paragraph: paragraph(fingerprint),
            text: text(args.text)?,
        },
        (None, Some(fingerprint), _) => NoteEdit::After {
            paragraph: paragraph(fingerprint),
            text: text(args.text)?,
        },
        (None, None, Some(fingerprint)) => NoteEdit::Remove {
            paragraph: paragraph(fingerprint),
        },
        (None, None, None) => NoteEdit::Under {
            text: text(args.text)?,
            headings: args.heading,
        },
    };
    let change = base.edit(args.document, vec![edit]).await?;
    show(ctx, &change, || changed(&change));
    Ok(())
}

async fn history(args: KbHistoryArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let history = base
        .history(&args.document, args.before, args.limit)
        .await?;
    show(ctx, &history, || {
        let mut lines = vec![history.document.path.to_string()];
        lines.extend(history.versions.iter().map(version_line));
        if let Some(next) = history.next {
            lines.push(format!("Earlier ones: --before {next}"));
        }
        lines.join("\n")
    });
    Ok(())
}

fn version_line(version: &KnownVersion) -> String {
    let cause = match &version.cause {
        OrNewer::Known(cause) => cause_words(cause),
        OrNewer::Newer { kind } => plain_line(kind),
    };
    let mut line = format!("{}  {cause}, {}", version.id, signed(version));
    if let Some(run) = &version.run {
        line.push_str(&format!(", in the run {run}"));
    }
    if version.sha256.is_none() {
        line.push_str("; what it held was erased");
    }
    line
}

fn cause_words(cause: &VersionCause) -> String {
    match cause {
        VersionCause::Written => "written".to_owned(),
        VersionCause::Edited => "edited".to_owned(),
        VersionCause::Live => "written live".to_owned(),
        VersionCause::Moved => "moved".to_owned(),
        VersionCause::LinksRewritten { .. } => {
            "links rewritten after a move of other documents".to_owned()
        }
        VersionCause::Removed => "removed".to_owned(),
        VersionCause::Restored => "brought back".to_owned(),
        VersionCause::WentBack { to } => format!("back to version {to}"),
        VersionCause::Settled { conflict } => format!("conflict {conflict} settled"),
    }
}

/// When a version was written and by whom.
fn signed(version: &KnownVersion) -> String {
    written(&version.authors, moment(version.at))
}

fn written(authors: &[WrittenBy], when: String) -> String {
    let names = authors.iter().map(|author| match author {
        WrittenBy::Member(handle) => handle.to_string(),
        WrittenBy::Name(name) => plain_line(name),
    });
    let names: Vec<_> = names.collect();
    if names.is_empty() {
        when
    } else {
        format!("{when} by {}", names.join(", "))
    }
}

async fn move_to(args: KbMoveArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let from = match args.from {
        Some(from) => from,
        None => base.latest(&args.document).await?.version,
    };
    let change = base.move_to(args.document, args.to, from).await?;
    show(ctx, &change, || changed(&change));
    Ok(())
}

async fn remove(args: KbRemoveArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let from = match args.from {
        Some(from) => from,
        None => base.latest(&args.document).await?.version,
    };
    let change = base.remove(args.document, from).await?;
    show(ctx, &change, || changed(&change));
    Ok(())
}

async fn restore(args: KbRestoreArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let from = match args.from {
        Some(from) => from,
        None => base.latest(&args.document).await?.version,
    };
    let restored = base.restore(args.document, from, args.version, args.to);
    let restored = restored.await?;
    show(ctx, &restored, || {
        let mut text = changed(&restored.change);
        if !restored.led_elsewhere.is_empty() {
            let places = places(&restored.led_elsewhere);
            text.push_str(&format!(
                "\nLinks in it lead now to {places}, and did not when it was written."
            ));
        }
        text
    });
    Ok(())
}

/// What became of a document, whose name it has, and what was not put into it.
fn changed(change: &DocumentChange) -> String {
    let (path, version) = (&change.document.path, change.version);
    let mut lines = vec![match change.outcome {
        ChangeOutcome::Written if change.document.removed_at.is_some() => {
            format!("Removed {path}; the version {version} says so.")
        }
        ChangeOutcome::Written => format!("{path} is now at version {version}."),
        ChangeOutcome::Unchanged => format!("Nothing changed: {path} stays at version {version}."),
        ChangeOutcome::Existing => {
            format!("This was done before; {path} got version {version} then.")
        }
    }];
    if !change.conflicts.is_empty() {
        let numbers = change.conflicts.iter().map(|one| one.id.to_string());
        let numbers: Vec<_> = numbers.collect();
        lines.push(format!(
            "Others had changed the same places. Theirs stay, and yours wait as conflicts: {}. See yw kb conflicts.",
            numbers.join(", ")
        ));
    }
    let names = [
        (&change.naming, "the name that it has now"),
        (&change.left_name, "the name that it left"),
    ];
    for (naming, name) in names {
        let Some(naming) = naming else { continue };
        if !naming.others.is_empty() {
            let others = places(&naming.others);
            let leads = naming.leads_to.as_ref().map_or_else(
                || "a link that says the name alone leads nowhere for sure".to_owned(),
                |to| format!("a link that says the name alone leads to {}", to.path),
            );
            lines.push(format!("Others have {name}: {others}; {leads}."));
        }
        if !naming.before.is_empty() {
            let before = places(&naming.before);
            lines.push(format!("Once {name} was that of {before}."));
        }
    }
    lines.join("\n")
}

fn places(places: &[DocumentPlace]) -> String {
    let paths: Vec<_> = places.iter().map(|one| one.path.to_string()).collect();
    paths.join(", ")
}

/// Where the edition of a conflict was written.
#[derive(Serialize)]
struct SavedEdition {
    conflict: ConflictId,
    to: PathBuf,
}

async fn conflicts(args: KbConflictsArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    if let (Some(conflict), Some(to)) = (args.save, args.to) {
        write_new(&to, &base.edition(conflict).await?)?;
        let saved = SavedEdition { conflict, to };
        show(ctx, &saved, || {
            let to = saved.to.display();
            format!("Wrote the edition of conflict {conflict} to {to}.")
        });
        return Ok(());
    }
    let found = base.conflicts(args.document.as_ref(), args.settled, args.after);
    let found = found.await?;
    show(ctx, &found, || {
        if found.conflicts.is_empty() {
            return "There are no such conflicts.".to_owned();
        }
        let mut parts = vec![DATA.to_owned()];
        parts.extend(found.conflicts.iter().map(conflict_text));
        if let Some(next) = found.next {
            parts.push(format!("The next ones: --after {next}"));
        }
        parts.join("\n\n")
    });
    Ok(())
}

fn conflict_text(listed: &ListedConflict) -> String {
    let ListedConflict {
        conflict,
        path,
        authors,
        settled_by,
    } = listed;
    let Conflict {
        id,
        from,
        against,
        at,
        editions,
        end,
        ..
    } = conflict;
    let about = format!("conflict {id} in {path}: {}", written(authors, moment(*at)));
    if let Some(end) = end {
        let end = match end {
            ConflictEnd::Taken => "taken",
            ConflictEnd::Dropped => "dropped",
        };
        let by = settled_by.as_ref().map(|by| format!(" by {by}"));
        return format!("{about}; {end}{}", by.unwrap_or_default());
    }
    let what = match editions {
        Some(OrNewer::Known(Editions::Text { current, other, .. })) => {
            format!("In the document:\n{current}\nNot in it:\n{other}")
        }
        Some(OrNewer::Known(Editions::Removed { other, .. })) => {
            format!(
                "The document was removed meanwhile; --take brings it back with this.\nNot in it:\n{other}"
            )
        }
        Some(OrNewer::Known(Editions::File { .. })) => {
            format!("A whole file; yw kb conflicts --save {id} --to <path> writes it.")
        }
        Some(OrNewer::Newer { .. }) | None => "This yw is too old to show it.".to_owned(),
    };
    format!("{about}, made from version {from}, against version {against}\n{what}")
}

async fn settle(args: KbSettleArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let end = if args.take {
        ConflictEnd::Taken
    } else {
        ConflictEnd::Dropped
    };
    let change = base.settle(args.conflict, end).await?;
    show(ctx, &change, || changed(&change));
    Ok(())
}

async fn erase(args: KbEraseArgs, base: &Base, ctx: &Context) -> Result<(), Failure> {
    let document = base.facts(&args.document, None).await?.at.document;
    let count = args.versions.len();
    let path = &document.path;
    let what = if args.begin_anew {
        format!(
            "What the open editors of {path} share is begun anew from its text. What they wrote and the server cannot read is lost."
        )
    } else {
        format!(
            "What {count} earlier version(s) of {path} held is erased for good. Their places in the history stay, and snapshots of the database keep the content until their time is over."
        )
    };
    agreed(&what, args.yes, ctx)?;
    let versions = EraseVersions {
        document: args.document,
        versions: args.versions.into_iter().collect(),
    };
    let erased = base.erase(&versions).await?;
    show(ctx, &erased, || {
        if args.begin_anew {
            return "Begun anew.".to_owned();
        }
        let count = erased.erased.len();
        let mut text = format!("Erased what {count} version(s) held.");
        if erased.held_elsewhere > 0 {
            let others = erased.held_elsewhere;
            text.push_str(&format!(
                " {others} other version(s) in the project hold the same."
            ));
        }
        if !erased.conflicts.is_empty() {
            let ids: Vec<_> = erased.conflicts.iter().map(ToString::to_string).collect();
            text.push_str(&format!(
                " Open conflicts have a part of it: {}.",
                ids.join(", ")
            ));
        }
        text
    });
    Ok(())
}
