//! The notes of a work item: `note` and `react`.

use yw_client::api::{ChangeNoteRequest, NoteRequest};
use yw_domain::ids::{ItemId, NoteId};

use super::files::{self, NoteToCome};
use crate::cli::{NoteArgs, ReactArgs};
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Adds a note to an item, with the files it shows, or changes or deletes one the caller wrote.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn note(args: NoteArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    if let Some(note) = args.delete {
        return delete(item, note, &connection, ctx).await;
    }
    let text = args.text.unwrap_or_default();
    if let Some(note) = args.edit {
        return change(item, note, text, &connection, ctx).await;
    }
    let to_come = NoteToCome {
        text: &text,
        publish: args.publish,
    };
    let mut sent = files::send(&connection, item, &args.attach, Some(&to_come)).await?;
    if let Some(failure) = sent.failure.take() {
        files::take_back(&connection, item, &sent.files).await;
        return Err(failure);
    }
    let request = NoteRequest {
        publish: args.publish,
        files: sent.files.iter().map(|sent| sent.file.id).collect(),
        key: sent.note.take(),
        text,
    };
    let noted = match connection.client.note(item, &request).await {
        Ok(noted) => noted,
        Err(error) => {
            files::take_back(&connection, item, &sent.files).await;
            return Err(connection.failed(error));
        }
    };
    let note = noted.note.id;
    if noted.existing {
        let there = match connection.client.files(item).await {
            Ok(listed) => listed.files,
            Err(error) => {
                files::take_back(&connection, item, &sent.files).await;
                return Err(connection.failed(error));
            }
        };
        let shows = |id| (there.iter()).any(|file| file.id == id && file.note == Some(note));
        let unneeded: Vec<_> = (sent.files.iter())
            .filter(|sent| !shows(sent.file.id))
            .collect();
        let changed = noted.note.edited_at.is_some() || !unneeded.is_empty();
        files::take_back(&connection, item, unneeded).await;
        if changed {
            return Err(Failure::refused(
                "note_changed_since",
                format!(
                    "The same command wrote note {note} on #{item} before, and its text or its files were changed since; nothing was added. Change the text to write another note."
                ),
            ));
        }
    }
    ctx.printer.show(&noted, || {
        if noted.existing {
            format!(
                "#{item} has note {note} with its files; it was written once, by this command or by the same one before."
            )
        } else {
            format!("Noted on #{item} (note {note}).")
        }
    });
    Ok(())
}

async fn change(
    item: ItemId,
    note: NoteId,
    text: String,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    let request = ChangeNoteRequest {
        text,
        only_from: None,
    };
    let changed = connection
        .client
        .change_note(item, note, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&changed, || {
        if changed.changed {
            format!("Changed note {note} on #{item}.")
        } else {
            format!("Nothing changed: note {note} on #{item} says so already.")
        }
    });
    Ok(())
}

async fn delete(
    item: ItemId,
    note: NoteId,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    let deleted = connection
        .client
        .remove_note(item, note)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&deleted, || {
        if deleted.removed {
            format!("Deleted note {note} on #{item}.")
        } else {
            format!("Nothing changed: #{item} has no note {note}.")
        }
    });
    Ok(())
}

/// Gives a note the caller's reaction, or takes it back.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn react(args: ReactArgs, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let item = connection.resolve(&args.key).await?;
    let reacted = connection
        .client
        .react(item, args.note, args.reaction, !args.undo)
        .await
        .map_err(|error| connection.failed(error))?;
    let (note, reaction) = (args.note, args.reaction.as_str());
    ctx.printer
        .show(&reacted, || match (reacted.given, reacted.changed) {
            (true, true) => format!("Gave note {note} on #{item} your {reaction}."),
            (true, false) => {
                format!("Nothing changed: note {note} on #{item} has your {reaction} already.")
            }
            (false, true) => format!("Took your {reaction} back from note {note} on #{item}."),
            (false, false) => {
                format!("Nothing changed: note {note} on #{item} had no {reaction} of yours.")
            }
        });
    Ok(())
}
