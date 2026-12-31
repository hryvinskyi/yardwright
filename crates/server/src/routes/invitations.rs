//! `POST /v1/admin/invitations`, `GET /v1/admin/invitations` and
//! `DELETE /v1/admin/invitations/{id}`: the invitations into the caller's project, for its admins.
//! Every route refuses a caller who is no admin before it reads the request.

use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::actor::Actor;
use yw_app::named::NamedInvitation;
use yw_app::use_cases::{InviteInput, Mailing, NotMailed};
use yw_domain::handle::Handle;
use yw_domain::ids::InvitationId;
use yw_domain::invitation::InvitationEnd;
use yw_domain::member::PersonRole;
use yw_domain::notify::MailAddress;

use crate::auth::Authed;
use crate::deadline::Deadline;
use crate::error::ApiError;
use crate::fields::{invitation_in_path, parse, parse_person_role, parse_required};
use crate::http::AppState;
use crate::views::reply;

/// The body of `POST /v1/admin/invitations`.
#[derive(Deserialize)]
pub struct InviteBody {
    role: Option<String>,
    email: Option<String>,
}

/// Where an invitation stands.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum InvitationState {
    Open,
    Used,
    Withdrawn,
    Expired,
}

/// An invitation, without the secret of its link.
#[derive(Serialize)]
pub struct InvitationView {
    id: InvitationId,
    role: PersonRole,
    /// The admin who made it.
    by: Handle,
    state: InvitationState,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    made_at: OffsetDateTime,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    expires_at: OffsetDateTime,
    /// Since when nobody joins with it; `null` while it is open.
    #[serde(serialize_with = "time::serde::rfc3339::option::serialize")]
    ended_at: Option<OffsetDateTime>,
    /// The member who joined with it.
    used_by: Option<Handle>,
    /// The address it was mailed to. It is forgotten when somebody joins with it or it is withdrawn, and
    /// within a day after its time ran out.
    mailed_to: Option<String>,
}

impl InvitationView {
    /// The invitation as it stands at `now`.
    fn of(named: NamedInvitation, now: OffsetDateTime) -> Self {
        let NamedInvitation {
            record,
            by,
            used_by,
        } = named;
        let (state, ended_at) = match record.end {
            Some(InvitationEnd::Used { at, .. }) => (InvitationState::Used, Some(at)),
            Some(InvitationEnd::Withdrawn { at }) => (InvitationState::Withdrawn, Some(at)),
            None if record.is_open(now) => (InvitationState::Open, None),
            None => (InvitationState::Expired, Some(record.expires_at)),
        };
        let mailed_to = record.mailed.and_then(|mailed| mailed.to);
        Self {
            id: record.id,
            role: record.role,
            by,
            state,
            made_at: record.made_at,
            expires_at: record.expires_at,
            ended_at,
            used_by,
            mailed_to: mailed_to.map(|address| address.as_str().to_owned()),
        }
    }
}

/// What became of the mail of an invitation.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum MailView {
    Sent,
    /// Why it was not sent: `unknown_address`, `refused` or `unavailable`.
    NotSent(&'static str),
}

impl MailView {
    const fn of(mailing: Mailing) -> Self {
        match mailing {
            Mailing::Sent => Self::Sent,
            Mailing::NotSent(why) => Self::NotSent(match why {
                NotMailed::UnknownAddress => "unknown_address",
                NotMailed::Refused => "refused",
                NotMailed::Unavailable => "unavailable",
            }),
        }
    }
}

/// An invitation just made. The secret of its link is shown in this answer only; the service keeps its
/// hash.
#[derive(Serialize)]
struct InvitedAnswer {
    invitation: InvitationView,
    secret: String,
    /// `null` when it was to go to no address.
    mail: Option<MailView>,
}

#[derive(Serialize)]
struct InvitationAnswer {
    invitation: InvitationView,
}

#[derive(Serialize)]
struct InvitationsAnswer {
    invitations: Vec<InvitationView>,
}

/// Makes an invitation of a person with `role` and answers `201` with it and the secret of its link,
/// `<address of the service>/ui/join#<secret>`. With `email`, the link goes there by mail too, and
/// `mail` says whether it did. The mail server is waited for only as long as the answer can wait: the
/// secret is in no other one.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `invalid_request` for a missing or invalid field;
/// `invitations_full` (`409`) when the project has as many open ones as it may, `invitations_limited`
/// (`429`) when it sent as many by mail; `mail_off` (`409`) for an `email` on a server that sends no
/// mail.
pub async fn make(
    State(state): State<AppState>,
    Authed(actor): Authed,
    Extension(deadline): Extension<Deadline>,
    body: Result<Json<InviteBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Json(body) = body?;
    let input = InviteInput {
        role: parse_required("role", body.role.as_deref(), parse_person_role)?,
        mail_to: body
            .email
            .as_deref()
            .map(|text| parse("email", text, MailAddress::parse))
            .transpose()?,
    };
    let made = state.app.invitations.make(&actor, input).await?;
    let mail = match made.mail {
        Some(mail) => {
            let mailing = deadline.wait(mail.send()).await;
            Some(mailing.unwrap_or_else(|| {
                tracing::warn!("the mail server did not take an invitation in time");
                Mailing::NotSent(NotMailed::Unavailable)
            }))
        }
        None => None,
    };
    let answer = InvitedAnswer {
        invitation: InvitationView::of(made.invitation, state.clock.now()),
        secret: made.secret.expose().to_owned(),
        mail: mail.map(MailView::of),
    };
    Ok(reply(StatusCode::CREATED, &answer))
}

/// Lists the project's invitations, newest first, those of the last 30 days that are open no more
/// included.
///
/// # Errors
/// `forbidden` unless the caller is an admin.
pub async fn list(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let invitations = invitations_of(&state, &actor).await?;
    Ok(reply(StatusCode::OK, &InvitationsAnswer { invitations }))
}

/// The invitations of the project `admin` administers, newest first, as they stand now.
///
/// # Errors
/// `forbidden` unless they are an admin.
pub async fn invitations_of(
    state: &AppState,
    admin: &Actor,
) -> Result<Vec<InvitationView>, ApiError> {
    let invitations = state.app.invitations.list(admin).await?;
    let now = state.clock.now();
    let views = invitations.into_iter();
    Ok(views.map(|one| InvitationView::of(one, now)).collect())
}

/// Withdraws an invitation, so that nobody joins with its link, and answers it as it is then: one that
/// is open no more stays as it ended.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `not_found` for an id the project has no invitation of.
pub async fn withdraw(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Path(text) = path?;
    let id = invitation_in_path(&text)?;
    let withdrawn = state.app.invitations.withdraw(&actor, id).await?;
    let answer = InvitationAnswer {
        invitation: InvitationView::of(withdrawn, state.clock.now()),
    };
    Ok(reply(StatusCode::OK, &answer))
}
