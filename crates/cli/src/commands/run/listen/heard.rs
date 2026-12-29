//! What a listener remembers, for as long as it listens, of what reached it under a seal. The seal
//! alone does not keep whoever carries an ask from giving it once more, when the file is another.

use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use yw_client::sealing::AskNumber;
use yw_domain::item::SendingKey;

/// How many answers are kept to be given again. The server holds no more asks of a member at a time.
const ANSWERS: usize = 16;

/// How long nothing more is told of what does not open. Everybody with the member's token can send
/// such asks, and as many as they like.
const QUIET: Duration = Duration::from_secs(60);

/// The asks that were answered, the changes that are not to be made any more, and when it was last told
/// that an ask did not open.
#[derive(Default)]
pub(super) struct Heard {
    numbers: BTreeSet<AskNumber>,
    /// What was answered to the last of them, the newest at the end.
    answers: VecDeque<(AskNumber, Vec<u8>)>,
    /// The changes that a page waits for no more.
    given_up: BTreeSet<SendingKey>,
    told: Option<Instant>,
}

/// What became of an ask before.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Before<'h> {
    /// It is a new one.
    Never,
    /// This was answered to it.
    Answered(&'h [u8]),
    /// It was answered, so long ago that the answer is not known any more.
    Forgotten,
}

impl Heard {
    /// What became of the ask `number`.
    pub fn before(&self, number: &AskNumber) -> Before<'_> {
        if !self.numbers.contains(number) {
            return Before::Never;
        }
        let answer = self.answers.iter().find(|(kept, _)| kept == number);
        answer.map_or(Before::Forgotten, |(_, body)| Before::Answered(body))
    }

    /// Remembers that `body` is answered to the ask `number`.
    pub fn keep(&mut self, number: AskNumber, body: Vec<u8>) {
        self.numbers.insert(number);
        self.answers.push_back((number, body));
        if self.answers.len() > ANSWERS {
            self.answers.pop_front();
        }
    }

    /// Remembers that a page waits no more for the change `key`.
    pub fn give_up(&mut self, key: SendingKey) {
        self.given_up.insert(key);
    }

    /// Whether a page waits no more for the change `key`.
    pub fn is_given_up(&self, key: &SendingKey) -> bool {
        self.given_up.contains(key)
    }

    /// Whether an ask that did not open is to be told of `now`, which then counts as done.
    pub fn is_to_tell(&mut self, now: Instant) -> bool {
        let is_quiet = self
            .told
            .is_some_and(|told| now.saturating_duration_since(told) < QUIET);
        if !is_quiet {
            self.told = Some(now);
        }
        !is_quiet
    }
}

#[cfg(test)]
#[path = "heard_tests.rs"]
mod tests;
