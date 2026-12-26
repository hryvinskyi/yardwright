//! `GET /ui/api/runs/{run}/reviewers`: what the reviewers of a run's pull request say at its lines on
//! the tracker, for the member whose run it is.

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use time::OffsetDateTime;

use yw_app::ports::{LineSide, ReviewTalk, TalkComment};
use yw_app::use_cases::ReviewersSaid;

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::run_in_path;
use crate::http::AppState;
use crate::views::reply;

/// The answer.
#[derive(Serialize)]
struct ReviewersView {
    /// `no_pull`, `not_read`, `unanswered` or `said`.
    status: &'static str,
    /// The pull request, unless there is none.
    pr: Option<String>,
    /// The conversations, the one begun first first; empty unless they were read.
    talks: Vec<TalkView>,
    /// Whether the tracker has more than these.
    more: bool,
}

/// A conversation at a line.
#[derive(Serialize)]
struct TalkView {
    path: String,
    side: &'static str,
    line: Option<u32>,
    quote: String,
    settled: bool,
    comments: Vec<CommentView>,
}

/// A comment of one.
#[derive(Serialize)]
struct CommentView {
    author: Option<String>,
    text: String,
    cut: bool,
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    at: OffsetDateTime,
    url: String,
}

impl From<TalkComment> for CommentView {
    fn from(comment: TalkComment) -> Self {
        Self {
            author: comment.author.map(|author| author.to_string()),
            text: comment.body,
            cut: comment.cut,
            at: comment.at,
            url: comment.url,
        }
    }
}

impl From<ReviewTalk> for TalkView {
    fn from(talk: ReviewTalk) -> Self {
        Self {
            path: talk.path,
            side: match talk.side {
                LineSide::Old => "old",
                LineSide::Now => "now",
            },
            line: talk.line,
            quote: talk.quote,
            settled: talk.settled,
            comments: talk.comments.into_iter().map(CommentView::from).collect(),
        }
    }
}

impl From<ReviewersSaid> for ReviewersView {
    fn from(said: ReviewersSaid) -> Self {
        let empty = |status, pr| Self {
            status,
            pr,
            talks: Vec::new(),
            more: false,
        };
        match said {
            ReviewersSaid::NoPull => empty("no_pull", None),
            ReviewersSaid::NotRead(pr) => empty("not_read", Some(pr.to_string())),
            ReviewersSaid::Unanswered(pr) => empty("unanswered", Some(pr.to_string())),
            ReviewersSaid::Said(pr, read) => Self {
                status: "said",
                pr: Some(pr.to_string()),
                talks: read.talks.into_iter().map(TalkView::from).collect(),
                more: read.more,
            },
        }
    }
}

/// What the reviewers of the viewer's run said.
///
/// # Errors
/// `invalid_request` for a key yw does not make; `not_found` for a run nobody reported and for
/// another member's.
pub async fn read(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, ApiError> {
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let said = state.app.run_reviewers.read(&actor, run).await?;
    Ok(reply(StatusCode::OK, &ReviewersView::from(said)))
}
