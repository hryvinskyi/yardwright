//! The session a person's claims made in the browser belong to: one of theirs, labelled `web` on the
//! host `web`, registered on first use and reused afterwards.

use yw_app::Actor;
use yw_app::use_cases::RegisterSessionInput;
use yw_domain::ids::SessionId;
use yw_domain::message::SessionLabel;
use yw_domain::session::{AgentLabel, HostName};

use crate::error::ApiError;
use crate::http::AppState;

const HOST: &str = "web";
const LABEL: &str = "web";
const AGENT: &str = "browser";

/// The label that signs what a person writes and claims in the browser.
///
/// # Errors
/// The answer of a server that broke its own rule, when the label is not one.
pub fn web_label() -> Result<SessionLabel, ApiError> {
    SessionLabel::parse(LABEL).map_err(|_| ApiError::internal())
}

/// The browser session of `actor`.
///
/// # Errors
/// The answer for the use case's failure.
pub async fn browser_session(state: &AppState, actor: &Actor) -> Result<SessionId, ApiError> {
    let input = RegisterSessionInput {
        host: HostName::parse(HOST).map_err(|_| ApiError::internal())?,
        label: web_label()?,
        agent: AgentLabel::parse(AGENT).map_err(|_| ApiError::internal())?,
        push: false,
    };
    let session = state.app.register_session.execute(actor, input).await?;
    Ok(session.id)
}
