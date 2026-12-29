//! What a member says to the agent of a run of theirs.

use yw_domain::item::SendingKey;
use yw_domain::run::wishes::WordsWish;
use yw_domain::run::words::{PictureKeys, RunWords};

/// Words for the agent of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRunWords {
    /// The key of this sending. A run knows by it what it heard, so no other words ever go under it.
    pub key: SendingKey,
    /// The words.
    pub text: RunWords,
    /// The words that wait and that these take the place of.
    pub instead_of: Option<SendingKey>,
    /// The pictures that go with them, sent before; `None` leaves those of the words they take the
    /// place of.
    pub pictures: Option<PictureKeys>,
    /// What is asked for together with them, or nothing; `None` leaves what was asked for with the
    /// words they take the place of.
    pub wish: Option<Option<WordsWish>>,
}
