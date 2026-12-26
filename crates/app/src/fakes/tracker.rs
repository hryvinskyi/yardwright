//! Stand-ins for the outside tracker's writes and boards. The tracker knows the tokens the test
//! names, numbers each repository's issues from 1 in the order it opens them, keeps what it was
//! asked to write, records every call, and answers the next calls as the test scripts; it can
//! lose its answer after it opened an issue, as a timed-out request does, and it can hold the
//! next opening of an issue until the test lets it go, so a test can act while a call is under
//! way. It keeps no clock, so an issue of any age is found by its marker.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use async_lock::Semaphore;

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use yw_domain::member::ExternalLogin;
use yw_domain::settings::Board;
use yw_domain::tracker::{CloseReason, CommentMarker, IssueNumber, RowProjection, TrackerRepo};

use crate::ports::{
    Allowance, BoardCatalog, BoardShape, IssueAt, NewIssue, Read, RefusedReason, Tracker,
    TrackerError,
};
use crate::tracker_token::TrackerToken;

/// A call made to the stand-in, with the token's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackerCall {
    /// An issue was asked to be opened.
    CreateIssue {
        /// The token.
        token: String,
        /// The issue.
        issue: NewIssue,
        /// How long the caller waited.
        deadline: Duration,
    },
    /// An issue was looked for by its marker.
    FindMarkedIssue {
        /// The token.
        token: String,
        /// The repository.
        repo: TrackerRepo,
        /// The marker.
        marker: String,
    },
    /// A board row was asked to be written.
    SetFields {
        /// The token.
        token: String,
        /// The issue.
        issue: IssueAt,
        /// The row.
        row: RowProjection,
    },
    /// A comment was asked to be posted.
    Comment {
        /// The token.
        token: String,
        /// The issue.
        issue: IssueAt,
        /// Its text.
        body: String,
        /// Its marker.
        marker: CommentMarker,
    },
    /// A comment was looked for by its marker.
    FindMarkedComment {
        /// The token.
        token: String,
        /// The issue.
        issue: IssueAt,
        /// The marker.
        marker: CommentMarker,
    },
    /// An issue was asked to be closed.
    Close {
        /// The token.
        token: String,
        /// The issue.
        issue: IssueAt,
        /// How it ended.
        reason: CloseReason,
    },
}

/// How the stand-in answers its next call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scripted {
    /// It fails with this, making nothing.
    Fail(TrackerError),
    /// It opens the issue, then answers [`TrackerError::TimedOut`].
    TimeOutAfterCreating,
}

/// An issue the stand-in opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeIssue {
    /// Where it is.
    pub at: IssueAt,
    /// Its body.
    pub body: String,
    /// The login of the token that opened it.
    pub creator: String,
    /// Its comments, each the login of the token that wrote it and its text, ending with its
    /// marker.
    pub comments: Vec<(String, String)>,
    /// How it was closed, if it was.
    pub closed: Option<CloseReason>,
    /// Its board row, as last written.
    pub row: Option<RowProjection>,
}

#[derive(Debug, Default)]
struct TrackerState {
    logins: Vec<(String, String)>,
    script: VecDeque<Scripted>,
    issues: Vec<FakeIssue>,
    calls: Vec<TrackerCall>,
    gate: Option<Gate>,
}

/// A call held until the test lets it go.
#[derive(Debug, Clone)]
pub struct Gate {
    arrived: Arc<Semaphore>,
    released: Arc<Semaphore>,
}

impl Gate {
    /// A gate no call has reached and that lets none through yet.
    pub(super) fn closed() -> Self {
        Self {
            arrived: Arc::new(Semaphore::new(0)),
            released: Arc::new(Semaphore::new(0)),
        }
    }

    /// Says the call is here, and holds it until it is let go.
    pub(super) async fn pass(&self) {
        self.arrived.add_permits(1);
        self.released.acquire().await.forget();
    }

    /// Waits until the held call has reached the stand-in.
    pub async fn arrived(&self) {
        self.arrived.acquire().await.forget();
    }

