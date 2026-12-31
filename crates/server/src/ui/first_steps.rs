//! `GET /ui/api/first-steps`: how far the member is on the way to their first run. The card on Now
//! starts from the same answer, which the page holds.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

use yw_app::use_cases::WayToFirstRun;
use yw_domain::first_steps::{FirstStep, Unready};
use yw_domain::run::RunReason;
use yw_domain::run::listener::MachineLack;
use yw_domain::session::HostName;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::http::AppState;
use crate::views::reply;

/// How far a member is.
#[derive(Serialize)]
pub struct WayView {
    /// Those they took of `signed_in`, `listens`, `agent_ready` and `pull_request`, in this order.
    taken: Vec<&'static str>,
    /// Their machine that listens now with no agent ready there.
    unready: Option<UnreadyView>,
}

/// A machine on which no run would come to a pull request.
#[derive(Serialize)]
struct UnreadyView {
    /// The machine's name.
    host: HostName,
    /// What stands in the way there.
    because: Because,
}

/// Why no run on a machine would come to a pull request.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Because {
    /// It lacks what opens one.
    Lacks(MachineLack),
    /// None of its agents can work, and why.
    NoAgent(RunReason),
    /// It does not say which agents it has.
    Untold,
}

impl From<Unready> for Because {
    fn from(unready: Unready) -> Self {
        match unready {
            Unready::Lacks(lack) => Self::Lacks(lack),
            Unready::NoAgent(why) => Self::NoAgent(why),
            Unready::Untold => Self::Untold,
        }
    }
}

impl From<WayToFirstRun> for WayView {
    fn from(way: WayToFirstRun) -> Self {
        Self {
            taken: way.taken.into_iter().map(FirstStep::name).collect(),
            unready: way.unready.map(|(host, unready)| UnreadyView {
                host,
                because: unready.into(),
            }),
        }
    }
}

/// Answers how far the member is.
///
/// # Errors
/// The answer for the use case's failure.
pub async fn read(
    State(state): State<AppState>,
    Authed(actor): Authed,
) -> Result<Response, ApiError> {
    let way = state.app.first_steps.read(&actor).await?;
    Ok(reply(StatusCode::OK, &WayView::from(way)))
}
