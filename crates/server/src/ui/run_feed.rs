//! `GET /ui/api/runs/{run}/steps`: what a run of the viewer did, a page of steps at a time, for the
//! script that draws its session. Nobody reads another member's.

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_app::ports::{StepPage, StepsOf};
use yw_domain::item::SendingKey;
use yw_domain::run::sessions::{RunSessions, SessionNumber};
use yw_domain::run::step::{HelperEnd, RunStep, StepId, StepLine};
use yw_domain::run::wishes::WordsWish;
use yw_domain::run::words::{KeptWords, RunWords, WordPictures};
use yw_domain::run::{RunHelper, RunState};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::fields::{MAX_RECORD_ID, parse, run_in_path};
use crate::http::AppState;
use crate::views::reply;

/// Which steps are asked for: the latest ones unless a number is named.
#[derive(Deserialize)]
pub struct FeedQuery {
    /// Those after this one.
    after: Option<u64>,
    /// Those before this one.
    before: Option<u64>,
    /// Those of a helper in place of the run's own agent.
    agent: Option<String>,
    /// Those of the session of this number in place of every session.
    session: Option<u32>,
}

/// The number of a step that `field` names.
fn number(field: &str, asked: Option<u64>) -> Result<Option<u64>, ApiError> {
    match asked {
        Some(seq) if seq > MAX_RECORD_ID => Err(ApiError::invalid_field(
            field,
            &"no step has a number this high",
        )),
        asked => Ok(asked),
    }
}

impl FeedQuery {
    fn page(&self) -> Result<StepPage, ApiError> {
        match (number("after", self.after)?, number("before", self.before)?) {
            (None, None) => Ok(StepPage::Last),
            (None, Some(seq)) => Ok(StepPage::Before(seq)),
            (Some(seq), None) => Ok(StepPage::After(seq)),
            (Some(_), Some(_)) => Err(ApiError::invalid_field(
                "after",
                &"a page is before a step or after one, not both",
            )),
        }
    }

    fn whose(&self) -> Result<StepsOf, ApiError> {
        Ok(match self.agent.as_deref() {
            None => StepsOf::Agent,
            Some(text) => StepsOf::Helper(parse("agent", text, StepId::parse)?),
        })
    }

    fn session(&self) -> Result<Option<SessionNumber>, ApiError> {
        let asked = self.session.map(SessionNumber::new).transpose();
        asked.map_err(|rule| ApiError::invalid_field("session", &rule))
    }
}

#[derive(Serialize)]
struct FeedAnswer {
    /// The steps, by their numbers.
    steps: Vec<RunStep>,
    /// Whether there are others past them, on the side that was asked for.
    more: bool,
    /// Every helper of the run, or of the session that was asked for, the one started first first.
    helpers: Vec<HelperView>,
    /// Whether the run is over. The last of its steps may come after its end.
    ended: bool,
    /// Whether the run did more than is kept of one.
    full: bool,
    /// Whether it had steps that are no longer kept here.
    removed: bool,
    /// What the viewer said to it and it has not written down yet.
    words: Option<WordsView>,
    /// How many times its machine told what it changed; `None` while it told nothing of it, and once
    /// that is no longer kept.
    changed: Option<u64>,
}

/// What waits to be heard by a run.
#[derive(Serialize)]
struct WordsView {
    /// What a change of it or taking it back names it by.
    key: SendingKey,
    text: RunWords,
    /// When it was said.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    said_at: OffsetDateTime,
    /// Whether the run is writing it down now, when it can no longer be changed.
    taken: bool,
    /// The pictures that go with it; absent when there are none.
    #[serde(skip_serializing_if = "WordPictures::is_empty")]
    pictures: WordPictures,
    /// What the viewer asked for together with it; absent when nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    wish: Option<WordsWish>,
    /// Whether it waits because the `yw` that came for it does not take all that goes with it, its
    /// pictures or its wish; absent when it does not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pictures_not_taken: bool,
}

impl WordsView {
    /// What waits at `now` for a run that stands at `state`.
    fn of(words: KeptWords, state: RunState, now: OffsetDateTime) -> Self {
        Self {
            taken: !words.are_free(state, now),
            pictures: words.said.pictures,
            wish: words.said.wish,
            pictures_not_taken: words.too_old_came_at.is_some(),
            key: words.said.key,
            text: words.said.text,
            said_at: words.said_at,
        }
    }
}

/// A helper of a run.
#[derive(Serialize)]
struct HelperView {
    helper: StepId,
    /// What kind of helper it is.
    role: StepLine,
    /// Its task in short.
    title: StepLine,
    /// How it ended; `None` while nothing said so.
    end: Option<HelperEnd>,
    /// Whether its agent went on in another session before that was told; absent when it did not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    left: bool,
}

impl HelperView {
    /// What is told of a helper of a run with these sessions.
    fn of(told: RunHelper, sessions: Option<&RunSessions>) -> Self {
        Self {
            left: told.is_left(sessions),
            helper: told.helper,
            role: told.role,
            title: told.title,
            end: told.end,
        }
    }
}

/// A page of the steps of the viewer's run.
///
/// # Errors
/// `invalid_request` for a key yw does not make and for a page, a helper or a session nobody can name;
/// `not_found` for a run nobody reported and for another member's.
pub async fn steps(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<FeedQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    let Path(segment) = path?;
    let run = run_in_path(&segment)?;
    let Query(query) = query?;
    let feed = state
        .app
        .run_steps
        .read(
            &actor,
            run,
            &query.whose()?,
            query.session()?,
            query.page()?,
        )
        .await?;
    let stands = feed.run.report.standing.state;
    let sessions = feed.run.report.sessions.as_ref();
    let helpers = feed.helpers.into_iter();
    let now = state.clock.now();
    Ok(reply(
        StatusCode::OK,
        &FeedAnswer {
            steps: feed.steps,
            more: feed.more,
            helpers: helpers.map(|one| HelperView::of(one, sessions)).collect(),
            ended: feed.run.ended_at.is_some(),
            full: feed.run.steps.full,
            removed: feed.run.steps.removed,
            words: feed.words.map(|words| WordsView::of(words, stands, now)),
            changed: feed.run.changed.map(|changed| changed.told),
        },
    ))
}
