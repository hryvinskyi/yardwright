//! `yw admin invite`.

use std::fmt::Write as _;

use serde::Serialize;

use yw_client::api::{
    Invitation, InvitationMail, InvitationState, Invited, NewInvitation, NotMailed,
};
use yw_domain::handle::Handle;
use yw_domain::ids::InvitationId;
use yw_domain::member::PersonRole;
use yw_domain::notify::MailAddress;

use crate::cli::{InviteAction, InviteArgs};
use crate::context::{Connection, Context};
use crate::failure::Failure;
use crate::output::moment;

/// Runs a command about invitations.
///
/// # Errors
/// The [`Failure`] of the command.
pub(super) async fn run(
    args: InviteArgs,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    match args.action {
        None => invite(args.role.into(), args.email, connection, ctx).await,
        Some(InviteAction::List) => list(connection, ctx).await,
        Some(InviteAction::Withdraw(args)) => withdraw(args.id, connection, ctx).await,
    }
}

/// An invitation just made, with its link.
#[derive(Serialize)]
struct InvitedAnswer<'a> {
    #[serde(flatten)]
    invited: &'a Invited,
    link: &'a str,
}

/// Makes an invitation and prints its link: after its sentence at a terminal, alone on standard output
/// into a pipe.
async fn invite(
    role: PersonRole,
    email: Option<MailAddress>,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    let client = &connection.client;
    let new = NewInvitation { role, email };
    let invited = client.invite(&new).await;
    let invited = invited.map_err(|error| connection.failed(error))?;
    let link = client.join_link(&invited);
    let answer = InvitedAnswer {
        invited: &invited,
        link: &link,
    };
    let (mailed, not_mailed) = mail_text(&new, &invited);
    let sentence = format!(
        "Invitation #{} lets one person join the project {} as {} until {}.{mailed} The link is shown only this once; give it to nobody but them",
        invited.invitation.id,
        connection.me.project.slug,
        role_text(role),
        moment(invited.invitation.expires_at),
    );
    let shown = ctx.printer.show_secret(&answer, &sentence, &link);
    if let Some(not_mailed) = not_mailed {
        ctx.printer.warn(&not_mailed);
    }
    shown.map_err(|_| {
        let id = invited.invitation.id;
        Failure::refused(
            "link_not_written",
            format!(
                "The link of invitation #{id} could not be written to standard output, so it is lost; withdraw the invitation (yw admin invite withdraw {id}) and make another."
            ),
        )
        .after_answer()
    })
}

/// What became of the mail: a part of the sentence about the invitation when it was sent, a warning when
/// it was not.
fn mail_text(new: &NewInvitation, invited: &Invited) -> (String, Option<String>) {
    let (Some(address), Some(mail)) = (&new.email, invited.mail) else {
        return (String::new(), None);
    };
    match mail {
        InvitationMail::Sent => (format!(" Its link went to {address} by mail."), None),
        InvitationMail::NotSent(why) => {
            let why = match why {
                NotMailed::UnknownAddress => "the mail server knows no such address",
                NotMailed::Refused => "the mail server refused it",
                NotMailed::Unavailable => "the mail server could not be reached",
            };
            let warning = format!("No mail went to {address}: {why}. Give them the link yourself.");
            (String::new(), Some(warning))
        }
    }
}

async fn list(connection: &Connection, ctx: &Context) -> Result<(), Failure> {
    let answer = connection.client.invitations().await;
    let answer = answer.map_err(|error| connection.failed(error))?;
    ctx.printer.show(&answer, || {
        if answer.invitations.is_empty() {
            return "The project has no invitations.".to_owned();
        }
        let lines: Vec<String> = answer.invitations.iter().map(line).collect();
        lines.join("\n")
    });
    Ok(())
}

async fn withdraw(id: InvitationId, connection: &Connection, ctx: &Context) -> Result<(), Failure> {
    let answer = connection.client.withdraw_invitation(id).await;
    let answer = answer.map_err(|error| connection.failed(error))?;
    let invitation = &answer.invitation;
    ctx.printer.show(&answer, || match invitation.state {
        InvitationState::Withdrawn => {
            format!("Invitation #{id} is withdrawn: nobody joins by its link.")
        }
        InvitationState::Open | InvitationState::Used | InvitationState::Expired => format!(
            "Invitation #{id} was not withdrawn, because it was open no more: {}.",
            state_text(invitation)
        ),
    });
    Ok(())
}

/// One line for an invitation: `#3 as a member, open until 2026-03-09 09:00 UTC; made by alice`.
fn line(invitation: &Invitation) -> String {
    let mut line = format!(
        "#{} as {}, {}; made by {}",
        invitation.id,
        role_text(invitation.role),
        state_text(invitation),
        by_text(invitation.by.as_ref()),
    );
    if let Some(address) = &invitation.mailed_to {
        let _ = write!(line, ", mailed to {address}");
    }
    line
}

fn state_text(invitation: &Invitation) -> String {
    let ended = moment(invitation.ended_at.unwrap_or(invitation.expires_at));
    match invitation.state {
        InvitationState::Open => format!("open until {}", moment(invitation.expires_at)),
        InvitationState::Used => match &invitation.used_by {
            Some(handle) => format!("used by {handle} on {ended}"),
            None => format!("used on {ended}"),
        },
        InvitationState::Withdrawn => format!("withdrawn on {ended}"),
        InvitationState::Expired => format!("expired on {ended}"),
    }
}

fn by_text(by: Option<&Handle>) -> &str {
    by.map_or("the operator of the server", Handle::as_str)
}

const fn role_text(role: PersonRole) -> &'static str {
    match role {
        PersonRole::Admin => "an admin",
        PersonRole::Member => "a member",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn whoever_invites_hears_why_no_mail_went_and_gives_the_link_themselves() {
        let new = NewInvitation {
            role: PersonRole::Member,
            email: Some("erin@example.com".parse().unwrap()),
        };
        for (why, said) in [
            ("unknown_address", "the mail server knows no such address"),
            ("refused", "the mail server refused it"),
            ("unavailable", "the mail server could not be reached"),
        ] {
            let invited = serde_json::from_value(json!({
                "invitation": {
                    "id": 3, "role": "member", "by": "alice", "state": "open",
                    "made_at": "2026-03-02T09:00:00Z", "expires_at": "2026-03-09T09:00:00Z",
                    "ended_at": null, "used_by": null, "mailed_to": null,
                },
                "secret": "yw_example",
                "mail": {"not_sent": why},
            }));
            let warning =
                format!("No mail went to erin@example.com: {said}. Give them the link yourself.");
            assert_eq!(
                mail_text(&new, &invited.unwrap()),
                (String::new(), Some(warning))
            );
        }
    }
}
