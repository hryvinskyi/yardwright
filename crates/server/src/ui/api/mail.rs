//! `GET`, `PUT` and `DELETE /ui/api/me/mail`, `POST /ui/api/me/mail/confirm` and
//! `PUT /ui/api/me/mail/signs-in`: the caller's own mail address, and whether a link sent there signs a
//! browser in as them. Every answer is the address as it stands then.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};

use yw_app::use_cases::{ChannelStanding, ChannelView};
use yw_domain::notify::ChannelKind;

use crate::error::ApiError;
use crate::fields::required;
use crate::http::AppState;
use crate::ui::session::UiSession;
use crate::views::notify::ChannelLineView;
use crate::views::reply;

/// The address, and what the person may do with it in this browser.
#[derive(Serialize)]
struct MailAnswer {
    #[serde(flatten)]
    line: ChannelLineView,
    /// Whether a link sent there signs a browser in as them.
    signs_in: bool,
    /// Whether they signed in so lately that they may set the address or allow the sign-in.
    may_change: bool,
}

/// The caller's address.
///
/// # Errors
/// `forbidden` for an integration.
pub(super) async fn read(
    State(state): State<AppState>,
    Extension(session): Extension<UiSession>,
) -> Result<Response, ApiError> {
    let mail = &state.app.mail_of_member;
    let mail = mail.read(session.actor(), session.secret()).await?;
    let signs_in = matches!(
        mail.standing,
        Some(ChannelStanding::Confirmed { signs_in: true, .. })
    );
    let answer = MailAnswer {
        line: ChannelLineView::of(ChannelView {
            kind: ChannelKind::Email,
            offered: mail.offered,
            standing: mail.standing,
        }),
        signs_in,
        may_change: mail.may_change,
    };
    Ok(reply(StatusCode::OK, &answer))
}

/// The body of `PUT /ui/api/me/mail`.
#[derive(Deserialize)]
pub(super) struct AddressBody {
    address: Option<String>,
}

/// Sets the caller's address in place of the one they had, and sends a code there.
///
/// # Errors
/// `sign_in_again` (`403`) when the person signed in more than 15 minutes ago; `channel_unavailable`
/// (`409`) where nobody signs in by mail; `channel_address_invalid` (`422`); `code_too_soon` (`429`,
/// details: `retry_at`); `channel_unreachable` (`422`).
pub(super) async fn set(
    state: State<AppState>,
    session: Extension<UiSession>,
    body: Result<Json<AddressBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body?;
    let address = required("address", body.address)?;
    let mail = &state.app.mail_of_member;
    mail.set_address(session.actor(), session.secret(), address.trim())
        .await?;
    read(state, session).await
}

/// The body of `POST /ui/api/me/mail/confirm`.
#[derive(Deserialize)]
pub(super) struct ConfirmBody {
    code: Option<String>,
}

/// Confirms the caller's address with the code sent there.
///
/// # Errors
/// `nothing_to_confirm` (`404`); `confirm_wrong` (`422`, details: `left`); `confirm_exhausted` and
/// `confirm_expired` (`422`).
pub(super) async fn confirm(
    state: State<AppState>,
    session: Extension<UiSession>,
    body: Result<Json<ConfirmBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body?;
    let code = required("code", body.code)?;
    let mail = &state.app.mail_of_member;
    mail.confirm(session.actor(), &code).await?;
    read(state, session).await
}

/// The body of `PUT /ui/api/me/mail/signs-in`.
#[derive(Deserialize)]
pub(super) struct SignsInBody {
    signs_in: Option<bool>,
    /// The address the person was shown when they allowed it.
    address: Option<String>,
}

/// Lets a link sent to the caller's address sign a browser in as them, or no longer.
///
/// # Errors
/// To allow it: `sign_in_again` (`403`) when the person signed in more than 15 minutes ago;
/// `no_confirmed_address`, `address_changed` when their address is another one than `address`, and
/// `channel_unavailable` (`409`).
pub(super) async fn allow(
    state: State<AppState>,
    session: Extension<UiSession>,
    body: Result<Json<SignsInBody>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = body?;
    let mail = &state.app.mail_of_member;
    if required("signs_in", body.signs_in)? {
        let address = required("address", body.address)?;
        mail.allow(session.actor(), session.secret(), &address)
            .await?;
    } else {
        mail.disallow(session.actor()).await?;
    }
    read(state, session).await
}

/// Removes the caller's address, if they have one, and what waited to be sent there.
///
/// # Errors
/// `forbidden` for an integration.
pub(super) async fn remove(
    state: State<AppState>,
    session: Extension<UiSession>,
) -> Result<Response, ApiError> {
    state.app.mail_of_member.remove(session.actor()).await?;
    read(state, session).await
}