    /// Lets the held call go on.
    pub fn release(&self) {
        self.released.add_permits(1);
    }
}

/// The stand-in for the tracker's writes.
#[derive(Debug, Default)]
pub struct FakeTracker {
    state: Mutex<TrackerState>,
}

impl FakeTracker {
    /// Takes `token` as signing in as `login`; any other token is refused.
    pub fn signs_in(&self, token: &str, login: &str) {
        let mut state = self.lock();
        state.logins.retain(|(known, _)| known != token);
        state.logins.push((token.to_owned(), login.to_owned()));
    }

    /// Answers the next call that writes or reads as `answer`; answers queue in the order given.
    pub fn answer_next(&self, answer: Scripted) {
        self.lock().script.push_back(answer);
    }

    /// Holds the next call that opens an issue until the gate answered is released.
    pub fn hold_next_create(&self) -> Gate {
        let gate = Gate::closed();
        self.lock().gate = Some(gate.clone());
        gate
    }

    /// Every call made, in order.
    pub fn calls(&self) -> Vec<TrackerCall> {
        self.lock().calls.clone()
    }

    /// Every issue opened, in order.
    pub fn issues(&self) -> Vec<FakeIssue> {
        self.lock().issues.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, TrackerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records `call`, then the login of `token` and the scripted answer, if any.
    fn begin(
        &self,
        token: &TrackerToken,
        call: TrackerCall,
    ) -> Result<
        (
            std::sync::MutexGuard<'_, TrackerState>,
            String,
            Option<Scripted>,
        ),
        TrackerError,
    > {
        let mut state = self.lock();
        state.calls.push(call);
        let login = state
            .logins
            .iter()
            .find(|(known, _)| known == token.expose())
            .map(|(_, login)| login.clone())
            .ok_or(TrackerError::TokenRefused(RefusedReason::Refused))?;
        let answer = state.script.pop_front();
        if let Some(Scripted::Fail(error)) = answer {
            return Err(error);
        }
        Ok((state, login, answer))
    }

    fn issue_mut<'a>(
        state: &'a mut TrackerState,
        at: &IssueAt,
    ) -> Result<&'a mut FakeIssue, TrackerError> {
        state
            .issues
            .iter_mut()
            .find(|issue| issue.at == *at)
            .ok_or_else(|| TrackerError::Refused {
                reason: "no such issue".to_owned(),
            })
    }
}

/// A write's answer, saying nothing of the allowance.
const fn written<T>(value: T) -> Read<T> {
    Read {
        value,
        allowance: Allowance::UNSAID,
    }
}

fn number(n: usize) -> Result<IssueNumber, TrackerError> {
    u64::try_from(n)
        .ok()
        .and_then(|n| IssueNumber::new(n).ok())
        .ok_or_else(|| TrackerError::Refused {
            reason: "no number is left".to_owned(),
        })
}

#[async_trait]
impl Tracker for FakeTracker {
    async fn create_issue(
        &self,
        token: &TrackerToken,
        issue: &NewIssue,
        deadline: Duration,
    ) -> Result<Read<IssueNumber>, TrackerError> {
        let gate = self.lock().gate.take();
        if let Some(gate) = gate {
            gate.pass().await;
        }
        let call = TrackerCall::CreateIssue {
            token: token.expose().to_owned(),
            issue: issue.clone(),
            deadline,
        };
        let (mut state, login, answer) = self.begin(token, call)?;
        let made = state
            .issues
            .iter()
            .filter(|known| known.at.repo == issue.repo)
            .count();
        let at = IssueAt {
            repo: issue.repo.clone(),
            number: number(made + 1)?,
        };
        state.issues.push(FakeIssue {
            at: at.clone(),
            body: issue.body.clone(),
            creator: login,
            comments: Vec::new(),
            closed: None,
            row: None,
        });
        if answer == Some(Scripted::TimeOutAfterCreating) {
            return Err(TrackerError::TimedOut);
        }
        Ok(written(at.number))
    }

