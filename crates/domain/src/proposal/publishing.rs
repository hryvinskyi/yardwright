//! The publication of an approved proposal: who may lead it, when the program may be asked, and what is
//! recorded of it.

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use super::{
    ActingMember, Closing, Hand, HandHeld, Proposal, ProposalEnd, ProposalRefused, ProposalState,
    ProposalWords, PublicationFault, Rights, Running, WayDigest, WhatItIsCalled, seconds_left,
};
use crate::commit::CommitSha;
use crate::ids::MemberId;
use crate::session::HostName;

/// How long one call of a program that publishes may take.
pub const LONGEST_CALL: Duration = Duration::minutes(5);

/// How long nobody else may ask after a process was allowed to: the longest call, and a minute for the
/// program to begin and to be stopped.
pub const ASKED_FOR: Duration = LONGEST_CALL.saturating_add(Duration::MINUTE);

/// A process that publishes, or wants to.
#[derive(Debug, Clone, Copy)]
pub struct Caller<'a> {
    /// What it calls itself.
    pub hand: &'a Hand,
    /// Whose it is.
    pub member: ActingMember<'a>,
    /// The way in which it would publish.
    pub way: &'a WayDigest,
}

/// What else goes on at the recipient of a proposal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Around {
    /// The publication of another candidate that runs there.
    pub running: Option<Running>,
    /// The last publication that came to its end there.
    pub last_end: Option<LastEnd>,
}

/// What a publication left at a recipient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastEnd {
    /// What the version is called that works there since; `None` when that is not known.
    pub version: Option<WhatItIsCalled>,
    /// When it ended.
    pub at: OffsetDateTime,
}

impl LastEnd {
    /// What the publication of a proposal left that closed in this way; `None` when nothing was published.
    pub fn of(closing: &Closing) -> Option<Self> {
        let version = match &closing.end {
            ProposalEnd::Declined { .. } | ProposalEnd::Withdrawn { .. } => return None,
            ProposalEnd::Published { version, .. }
            | ProposalEnd::Failed {
                fault: PublicationFault::OtherCommit { version, .. },
            } => Some(version.clone()),
            ProposalEnd::Failed {
                fault: PublicationFault::Told { .. } | PublicationFault::NotKnown { .. },
            } => None,
        };
        Some(Self {
            version,
            at: closing.at,
        })
    }
}

impl From<LastEnd> for ProposalRefused {
    fn from(LastEnd { version, at }: LastEnd) -> Self {
        Self::RecipientMoved { version, at }
    }
}

/// How far a publication is when a process begins to lead it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "standing", rename_all = "snake_case")]
pub enum Standing {
    /// Nothing was asked for that may have done something.
    Unasked,
    /// Something may have been done outside.
    Asked {
        /// For how many more seconds a program that was allowed to ask may work; 0 when none does.
        seconds_left: u64,
    },
    /// The request was accepted.
    Taken,
}

/// What a process is told that wants to ask the program to publish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "asking", rename_all = "snake_case")]
pub enum Asking {
    /// It may, once.
    Allowed,
    /// Somebody was allowed to before, and that program may still work.
    NotYet {
        /// For how many more seconds.
        seconds_left: u64,
    },
}

/// What a process found out about a publication that it leads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PublicationFact {
    /// Nothing was done outside.
    Absent,
    /// The program refused, and did nothing.
    Refused {
        /// Why.
        why: ProposalWords,
    },
    /// Something was done outside, and nothing works on the rest.
    Begun {
        /// What the program says of it.
        why: ProposalWords,
    },
    /// The request was accepted.
    Taken {
        /// What it is called there.
        reference: WhatItIsCalled,
    },
    /// The version works there.
    Live {
        /// What it is called there.
        version: WhatItIsCalled,
        /// Whether the program told that it is made of the approved commit.
        names_commit: bool,
    },
    /// Another commit works there than the approved one.
    OtherCommit {
        /// What that version is called.
        version: WhatItIsCalled,
        /// The commit.
        #[serde(deserialize_with = "crate::commit::read_full")]
        commit: CommitSha,
    },
    /// It failed.
    Failed {
        /// What the program says of it.
        why: ProposalWords,
    },
}

