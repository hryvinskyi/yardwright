//! `POST /v1/sign-in-tickets`: a ticket that signs a browser in as the caller.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use time::OffsetDateTime;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::http::AppState;
use crate::views::reply;

/// A ticket just issued. It is shown in this answer only; the service keeps its hash.
#[derive(Serialize)]
struct TicketAnswer {
    ticket: String,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    expires_at: OffsetDateTime,
}

/// Issues a ticket that signs a browser in as the caller, once and within a minute, on the page
/// `/ui/enter`. It ends the one they had.
///
/// # Errors
/// `forbidden` for an integration.
pub async fn issue(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let issued = state.app.sign_in_tickets.issue(&actor)?;
    let answer = TicketAnswer {
        ticket: issued.ticket.expose().to_owned(),
        expires_at: issued.expires_at,
    };
    Ok(reply(StatusCode::CREATED, &answer))
}