    async fn find_marked_issue(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        marker: &str,
        creator: &ExternalLogin,
        _since: OffsetDateTime,
    ) -> Result<Option<IssueNumber>, TrackerError> {
        let call = TrackerCall::FindMarkedIssue {
            token: token.expose().to_owned(),
            repo: repo.clone(),
            marker: marker.to_owned(),
        };
        let (state, _, _) = self.begin(token, call)?;
        Ok(state
            .issues
            .iter()
            .find(|issue| {
                issue.at.repo == *repo
                    && issue.body.contains(marker)
                    && issue.creator.eq_ignore_ascii_case(creator.as_str())
            })
            .map(|issue| issue.at.number))
    }

    async fn set_fields(
        &self,
        token: &TrackerToken,
        _board: &Board,
        issue: &IssueAt,
        row: &RowProjection,
    ) -> Result<Read<()>, TrackerError> {
        let call = TrackerCall::SetFields {
            token: token.expose().to_owned(),
            issue: issue.clone(),
            row: row.clone(),
        };
        let (mut state, _, _) = self.begin(token, call)?;
        Self::issue_mut(&mut state, issue)?.row = Some(row.clone());
        Ok(written(()))
    }

    async fn comment(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        body: &str,
        marker: &CommentMarker,
    ) -> Result<Read<()>, TrackerError> {
        let call = TrackerCall::Comment {
            token: token.expose().to_owned(),
            issue: issue.clone(),
            body: body.to_owned(),
            marker: marker.clone(),
        };
        let (mut state, login, _) = self.begin(token, call)?;
        Self::issue_mut(&mut state, issue)?
            .comments
            .push((login, format!("{body}\n\n{}", marker.as_str())));
        Ok(written(()))
    }

    async fn find_marked_comment(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        marker: &CommentMarker,
        author: &ExternalLogin,
    ) -> Result<bool, TrackerError> {
        let call = TrackerCall::FindMarkedComment {
            token: token.expose().to_owned(),
            issue: issue.clone(),
            marker: marker.clone(),
        };
        let (mut state, _, _) = self.begin(token, call)?;
        Ok(Self::issue_mut(&mut state, issue)?
            .comments
            .iter()
            .any(|(login, text)| {
                login.eq_ignore_ascii_case(author.as_str()) && text.ends_with(marker.as_str())
            }))
    }

    async fn close(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        reason: CloseReason,
    ) -> Result<Read<()>, TrackerError> {
        let call = TrackerCall::Close {
            token: token.expose().to_owned(),
            issue: issue.clone(),
            reason,
        };
        let (mut state, _, _) = self.begin(token, call)?;
        let closed = Self::issue_mut(&mut state, issue)?;
        closed.closed = closed.closed.or(Some(reason));
        Ok(written(()))
    }
}

/// The stand-in for the tracker's boards: it answers the shape the test gives it, or the failure,
/// for any token, and that any token reads every repository.
#[derive(Debug)]
pub struct FakeBoardCatalog {
    answer: Mutex<Result<BoardShape, TrackerError>>,
    asked: Mutex<Vec<Board>>,
}

impl Default for FakeBoardCatalog {
    fn default() -> Self {
        Self {
            answer: Mutex::new(Ok(BoardShape { fields: Vec::new() })),
            asked: Mutex::new(Vec::new()),
        }
    }
}

impl FakeBoardCatalog {
    /// From now on every board has `shape`.
    pub fn shows(&self, shape: BoardShape) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = Ok(shape);
    }

    /// From now on every ask fails with `error`.
    pub fn fails(&self, error: TrackerError) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = Err(error);
    }

    /// Every board asked about, in order.
    pub fn asked(&self) -> Vec<Board> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl BoardCatalog for FakeBoardCatalog {
    async fn board(
        &self,
        _token: &TrackerToken,
        board: &Board,
    ) -> Result<BoardShape, TrackerError> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(board.clone());
        self.answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    async fn can_read(
        &self,
        _token: &TrackerToken,
        _repo: &TrackerRepo,
    ) -> Result<bool, TrackerError> {
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
