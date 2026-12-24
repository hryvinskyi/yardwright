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

/// The browser session of `actor`.
///
/// # Errors
/// The answer for the use case's failure.
pub async fn browser_session(state: &AppState, actor: &Actor) -> Result<SessionId, ApiError> {
    let input = RegisterSessionInput {
        host: HostName::parse(HOST).map_err(|_| ApiError::internal())?,
        label: SessionLabel::parse(LABEL).map_err(|_| ApiError::internal())?,
        agent: AgentLabel::parse(AGENT).map_err(|_| ApiError::internal())?,
        push: false,
    };
    let session = state.app.register_session.execute(actor, input).await?;
    Ok(session.id)
}
