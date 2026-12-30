//! Why nothing was said to a run of the caller's.

use thiserror::Error;

use yw_domain::run::RunKey;
use yw_domain::run::sessions::SessionNumber;
use yw_domain::run::turns::RunTurns;
use yw_domain::run::wishes::WishRefused;
use yw_domain::run::words::WordsRefused;

/// Why nothing was said to a run of the caller's.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RunWordsRefused {
    /// The run is over.
    #[error("run {run} is over, so its agent will not hear this")]
    Over {
        /// The run.
        run: RunKey,
    },
    /// Its agent waits for an answer.
    #[error("the agent of run {run} waits for an answer to its questions; answer them instead")]
    Asks {
        /// The run.
        run: RunKey,
    },
    /// Others wait to be heard.
    #[error(
        "run {run} has not heard what you said before; change or take that back, or wait until it is heard"
    )]
    Others {
        /// The run.
        run: RunKey,
    },
    /// The run has what was to be changed or taken back.
    #[error(
        "run {run} has heard that already, so it cannot be changed; say something more instead"
    )]
    Taken {
        /// The run.
        run: RunKey,
    },
    /// The run's machine does not say that it can do what is asked for with the words.
    #[error(
        "the yw that works on run {run} has not said that it can do what you ask for with this, such as a new session, another agent, a review or going back; wait until its agent works, update yw on the run's machine, or say it without that"
    )]
    NotUnderstood {
        /// The run.
        run: RunKey,
    },
    /// A review is asked for, and the run has no pull request that waits for its person.
    #[error(
        "no pull request of run {run} waits for you now, so nobody reviews it yet; ask for the review once it waits for you"
    )]
    NotWaiting {
        /// The run.
        run: RunKey,
    },
    /// A new session is asked for, and the run can have no more of them.
    #[error(
        "run {run} has had {} sessions, the most a run has; say it without asking for a new one",
        SessionNumber::MAX
    )]
    TooManySessions {
        /// The run.
        run: RunKey,
    },
    /// The run is to go back to a turn or a return that is not among the last ones its machine told of.
    #[error(
        "run {run} can go back only to one of its last {} turns or returns, and what you name is none of them; choose another place, or say it without going back",
        RunTurns::MAX
    )]
    TurnUnknown {
        /// The run.
        run: RunKey,
    },
    /// The files are to go back too, and they are from another state of the base than the branch is on.
    #[error(
        "work of others came into the branch of run {run} since then, or its base was written anew, and taking the files back would undo that; go back without the files"
    )]
    FilesMoved {
        /// The run.
        run: RunKey,
    },
}

impl RunWordsRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Over { .. } => "run_over",
            Self::Asks { .. } => "run_asks",
            Self::Others { .. } => "run_words_wait",
            Self::Taken { .. } => "run_words_heard",
            Self::NotUnderstood { .. } => "run_words_not_understood",
            Self::NotWaiting { .. } => "run_not_waiting",
            Self::TooManySessions { .. } => "too_many_sessions",
            Self::TurnUnknown { .. } => "run_turn_unknown",
            Self::FilesMoved { .. } => "run_files_moved",
        }
    }

    /// Why nothing was said to `run`.
    pub(crate) const fn of(refused: WordsRefused, run: RunKey) -> Self {
        match refused {
            WordsRefused::Over => Self::Over { run },
            WordsRefused::Asks => Self::Asks { run },
            WordsRefused::Others => Self::Others { run },
            WordsRefused::Taken => Self::Taken { run },
        }
    }

    /// Why `run` is not asked for what somebody wanted of it together with their words.
    pub(crate) const fn of_wish(refused: WishRefused, run: RunKey) -> Self {
        match refused {
            WishRefused::NotUnderstood => Self::NotUnderstood { run },
            WishRefused::NotWaiting => Self::NotWaiting { run },
            WishRefused::TooManySessions => Self::TooManySessions { run },
            WishRefused::TurnUnknown => Self::TurnUnknown { run },
            WishRefused::FilesMoved => Self::FilesMoved { run },
        }
    }
}
