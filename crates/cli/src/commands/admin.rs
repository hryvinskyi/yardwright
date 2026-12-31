//! `yw admin`: members, invitations, tokens, the project and its settings, and forced releases.

mod invitations;
mod members;
mod project;
mod settings;

use yw_domain::ids::ThreadId;
use yw_domain::item::ItemKey;

use crate::cli::{AdminCommand, AdminThreadCommand, SettingsCommand, TokenCommand};
use crate::commands::{slot, work::show_ended};
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Runs an admin command.
///
/// # Errors
/// The [`Failure`] of the command.
pub async fn run(command: AdminCommand, ctx: &Context) -> Result<(), Failure> {
    let connection = &ctx.connect().await?;
    match command {
        AdminCommand::Member(command) => members::run(command, connection, ctx).await,
        AdminCommand::Token(TokenCommand::Rotate(args)) => {
            members::rotate_token(&args.handle, connection, ctx).await
        }
        AdminCommand::Invite(args) => invitations::run(args, connection, ctx).await,
        AdminCommand::Project(command) => project::run(command, connection, ctx).await,
        AdminCommand::Settings(SettingsCommand::Apply(args)) => {
            settings::apply(&args.file, connection, ctx).await
        }
        AdminCommand::Slot(command) => slot::admin(command, connection, ctx).await,
        AdminCommand::Thread(AdminThreadCommand::Delete(args)) => {
            delete_thread(args.id, connection, ctx).await
        }
        AdminCommand::ForceRelease(args) => force_release(&args.key, connection, ctx).await,
    }
}

async fn delete_thread(
    id: ThreadId,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    let deleted = connection.client.delete_thread(id).await;
    let deleted = deleted.map_err(|error| connection.failed(error))?;
    ctx.printer.show(&deleted, || {
        format!(
            "Deleted conversation #{} with its {} message(s).",
            deleted.thread_id, deleted.messages
        )
    });
    Ok(())
}

async fn force_release(
    key: &ItemKey,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    let item = connection.resolve(key).await?;
    let ended = connection.client.force_release(item).await;
    let ended = ended.map_err(|error| connection.failed(error))?;
    show_ended(ctx, &ended, "Force-released");
    Ok(())
}
