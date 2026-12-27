//! Why nothing was said to a run of the caller's.

use thiserror::Error;

use yw_domain::run::RunKey;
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
}

impl RunWordsRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Over { .. } => "run_over",
            Self::Asks { .. } => "run_asks",
            Self::Others { .. } => "run_words_wait",
            Self::Taken { .. } => "run_words_heard",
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
}