impl Proposal {
    /// Lets a process on `host` lead the publication, in place of one that is silent. Saying it twice changes
    /// nothing.
    ///
    /// # Errors
    /// [`ProposalRefused`]: of the state, of the rights as they are now, of another way to publish, of
    /// what else goes on at the recipient, and of another process that leads.
    pub fn begin(
        &mut self,
        caller: &Caller<'_>,
        host: HostName,
        rights: &Rights<'_>,
        around: &Around,
        now: OffsetDateTime,
    ) -> Result<Standing, ProposalRefused> {
        self.may_be_published(caller, rights)?;
        let is_same =
            |held: &HandHeld| held.hand == *caller.hand && held.by == caller.member.member;
        let ours = self.hand.as_ref().filter(|held| is_same(held));
        let since = ours.map_or(now, |held| held.since);
        let theirs = self.running(now).filter(|one| one.led_by.is_some());
        if ours.is_none()
            && let Some(running) = theirs
        {
            return Err(ProposalRefused::Runs(running));
        }
        if let Some(running) = &around.running {
            return Err(ProposalRefused::Runs(running.clone()));
        }
        if let Some(last) = self.overtaken_by(around.last_end.as_ref()) {
            return Err(last.clone().into());
        }
        self.hand = Some(HandHeld {
            hand: caller.hand.clone(),
            by: caller.member.member,
            host,
            since,
            seen_at: now,
        });
        self.how_far(now)
    }

    /// Hears that the process that leads the publication still works, and tells it how far that is.
    ///
    /// # Errors
    /// [`ProposalRefused::IsClosed`] when there is nothing left to lead, and
    /// [`ProposalRefused::HandLost`] when it does not lead.
    pub fn sign(
        &mut self,
        hand: &Hand,
        by: MemberId,
        now: OffsetDateTime,
    ) -> Result<Standing, ProposalRefused> {
        let standing = self.how_far(now)?;
        self.led_by(hand, by)?.seen_at = now;
        Ok(standing)
    }

    /// Lets the process that leads the publication ask the program to publish, once.
    ///
    /// # Errors
    /// [`ProposalRefused::HandLost`] when it does not lead, [`ProposalRefused::WasTaken`] when the request
    /// was accepted before, and [`ProposalRefused`] of the state, the rights and the way as they are now.
    pub fn ask(
        &mut self,
        caller: &Caller<'_>,
        rights: &Rights<'_>,
        now: OffsetDateTime,
    ) -> Result<Asking, ProposalRefused> {
        self.may_be_published(caller, rights)?;
        self.led_by(caller.hand, caller.member.member)?.seen_at = now;
        let still_asked = self.still_asked(now);
        let (approval, begun) = match &mut self.state {
            ProposalState::Approved { approval, .. } => (*approval, None),
            ProposalState::Publishing { taken: Some(_), .. } => {
                return Err(ProposalRefused::WasTaken);
            }
            ProposalState::Publishing {
                approval,
                begun,
                taken: None,
                ..
            } => match still_asked {
                Some(seconds_left) => return Ok(Asking::NotYet { seconds_left }),
                None => (*approval, begun.take()),
            },
            ProposalState::Waiting => return Err(ProposalRefused::NotApproved),
            ProposalState::Closed(_) => return Err(ProposalRefused::IsClosed),
        };
        self.state = ProposalState::Publishing {
            approval,
            asked_until: Some(now + ASKED_FOR),
            begun,
            taken: None,
        };
        Ok(Asking::Allowed)
    }

