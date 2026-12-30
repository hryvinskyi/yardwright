//! `yw admin member` and `yw admin token`.

use std::fmt::Write as _;

use yw_client::api::{ChangeRole, Enrolled, MemberRemoved, NewMember, RoleChanged};
use yw_domain::handle::Handle;
use yw_domain::member::{PersonRole, Role};

use crate::cli::MemberCommand;
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::output::item_label;

/// Runs a command about a member.
///
/// # Errors
/// The [`Failure`] of the command.
pub(super) async fn run(
    command: MemberCommand,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    let client = &connection.client;
    match command {
        MemberCommand::Add(args) => {
            let member = NewMember {
                handle: args.handle,
                display_name: args.name,
                external_login: args.login,
                role: Role::from(args.role),
            };
            let enrolled = client.add_member(&member).await;
            let enrolled = enrolled.map_err(|error| connection.failed(error))?;
            show_token(ctx, &enrolled, "Added")
        }
        MemberCommand::Role(args) => {
            let changed = change_role(&args.handle, args.role.into(), connection).await?;
            ctx.printer.show(&changed, || changed_text(&changed));
            Ok(())
        }
        MemberCommand::Remove(args) => {
            let removed = client.remove_member(&args.handle).await;
            let removed = removed.map_err(|error| connection.failed(error))?;
            ctx.printer.show(&removed, || removed_text(&removed));
            Ok(())
        }
    }
}

/// Revokes every token of a member and prints a new one.
///
/// # Errors
/// The [`Failure`] of the call, or one saying that the token is lost.
pub(super) async fn rotate_token(
    handle: &Handle,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    let enrolled = connection.client.rotate_token(handle).await;
    let enrolled = enrolled.map_err(|error| connection.failed(error))?;
    show_token(ctx, &enrolled, "Revoked every token of")
}

/// Gives a person the role `to` in place of the one they have now.
async fn change_role(
    handle: &Handle,
    to: PersonRole,
    connection: &Connection,
) -> Result<RoleChanged, Failure> {
    let client = &connection.client;
    let members = client.members().await;
    let members = members.map_err(|error| connection.failed(error))?;
    let member = members.iter().find(|member| member.handle == *handle);
    let member = member.ok_or_else(|| {
        Failure::refused("not_found", format!("The project has no member {handle}."))
    })?;
    let change = ChangeRole {
        role: to,
        was: member.role,
    };
    let changed = client.change_role(handle, &change).await;
    changed.map_err(|error| connection.failed(error))
}

fn changed_text(changed: &RoleChanged) -> String {
    let member = &changed.member;
    let mut text = match member.role {
        Role::Admin => format!("{} is an admin of the project now.", member.handle),
        Role::Member => format!(
            "{} is a member of the project now, and no admin.",
            member.handle
        ),
        Role::Importer => format!("{} is an integration.", member.handle),
    };
    if changed.invitations_withdrawn > 0 {
        let _ = write!(
            text,
            " {} open invitation(s) of theirs were withdrawn, because only an admin invites.",
            changed.invitations_withdrawn
        );
    }
    text
}

fn removed_text(removed: &MemberRemoved) -> String {
    let mut text = format!(
        "Removed {} from the project: {} token(s) revoked, {} browser session(s) ended. Their messages stay.",
        removed.member.handle, removed.tokens_revoked, removed.ui_sessions_ended
    );
    if removed.invitations_withdrawn > 0 {
        let _ = write!(
            text,
            "\n{} open invitation(s) of theirs were withdrawn.",
            removed.invitations_withdrawn
        );
    }
    if !removed.released.is_empty() {
        let items: Vec<String> = removed
            .released
            .iter()
            .map(|item| item_label(Some(item), item.id))
            .collect();
        let _ = write!(text, "\nReleased: {}.", items.join(", "));
    }
    let slots = &removed.slots;
    for (what, list) in [
        ("Slots they held", &slots.held),
        ("Queues they left", &slots.waited),
        ("Offers passed on", &slots.offered),
    ] {
        if !list.is_empty() {
            let names: Vec<&str> = list.iter().map(|slot| slot.as_str()).collect();
            let _ = write!(text, "\n{what}: {}.", names.join(", "));
        }
    }
    text
}

/// Prints the member's new token: after its sentence at a terminal, alone on standard output into
/// a pipe, so that `yw admin token rotate <own handle> | yw login` signs in with it.
///
/// # Errors
/// A [`Failure`] when standard output cannot take the token: it is lost, and rotating again is the
/// way to a usable one.
fn show_token(ctx: &Context, enrolled: &Enrolled, verb: &str) -> Result<(), Failure> {
    let sentence = format!(
        "{verb} {} ({}). Their new token is shown only this once; hand it over through a password manager",
        enrolled.member.handle, enrolled.member.display_name,
    );
    ctx.printer
        .show_secret(enrolled, &sentence, enrolled.token.expose())
        .map_err(|_| {
            Failure::refused(
                "token_not_written",
                format!(
                    "The new token of {} could not be written to standard output, so it is lost and the old tokens are revoked; rotate it again (yw admin token rotate {}, or yw-server admin token rotate on the server).",
                    enrolled.member.handle, enrolled.member.handle
                ),
            )
            .after_answer()
        })
}
