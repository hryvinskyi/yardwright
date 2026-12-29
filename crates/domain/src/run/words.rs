//! What a member says to a run of theirs while it is under way, kept until the process at the run's
//! work has written it down. One is kept at a time.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use super::RunState;
use super::wishes::{TakesWithWords, WordsWish};
use crate::item::{FileKind, FileName, SendingKey};
use crate::text::{string_value, written};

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
        written(text, Self::MAX_CHARS)
            .map(|text| Self(text.to_owned()))
            .ok_or(RunWordsError)
    }
}

string_value!(RunWords, RunWordsError);

/// A picture a member adds to what they say to a run, without its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordPicture {
    /// The key of its sending, which names it in its run.
    pub key: SendingKey,
    /// What it is called.
    pub name: FileName,
    /// What it holds.
    pub kind: FileKind,
    /// How many bytes it holds.
    pub size: u64,
}

/// The pictures that words said to a run are to go with, by their keys, in the order they are named: at
/// most [`WordPictures::MOST`], each of them once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureKeys(Vec<SendingKey>);

impl PictureKeys {
    /// The pictures under these keys.
    ///
    /// # Errors
    /// [`WordPicturesError`] for a list too long and for one that names a picture twice.
    pub fn new(keys: Vec<SendingKey>) -> Result<Self, WordPicturesError> {
        let once: BTreeSet<&SendingKey> = keys.iter().collect();
        if keys.len() > WordPictures::MOST || once.len() != keys.len() {
            return Err(WordPicturesError);
        }
        Ok(Self(keys))
    }

    /// Every key.
    pub fn all(&self) -> &[SendingKey] {
        &self.0
    }
}

/// The pictures that go with words said to a run, in the order they were added: at most
/// [`Self::MOST`], each of them once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<WordPicture>", into = "Vec<WordPicture>")]
pub struct WordPictures(Vec<WordPicture>);

/// Why a list is not the pictures of words said to a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "what is said to a run takes up to {} pictures, each of them once, and no other files",
    WordPictures::MOST
)]
pub struct WordPicturesError;

impl WordPictures {
    /// The most pictures that go with the words of one sending.
    pub const MOST: usize = 10;
    /// The most pictures one run has, those that no words name yet among them.
    pub const MOST_OF_RUN: usize = 50;

    /// The pictures of words.
    ///
    /// # Errors
    /// [`WordPicturesError`] for a list too long, one that names a picture twice, and one with a file
    /// that is no picture.
    pub fn new(pictures: Vec<WordPicture>) -> Result<Self, WordPicturesError> {
        PictureKeys::new(pictures.iter().map(|picture| picture.key.clone()).collect())?;
        if pictures.iter().all(|picture| picture.kind.is_picture()) {
            Ok(Self(pictures))
        } else {
            Err(WordPicturesError)
        }
    }

    /// Every picture, the one added first first.
    pub fn all(&self) -> &[WordPicture] {
        &self.0
    }

    /// Whether the words go without any.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How much text tells of them, in bytes.
    pub(super) fn held(&self) -> usize {
        let told = |picture: &WordPicture| picture.key.as_str().len() + picture.name.as_str().len();
        self.0.iter().map(told).sum()
    }
}

impl TryFrom<Vec<WordPicture>> for WordPictures {
    type Error = WordPicturesError;

    fn try_from(pictures: Vec<WordPicture>) -> Result<Self, Self::Error> {
        Self::new(pictures)
    }
}

impl From<WordPictures> for Vec<WordPicture> {
    fn from(pictures: WordPictures) -> Self {
        pictures.0
    }
}

/// Words said to a run, under the key of their sending: the run knows by it what it heard already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaidToRun {
    /// The key.
    pub key: SendingKey,
    /// The words.
    pub text: RunWords,
    /// The pictures that go with them.
    #[serde(default, skip_serializing_if = "WordPictures::is_empty")]
    pub pictures: WordPictures,
    /// What is asked for together with them; `None` when the agent goes on as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wish: Option<WordsWish>,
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
    /// When a `yw` that does not take everything that goes with them came for them; `None` when none
    /// did, and when one that takes it all came since.
    pub too_old_came_at: Option<OffsetDateTime>,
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

/// Whether what is said under `key` is kept at `now` for a run that stands at `state` and has `kept`.
/// It takes the place of the words `instead_of` names, when those still wait. The same sending again
/// finds what the first one left: `false`, as there is nothing more to keep.
///
/// # Errors
/// [`WordsRefused`] with what is in the way.
pub fn decide_words(
    state: RunState,
    kept: Option<&KeptWords>,
    key: &SendingKey,
    instead_of: Option<&SendingKey>,
    now: OffsetDateTime,
) -> Result<bool, WordsRefused> {
    if kept.is_some_and(|kept| kept.said.key == *key) {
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

/// Whether words may name a picture of their run that the words under `named_by` name already, or
/// none. A picture goes over to the words that are kept in place of those under `replaced`; one that
/// other words name belongs to what the agent heard with it.
pub fn may_name_picture(named_by: Option<&SendingKey>, replaced: Option<&SendingKey>) -> bool {
    named_by.is_none() || named_by == replaced
}

/// What a `yw` that comes for words is answered, and what is noted of its coming.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordsAnswer {
    /// Whether it is given the words.
    pub are_given: bool,
    /// What [`KeptWords::too_old_came_at`] is from then on.
    pub too_old_came_at: Option<OffsetDateTime>,
}

/// What a `yw` that comes at `now` for words that wait, and `takes` so much with them, is answered.
/// One that does not take the pictures or the wish that go with these would drop them without a word,
/// so the words are kept from it, and it is noted when the first such `yw` came.
///
/// Any `yw` of the member's that asks counts, not only the one at the run's work: an old one that
/// looks at the words from another machine leaves the note until the run's own asks again.
pub fn decide_giving(
    words: &KeptWords,
    takes: &TakesWithWords,
    now: OffsetDateTime,
) -> WordsAnswer {
    let are_given = takes.takes_all_of(&words.said);
    WordsAnswer {
        are_given,
        too_old_came_at: (!are_given).then(|| words.too_old_came_at.unwrap_or(now)),
    }
}
