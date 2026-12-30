//! The sessions of a run: the talks its own agent has over the work, one after another in one tree,
//! as the run's machine tells them to the member who runs it.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::agents::{ProfileName, RunAgent};
use super::spending::Amount;
use super::turns::RunTurns;
use super::wishes::WishKinds;
use crate::item::SendingKey;

/// The number of a session in its run: 1 for the first, and one more for each that began after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct SessionNumber(u32);

/// Why a number is not that of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a session's number is 1 to {}", SessionNumber::MAX)]
pub struct SessionNumberError;

impl SessionNumber {
    /// The number of the session a run begins with.
    pub const FIRST: Self = Self(1);

    /// The highest number, and so the most sessions of one run: every report names them all.
    pub const MAX: u32 = 100;

    /// The number `number`.
    ///
    /// # Errors
    /// [`SessionNumberError`] for 0 and for one above [`Self::MAX`].
    pub const fn new(number: u32) -> Result<Self, SessionNumberError> {
        if number == 0 || number > Self::MAX {
            return Err(SessionNumberError);
        }
        Ok(Self(number))
    }

    /// The number itself.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for SessionNumber {
    type Error = SessionNumberError;

    fn try_from(number: u32) -> Result<Self, Self::Error> {
        Self::new(number)
    }
}

impl From<SessionNumber> for u32 {
    fn from(number: SessionNumber) -> Self {
        number.0
    }
}

/// How much of what its model can hold a session takes, in tokens, as the agent's program tells it.
/// The program may tell of more than the window holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ContextFields", into = "ContextFields")]
pub struct SessionContext {
    used: Amount,
    window: Amount,
}

/// Why two amounts are no context of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the window of a session's context is not 0")]
pub struct SessionContextError;

impl SessionContext {
    /// The context that takes `used` of `window`.
    ///
    /// # Errors
    /// [`SessionContextError`] for a window that holds nothing.
    pub fn new(used: Amount, window: Amount) -> Result<Self, SessionContextError> {
        if u64::from(window) == 0 {
            return Err(SessionContextError);
        }
        Ok(Self { used, window })
    }

    /// How much is taken.
    pub const fn used(self) -> Amount {
        self.used
    }

    /// How much the model holds.
    pub const fn window(self) -> Amount {
        self.window
    }
}

/// A context as it travels.
#[derive(Serialize, Deserialize)]
struct ContextFields {
    used: Amount,
    window: Amount,
}

impl TryFrom<ContextFields> for SessionContext {
    type Error = SessionContextError;

    fn try_from(fields: ContextFields) -> Result<Self, Self::Error> {
        Self::new(fields.used, fields.window)
    }
}

impl From<SessionContext> for ContextFields {
    fn from(context: SessionContext) -> Self {
        Self {
            used: context.used,
            window: context.window,
        }
    }
}

/// One session of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSession {
    /// Its number.
    pub number: SessionNumber,
    /// The profile its agent was chosen by; `None` for the usual agent of the machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<ProfileName>,
    /// Its agent.
    #[serde(flatten)]
    pub agent: RunAgent,
    /// When it began.
    #[serde(with = "time::serde::rfc3339")]
    pub began_at: OffsetDateTime,
    /// How large it is; `None` when the agent's program does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<SessionContext>,
    /// How many times the agent's program shortened it by itself. The program can tell that and not
    /// how large the session is.
    #[serde(default, skip_serializing_if = "is_never")]
    pub shortened: u32,
}

impl RunSession {
    /// One that begins `at` this moment, of which its agent's program told nothing yet.
    const fn begun(
        number: SessionNumber,
        agents: Option<ProfileName>,
        agent: RunAgent,
        at: OffsetDateTime,
    ) -> Self {
        Self {
            number,
            agents,
            agent,
            began_at: at,
            context: None,
            shortened: 0,
        }
    }
}

const fn is_never(times: &u32) -> bool {
    *times == 0
}

/// Words said to a run that its machine saw and did not take. They go on waiting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutOff {
    /// The key of their sending.
    pub key: SendingKey,
    /// Why it did not take them.
    pub why: WhyPutOff,
}

/// Why a machine does not take words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyPutOff {
    /// It names no profile that the words choose.
    NoAgents,
    /// It names the profile, and the agent's program cannot work there.
    NotReady,
    /// The run has as many sessions as it can have.
    TooManySessions,
    /// A review is asked for, and the run has work beside what its pull request shows, which the run has
    /// to bring together first.
    BranchesApart,
    /// The files are to go back, and one that git does not keep lies where one of them goes.
    FileInTheWay,
    /// The files are to go back, and a submodule was at another commit there: git does not move its files.
    SubmoduleMoved,
    /// The files are to go back, and the commit that held them is no longer there.
    CommitGone,
    /// The files are to go back, and work of others came into the branch since, which would be undone.
    OthersCameIn,
    /// A reason not known here, which a newer yw may tell.
    #[serde(other)]
    Other,
}

/// The sessions of a run: one at least, numbered from 1 with none missing, which of them the run works
/// in, the turns of its agents, and what its machine does with words that ask for something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SessionsFields", into = "SessionsFields")]
pub struct RunSessions {
    current: SessionNumber,
    list: Vec<RunSession>,
    takes: WishKinds,
    put_off: Option<PutOff>,
    turns: RunTurns,
}

/// Why a list is not the sessions of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "a run has 1 to {} sessions, numbered from 1 with none missing, and the current one is among them",
    SessionNumber::MAX
)]
pub struct RunSessionsError;

