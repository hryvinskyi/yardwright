//! What a member says to a run of theirs while it is under way, kept until the process at the run's
//! work has written it down. One is kept at a time.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use super::RunState;
use crate::item::SendingKey;
use crate::text::string_value;

/// What a member says: 1 to 8000 characters after trimming, with no control characters but line
/// breaks and tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunWords(String);

/// Why a text is nothing a member says to a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "what is said to a run is 1 to 8000 characters, with no control characters but line breaks and tabs"
)]
pub struct RunWordsError;

impl RunWords {
    /// The most characters.
    pub const MAX_CHARS: usize = 8000;

    /// Parses what is said, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`RunWordsError`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, RunWordsError> {
        let text = text.trim();
        if !text.is_empty()
            && text.chars().count() <= Self::MAX_CHARS
            && !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        {
            Ok(Self(text.to_owned()))
        } else {
            Err(RunWordsError)
        }
    }
}

string_value!(RunWords, RunWordsError);

/// Words said to a run, under the key of their sending: the run knows by it what it heard already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaidToRun {
    /// The key.
    pub key: SendingKey,
    /// The words.
    pub text: RunWords,
}

/// How far words said to a run have come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordsStand {
    /// They wait for the process at the run's work to ask, which it does between two pieces of work.
    Waiting,
    /// It asked for them then, and has not said that they are written down.
    Asked(OffsetDateTime),
    /// The run wrote them down then. They are kept on, so that the same sending again is known.
    Heard(OffsetDateTime),
}

/// The last words a member said to a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptWords {
    /// The words.
    pub said: SaidToRun,
    /// When they were said.
    pub said_at: OffsetDateTime,
    /// How far they have come.
    pub stand: WordsStand,
}

/// How long the process that asked for the words of a run at rest has to write them down and report
/// that the run works again.
const TAKING_UP: Duration = Duration::minutes(1);

impl KeptWords {
    /// Whether the run has not written them down.
    pub const fn wait(&self) -> bool {
        !matches!(self.stand, WordsStand::Heard(_))
    }

    /// Whether they are still their member's to change and to take back at `now`, while the run
    /// stands at `state`. What the process at the run's work asked for is the run's from then on.
    /// Where nobody works on the run, a process that asked a while ago did not get as far as writing
    /// it down.
    pub fn are_free(&self, state: RunState, now: OffsetDateTime) -> bool {
        match self.stand {
            WordsStand::Waiting => true,
            WordsStand::Heard(_) => false,
            WordsStand::Asked(at) => {
                state.is_over() || (state == RunState::WaitingForPerson && now - at >= TAKING_UP)
            }
        }
    }
}

/// Why words are not kept for a run, or not taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordsRefused {
    /// The run is over: nobody will hear them.
    Over,
    /// Its agent waits for an answer to its questions, which is what to give it.
    Asks,
    /// Others wait to be heard.
    Others,
    /// Those they were to replace, or that were to be taken back, are the run's already.
    Taken,
}

/// Whether `said` is kept at `now` for a run that stands at `state` and has `kept`. It takes the
/// place of the words `instead_of` names, when those still wait. The same sending again finds what
/// the first one left: `false`, as there is nothing more to keep.
///
/// # Errors
/// [`WordsRefused`] with what is in the way.
pub fn decide_words(
    state: RunState,
    kept: Option<&KeptWords>,
    said: &SaidToRun,
    instead_of: Option<&SendingKey>,
    now: OffsetDateTime,
) -> Result<bool, WordsRefused> {
    if kept.is_some_and(|kept| kept.said.key == said.key) {
        return Ok(false);
    }
    if state.is_over() {
        return Err(WordsRefused::Over);
    }
    if state == RunState::WaitingForAnswer {
        return Err(WordsRefused::Asks);
    }
    let Some(kept) = kept else {
        return Ok(true);
    };
    if instead_of == Some(&kept.said.key) {
        if kept.are_free(state, now) {
            Ok(true)
        } else {
            Err(WordsRefused::Taken)
        }
    } else if kept.wait() {
        Err(WordsRefused::Others)
    } else {
        Ok(true)
    }
}

/// Whether there is anything to delete at `now` when their member takes back the words under `key`,
/// said to a run that stands at `state` and has `kept`: `false` when nothing waits under it any more.
///
/// # Errors
/// [`WordsRefused::Taken`] when the run has them.
pub fn decide_taking_back(
    state: RunState,
    kept: Option<&KeptWords>,
    key: &SendingKey,
    now: OffsetDateTime,
) -> Result<bool, WordsRefused> {
    match kept.filter(|kept| kept.said.key == *key) {
        None => Ok(false),
        Some(kept) if kept.are_free(state, now) => Ok(true),
        Some(_) => Err(WordsRefused::Taken),
    }
}