    /// Records what the process that leads the publication found out. Saying it twice changes nothing. Once the
    /// proposal is closed, that is so for every process: one that was replaced may see the same end. It takes no
    /// approval: what happened outside happened.
    ///
    /// # Errors
    /// [`ProposalRefused::IsClosed`] when it closed in another way, and [`ProposalRefused::HandLost`] when
    /// the process does not lead. When nothing is said to have been done,
    /// [`ProposalRefused::StillAsked`] while a program may still do it, and
    /// [`ProposalRefused::WasTaken`] when the request was accepted before.
    pub fn record(
        &mut self,
        hand: &Hand,
        by: MemberId,
        fact: PublicationFact,
        now: OffsetDateTime,
    ) -> Result<(), ProposalRefused> {
        let still_asked = self.still_asked(now);
        let (approval, asked_until, taken) = match &self.state {
            ProposalState::Waiting => return Err(ProposalRefused::NotApproved),
            ProposalState::Closed(closing) => {
                let is_said = fact.is_told_by(&closing.end);
                return is_said.then_some(()).ok_or(ProposalRefused::IsClosed);
            }
            ProposalState::Approved { approval, .. } => (*approval, None, None),
            ProposalState::Publishing {
                approval,
                asked_until,
                taken,
                ..
            } => (*approval, *asked_until, taken.clone()),
        };
        self.led_by(hand, by)?.seen_at = now;
        let state = match fact {
            PublicationFact::Absent | PublicationFact::Refused { .. } if taken.is_some() => {
                return Err(ProposalRefused::WasTaken);
            }
            PublicationFact::Absent => match still_asked {
                Some(seconds_left) => return Err(ProposalRefused::StillAsked { seconds_left }),
                None => ProposalState::Approved {
                    approval,
                    refused: None,
                },
            },
            PublicationFact::Refused { why } => ProposalState::Approved {
                approval,
                refused: Some(why),
            },
            PublicationFact::Begun { why } => ProposalState::Publishing {
                approval,
                asked_until,
                begun: Some(why),
                taken,
            },
            PublicationFact::Taken { reference } => ProposalState::Publishing {
                approval,
                asked_until,
                begun: None,
                taken: Some(reference),
            },
            PublicationFact::Live {
                version,
                names_commit,
            } => self.closed(
                by,
                ProposalEnd::Published {
                    version,
                    names_commit,
                },
                now,
            ),
            PublicationFact::OtherCommit { version, commit } => {
                let fault = PublicationFault::OtherCommit { version, commit };
                self.closed(by, ProposalEnd::Failed { fault }, now)
            }
            PublicationFact::Failed { why } => {
                let fault = PublicationFault::Told { why };
                self.closed(by, ProposalEnd::Failed { fault }, now)
            }
        };
        self.state = state;
        Ok(())
    }

    /// How far its publication is.
    fn how_far(&self, now: OffsetDateTime) -> Result<Standing, ProposalRefused> {
        match &self.state {
            ProposalState::Waiting => Err(ProposalRefused::NotApproved),
            ProposalState::Approved { .. } => Ok(Standing::Unasked),
            ProposalState::Publishing { taken: Some(_), .. } => Ok(Standing::Taken),
            ProposalState::Publishing { taken: None, .. } => Ok(Standing::Asked {
                seconds_left: self.still_asked(now).unwrap_or(0),
            }),
            ProposalState::Closed(_) => Err(ProposalRefused::IsClosed),
        }
    }

    /// For how many more seconds the program that was allowed to ask may work; `None` when none does.
    pub(super) fn still_asked(&self, now: OffsetDateTime) -> Option<u64> {
        let ProposalState::Publishing {
            asked_until: Some(until),
            ..
        } = &self.state
        else {
            return None;
        };
        (*until > now).then(|| seconds_left(*until, now))
    }

    /// Whether this process may publish it now, whoever else leads it.
    fn may_be_published(
        &self,
        caller: &Caller<'_>,
        rights: &Rights<'_>,
    ) -> Result<(), ProposalRefused> {
        self.may_be_published_by(&caller.member, rights)?;
        if *caller.way == self.proposed.way.digest {
            Ok(())
        } else {
            Err(ProposalRefused::AnotherWay)
        }
    }

    /// Whether this member may publish it as it stands, whatever goes on around it.
    pub(super) fn may_be_published_by(
        &self,
        member: &ActingMember<'_>,
        rights: &Rights<'_>,
    ) -> Result<(), ProposalRefused> {
        let approval = match &self.state {
            ProposalState::Waiting => return Err(ProposalRefused::NotApproved),
            ProposalState::Closed(_) => return Err(ProposalRefused::IsClosed),
            ProposalState::Approved { approval, .. }
            | ProposalState::Publishing { approval, .. } => approval,
        };
        if !rights.rule.may_publish(member.handle, member.role) {
            Err(ProposalRefused::NotAPublisher)
        } else if self.is_approval_standing(rights) {
            Ok(())
        } else {
            Err(ProposalRefused::ApprovalLapsed { by: approval.by })
        }
    }
}

impl PublicationFact {
    /// Whether a proposal that ended in this way tells the same.
    fn is_told_by(&self, end: &ProposalEnd) -> bool {
        let fault = match end {
            ProposalEnd::Failed { fault } => fault,
            ProposalEnd::Published { version, .. } => {
                return matches!(self, Self::Live { version: said, .. } if said == version);
            }
            ProposalEnd::Declined { .. } | ProposalEnd::Withdrawn { .. } => return false,
        };
        match fault {
            PublicationFault::Told { .. } => matches!(self, Self::Failed { .. }),
            PublicationFault::OtherCommit { commit, .. } => {
                matches!(self, Self::OtherCommit { commit: said, .. } if said == commit)
            }
            PublicationFault::NotKnown { .. } => false,
        }
    }
}