impl RunSessions {
    /// The sessions of a run that works in the one numbered `current`.
    ///
    /// # Errors
    /// [`RunSessionsError`] for an empty list, one that does not count from 1 with none missing, and
    /// a current session that is not in it.
    pub fn new(current: SessionNumber, list: Vec<RunSession>) -> Result<Self, RunSessionsError> {
        let is_counted = list
            .iter()
            .map(|session| session.number.get())
            .eq((1..).take(list.len()));
        let has_current = list.iter().any(|session| session.number == current);
        if is_counted && has_current {
            Ok(Self {
                current,
                list,
                takes: WishKinds::default(),
                put_off: None,
                turns: RunTurns::default(),
            })
        } else {
            Err(RunSessionsError)
        }
    }

    /// Those of a run whose first session begins `at` this moment, with the `agent` that the profile
    /// `agents` names.
    pub fn begun(agents: Option<ProfileName>, agent: RunAgent, at: OffsetDateTime) -> Self {
        let number = SessionNumber::FIRST;
        Self {
            current: number,
            list: vec![RunSession::begun(number, agents, agent, at)],
            takes: WishKinds::default(),
            put_off: None,
            turns: RunTurns::default(),
        }
    }

    /// Has the run go on in a new session, which begins `at` this moment with the `agent` that the
    /// profile `agents` names. The ones before stay as they are.
    ///
    /// # Errors
    /// [`SessionNumberError`] for a run that can have no more of them, whose sessions stay as they are.
    pub fn begin_next(
        &mut self,
        agents: Option<ProfileName>,
        agent: RunAgent,
        at: OffsetDateTime,
    ) -> Result<(), SessionNumberError> {
        let last = self.list.last().map_or(0, |session| session.number.get());
        let number = SessionNumber::new(last + 1)?;
        self.list.push(RunSession::begun(number, agents, agent, at));
        self.current = number;
        Ok(())
    }

    /// Has the `agent` that the profile `agents` names lead the session the run works in from now on: the
    /// conversation is the same, and so is how large it is.
    pub fn led_by(&mut self, agents: Option<ProfileName>, agent: RunAgent) {
        let mut sessions = self.list.iter_mut();
        if let Some(session) = sessions.find(|session| session.number == self.current) {
            session.agents = agents;
            session.agent = agent;
        }
    }

    /// These, on a machine that can do the wishes `takes` names.
    #[must_use]
    pub fn taking(self, takes: WishKinds) -> Self {
        Self { takes, ..self }
    }

    /// These, with the words that the machine put off, or none.
    #[must_use]
    pub fn putting_off(self, put_off: Option<PutOff>) -> Self {
        Self { put_off, ..self }
    }

    /// These, with the `turns` that the agents of the run ended and the returns between them.
    #[must_use]
    pub fn with_turns(self, turns: RunTurns) -> Self {
        Self { turns, ..self }
    }

    /// Takes over what a command of the agent's program told at its end of the session the run works
    /// in: how large it is, and how many times it was shortened meanwhile. One of no told size is as
    /// large as before, unless it was shortened: then nobody knows how large it is.
    pub fn measure(&mut self, context: Option<SessionContext>, shortened: u32) {
        let mut sessions = self.list.iter_mut();
        if let Some(session) = sessions.find(|session| session.number == self.current) {
            if context.is_some() || shortened > 0 {
                session.context = context;
            }
            session.shortened = session.shortened.saturating_add(shortened);
        }
    }

    /// Whether these say more than `before` to who reads them, beside how large a session is: that
    /// changes with each turn of its agent.
    pub fn are_news_after(&self, before: &Self) -> bool {
        self.without_sizes() != before.without_sizes()
    }

    fn without_sizes(&self) -> Self {
        let mut bare = self.clone();
        for session in &mut bare.list {
            session.context = None;
            session.shortened = 0;
        }
        bare
    }

    /// The number of the session the run works in.
    pub const fn current(&self) -> SessionNumber {
        self.current
    }

    /// Every session, the first one first.
    pub fn all(&self) -> &[RunSession] {
        &self.list
    }

    /// Whether one of them has this number.
    pub fn has(&self, number: SessionNumber) -> bool {
        self.list.iter().any(|session| session.number == number)
    }

    /// Whether the run can have no more of them.
    pub fn are_full(&self) -> bool {
        let last = self.list.last();
        last.is_some_and(|session| session.number.get() == SessionNumber::MAX)
    }

    /// The wishes that the run's machine can do.
    pub const fn takes(&self) -> &WishKinds {
        &self.takes
    }

    /// The words that the machine saw and did not take.
    pub const fn put_off(&self) -> Option<&PutOff> {
        self.put_off.as_ref()
    }

    /// The last turns of the run's agents and the last returns; none from a machine that tells of none.
    pub const fn turns(&self) -> &RunTurns {
        &self.turns
    }
}

/// The sessions as they travel.
#[derive(Serialize, Deserialize)]
struct SessionsFields {
    current: SessionNumber,
    list: Vec<RunSession>,
    #[serde(default, skip_serializing_if = "WishKinds::is_empty")]
    takes: WishKinds,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    put_off: Option<PutOff>,
    #[serde(flatten)]
    turns: RunTurns,
}

impl TryFrom<SessionsFields> for RunSessions {
    type Error = RunSessionsError;

    fn try_from(fields: SessionsFields) -> Result<Self, Self::Error> {
        let sessions = Self::new(fields.current, fields.list)?;
        Ok(sessions
            .taking(fields.takes)
            .putting_off(fields.put_off)
            .with_turns(fields.turns))
    }
}

impl From<RunSessions> for SessionsFields {
    fn from(sessions: RunSessions) -> Self {
        Self {
            current: sessions.current,
            list: sessions.list,
            takes: sessions.takes,
            put_off: sessions.put_off,
            turns: sessions.turns,
        }
    }
}
