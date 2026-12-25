//! The notes of a work item: `note` and `react`.

use yw_client::api::{ChangeNoteRequest, NoteRequest};
use yw_domain::ids::{ItemId, NoteId};

use crate::cli::{NoteArgs, ReactArgs};
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Adds a note to an item, or changes or deletes one the caller wrote.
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
    let request = NoteRequest {
        text,
        publish: args.publish,
    };
    let noted = connection
        .client
        .note(item, &request)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&noted, || {
        format!("Noted on #{item} (note {}).", noted.note.id)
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
