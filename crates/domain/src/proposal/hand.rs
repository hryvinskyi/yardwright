//! Which process leads a publication, so that no two of them do.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use super::{Proposal, ProposalRefused, ProposalState};
use crate::ids::{MemberId, ProposalId};
use crate::session::HostName;
use crate::text::{is_slug, string_value};

/// What a process that publishes calls itself: 1 to 64 lowercase letters, digits or dashes. It makes it up
/// once and says it in every call, so that a call whose answer was lost can be made again, and only whoever
/// knows it speaks for the publication.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Hand(String);

/// The text is no such name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a process that publishes calls itself by 1 to 64 lowercase letters, digits or dashes")]
pub struct NotAHand;

impl Hand {
    /// Parses a name.
    ///
    /// # Errors
    /// [`NotAHand`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, NotAHand> {
        is_slug(text, 64, &['-'])
            .then(|| Self(text.to_owned()))
            .ok_or(NotAHand)
    }
}

string_value!(Hand, NotAHand);

/// The process that leads a publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandHeld {
    /// What it calls itself.
    pub hand: Hand,
    /// Whose it is.
    pub by: MemberId,
    /// On which machine it runs.
    pub host: HostName,
    /// Since when it leads.
    pub since: OffsetDateTime,
    /// When it was heard of last.
    pub seen_at: OffsetDateTime,
}

impl HandHeld {
    /// How long a process may be silent before another one may go on with what it led.
    pub const SILENT_FOR: Duration = Duration::minutes(2);

    /// Whether it still works, as far as is known.
    pub fn is_live(&self, now: OffsetDateTime) -> bool {
        now - self.seen_at < Self::SILENT_FOR
    }
}

/// A publication that keeps everything else from its recipient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    /// Of which proposal.
    pub proposal: ProposalId,
    /// Who leads it; `None` when nobody does and its end is not known.
    pub led_by: Option<Leader>,
}

/// Who leads a publication, as others are told of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leader {
    /// The member.
    pub member: MemberId,
    /// The machine.
    pub host: HostName,
    /// Since when.
    pub since: OffsetDateTime,
}

impl Proposal {
    /// What of it keeps other candidates from its recipient: a process that leads its publication, or a
    /// request whose end is not known.
    pub fn running(&self, now: OffsetDateTime) -> Option<Running> {
        let is_begun = match self.state {
            ProposalState::Waiting | ProposalState::Closed(_) => return None,
            ProposalState::Approved { .. } => false,
            ProposalState::Publishing { .. } => true,
        };
        let live = self.hand.as_ref().filter(|held| held.is_live(now));
        let led_by = live.map(|held| Leader {
            member: held.by,
            host: held.host.clone(),
            since: held.since,
        });
        (is_begun || led_by.is_some()).then_some(Running {
            proposal: self.id,
            led_by,
        })
    }

    /// Whether a process leads its publication now.
    pub fn is_led(&self, now: OffsetDateTime) -> bool {
        self.running(now).is_some_and(|one| one.led_by.is_some())
    }

    /// Lets the process go that ends by itself. Another one that took its place stays.
    pub fn let_go(&mut self, hand: &Hand, by: MemberId) {
        if self.led_by(hand, by).is_ok() {
            self.hand = None;
        }
    }

    /// Takes the publication from a process of `member`, who is no member any more. A program that it started
    /// may still work, so that the time of its request stays.
    pub fn let_go_of_member(&mut self, member: MemberId) {
        if self.hand.as_ref().is_some_and(|held| held.by == member) {
            self.hand = None;
        }
    }

    /// The process of `by` that calls itself `hand`, when it is the one that leads. A silent one leads until
    /// another took its place.
    pub(super) fn led_by(
        &mut self,
        hand: &Hand,
        by: MemberId,
    ) -> Result<&mut HandHeld, ProposalRefused> {
        let held = self.hand.as_mut();
        held.filter(|held| held.hand == *hand && held.by == by)
            .ok_or(ProposalRefused::HandLost)
    }
}
