//! The connection on which people have documents open, and the ticket that opens it: a program in a browser cannot
//! send a token with the request for a connection.

use std::time::Instant;

use axum::Extension;
use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde::Serialize;
use time::OffsetDateTime;

use yw_app::public_url::PublicUrl;
use yw_app::use_cases::SignedIn;

use crate::auth::{Authed, ClientAddress};
use crate::error::ApiError;
use crate::http::AppState;
use crate::live::frames::PROTOCOL;
use crate::live::{LiveDocuments, MOST_MESSAGE};
use crate::rate_limit::retry_after_secs;
use crate::ui::UiSession;
use crate::views::reply;

/// What a ticket follows where a connection names its protocols.
const TICKET: &str = "yw.ticket.";

/// A ticket just issued. It is shown in this answer only.
#[derive(Serialize)]
struct LiveTicketAnswer {
    ticket: String,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    expires_at: OffsetDateTime,
    /// The versions of the protocol that the connection may speak.
    protocols: [&'static str; 1],
}

/// Issues a ticket that opens one connection as the caller within half a minute.
///
/// # Errors
/// `forbidden` for an integration; `knowledge_off`; `project_moved` or `project_ends` when the project takes no
/// changes; `live_unavailable` on a server that serves no open documents.
pub async fn ticket(
    State(state): State<AppState>,
    session: Option<Extension<UiSession>>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    actor.require_person()?;
    served(&state)?;
    let session = session.as_ref().map(|Extension(session)| session.secret());
    let issued = state.app.live_tickets.issue(&actor, session)?;
    let by = SignedIn {
        actor,
        session: None,
    };
    state.app.write_live.who(&by).await?;
    let answer = LiveTicketAnswer {
        ticket: issued.ticket.expose().to_owned(),
        expires_at: issued.expires_at,
        protocols: [PROTOCOL],
    };
    Ok(reply(StatusCode::CREATED, &answer))
}

/// Opens the connection, for whoever names a ticket and the protocol in `Sec-WebSocket-Protocol`.
///
/// # Errors
/// `unauthorized` for a ticket that lets nobody in, and for one of a browser when a page of another site asks;
/// `too_many_attempts`; `knowledge_off`, `project_moved`, `project_ends`; `protocol_unsupported` with the
/// `protocols` that this server speaks; `upgrade_required` for a request that opens no connection.
pub async fn connect(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let live = served(&state)?.clone();
    let upgrade = upgrade.map_err(|refused| {
        tracing::debug!(reason = %refused.body_text(), "a request opened no connection");
        ApiError::new(
            StatusCode::UPGRADE_REQUIRED,
            "upgrade_required",
            "this route opens a WebSocket; a proxy in front of yw has to pass the upgrade on",
        )
    })?;
    state
        .limiter
        .admit(client, Instant::now())
        .map_err(|wait| ApiError::too_many_attempts(retry_after_secs(wait)))?;
    let asked = protocols(&headers);
    let ticket = asked.iter().find_map(|name| name.strip_prefix(TICKET));
    let by = ticket
        .and_then(|ticket| state.app.live_tickets.take(ticket))
        .filter(|by| by.session.is_none() || is_own_page(&headers, live.public_url()));
    let Some(by) = by else {
        state.limiter.spend(client, Instant::now());
        return Err(ApiError::unauthorized());
    };
    let who = state.app.write_live.who(&by).await?;
    if !asked.contains(&PROTOCOL) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "protocol_unsupported",
            "this server speaks none of the protocols that the program named",
        )
        .with_detail("protocols", [PROTOCOL]));
    }
    Ok(upgrade
        .protocols([PROTOCOL])
        .max_message_size(MOST_MESSAGE)
        .max_frame_size(MOST_MESSAGE)
        .on_upgrade(move |socket| live.serve(socket, by, who)))
}

fn served(state: &AppState) -> Result<&LiveDocuments, ApiError> {
    state.live.as_ref().ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "live_unavailable",
            "this server serves no open documents",
        )
    })
}

fn protocols(headers: &HeaderMap) -> Vec<&str> {
    let named = headers.get_all(header::SEC_WEBSOCKET_PROTOCOL).iter();
    let named = named.filter_map(|value| value.to_str().ok());
    named
        .flat_map(|names| names.split(','))
        .map(str::trim)
        .collect()
}

/// Whether a page of yw itself asks: one at the address that people open yw at, or, when the operator named
/// none, at the host that the request goes to.
fn is_own_page(headers: &HeaderMap, public_url: Option<&PublicUrl>) -> bool {
    let text = |name| headers.get(name)?.to_str().ok();
    let Some(origin) = text(header::ORIGIN) else {
        return false;
    };
    if let Some(url) = public_url {
        return origin.eq_ignore_ascii_case(url.as_str());
    }
    let host = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"));
    host.zip(text(header::HOST))
        .is_some_and(|(page, asked)| page.eq_ignore_ascii_case(asked))
}
