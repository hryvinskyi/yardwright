//! Signing a browser in by a link sent to a member's mail address: how long the link works, how often one
//! mailbox is written to, and for how long a person who proved who they are counts as just signed in.

use time::{Duration, OffsetDateTime};

/// How long a link from a mail signs in.
pub const LINK_LIFETIME: Duration = Duration::minutes(15);

/// How long after they proved who they are a person may decide how their browsers are signed in.
pub const RECENT_FOR: Duration = Duration::minutes(15);

/// The least time between two letters to one mailbox.
const APART: Duration = Duration::minutes(1);
/// How many letters within [`COUNTED_FOR`] go out no further apart than [`APART`].
const FREELY: usize = 5;
/// The time over which the letters to one mailbox are counted.
const COUNTED_FOR: Duration = Duration::hours(1);

/// Whether a person who proved who they are at `proved_at` is still just signed in at `now`.
pub fn is_recent(proved_at: OffsetDateTime, now: OffsetDateTime) -> bool {
    now - proved_at < RECENT_FOR
}

/// How long after each time that the mail server could not take a letter with a link it is tried again.
pub const LETTER_AGAIN_AFTER: [Duration; 2] = [Duration::seconds(5), Duration::seconds(25)];

/// The letters that went to one mailbox lately. Anybody can ask for one, so there are bounds; yet nobody
/// can keep the owner out by asking: once the letters of an hour are spent, the next one goes as soon as
/// no link in the mailbox works.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailPace {
    sent: Vec<OffsetDateTime>,
}

impl MailPace {
    /// Whether another letter may go to the mailbox at `now`. `has_link` says whether a link that went there
    /// still works.
    pub fn allows(&self, now: OffsetDateTime, has_link: bool) -> bool {
        let is_spent = self.counted(now) >= FREELY;
        let is_apart = self.sent.last().is_none_or(|last| now - *last >= APART);
        is_apart && !(is_spent && has_link)
    }

    /// Counts a letter that goes at `now`.
    pub fn count(&mut self, now: OffsetDateTime) {
        self.sent.retain(|sent| is_counted(*sent, now));
        self.sent.push(now);
    }

    /// Whether no letter is counted any more at `now`.
    pub fn is_over(&self, now: OffsetDateTime) -> bool {
        self.counted(now) == 0
    }

    fn counted(&self, now: OffsetDateTime) -> usize {
        self.sent
            .iter()
            .filter(|sent| is_counted(**sent, now))
            .count()
    }
}

fn is_counted(sent: OffsetDateTime, now: OffsetDateTime) -> bool {
    now - sent < COUNTED_FOR
}

#[cfg(test)]
#[path = "sign_in_tests.rs"]
mod tests;
