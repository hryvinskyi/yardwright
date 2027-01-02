//! One proposal with all that somebody who decides on it looks at, in the order in which the terminal tells
//! it: what became of it, what it is made of and how it was checked, how it is published, the way back, and
//! what it lacks of the version before it.

use time::OffsetDateTime;

use yw_app::use_cases::{NamedProposal, ShownProposal};
use yw_domain::commit::CommitSha;
use yw_domain::handle::Handle;
use yw_domain::proposal::{
    ByHand, Choices, DoneOutside, Proposal, ProposalEnd, ProposalState, ProposalWords,
    ProposedChange, PublicationFault, TakingBack, WayToPublish,
};
use yw_domain::run::story::{plain_line, seen_text};

use super::compared::Compared;
use super::list::{Showing, address_of};
use super::place::{PlaceView, published_as};
use super::publishing::PublishHere;
use crate::ui::links::{LinkContext, PersonView, TicketView};
use crate::ui::moments::{Moment, moment};

/// A proposal in the inspector.
pub struct InspectorView {
    /// The beginning of the candidate's id.
    pub candidate: String,
    /// What the candidate is called.
    pub name: String,
    pub recipient: String,
    pub place: PlaceView,
    pub proposed: Done,
    pub approved: Option<Approved>,
    pub closed: Option<Closed>,
    pub led: Option<Led>,
    pub outside: Option<Outside>,
    /// The publication because of which its own cannot begin any more.
    pub overtaken: Option<Overtaken>,
    /// Why the program refused last, when it did after the approval.
    pub refused: Option<String>,
    /// What the changes were joined onto.
    pub base: String,
    pub base_commit: CommitView,
    /// The commit that holds all changes.
    pub commit: CommitView,
    pub changes: Vec<ChangeView>,
    /// What the commands are called that judged it.
    pub checks: Vec<String>,
    pub checked_at: Moment,
    pub checked_on: String,
    pub way: WayView,
    /// By what the program tells a request made again from a new one.
    pub key: String,
    /// Who may approve it; `None` once nobody can.
    pub approvers: Option<Approvers>,
    pub way_back: WayBack,
    pub compared: Compared,
    /// The address of the proposal, under which its forms are sent.
    pub address: String,
    /// Whether the list beside it shows as many of those that closed as the server lists.
    pub is_all: bool,
    pub choices: ChoicesView,
    /// What was done outside as the page shows it, for the form that gives the publication up.
    pub read_outside: Option<String>,
    /// Whether it changes without an event: a process that publishes it goes silent, or the time of a program
    /// is over.
    pub is_moving: bool,
    /// The command that publishes it, once it may be and while nobody does.
    pub publish: Option<String>,
    /// It for the scripts, when the viewer may publish it.
    pub publish_here: Option<PublishHere>,
}

/// What the viewer may decide now.
pub struct ChoicesView {
    pub approve: bool,
    pub decline: bool,
    pub withdraw: bool,
    /// Whether they may give its publication up, of which nobody knows how it ended.
    pub give_up: bool,
    /// When they may take it back at the earliest, while something works on its publication.
    pub not_before: Option<Moment>,
}

/// What somebody did, and when.
pub struct Done {
    pub by: PersonView,
    pub at: Moment,
}

/// The approval of a proposal.
pub struct Approved {
    pub done: Done,
    /// Whether it counts no more, on an open proposal.
    pub has_lapsed: bool,
}

/// The end of a proposal.
pub struct Closed {
    pub done: Done,
    pub end: End,
}

/// How a proposal ended.
pub enum End {
    Declined { why: String },
    TakenBack { why: Option<String> },
    Published { version: String, names_commit: bool },
    Failed { why: String },
    OtherCommit { version: String, commit: CommitView },
    NotKnown { why: String },
}

/// The process that leads a publication.
pub struct Led {
    pub by: PersonView,
    pub host: String,
    pub since: Moment,
}

/// What is known of what was done outside for an open proposal.
pub enum Outside {
    /// The request was accepted, and is called this there.
    Taken(String),
    /// Something was done and is not finished, in the program's words.
    Begun(String),
    /// The program was let publish it, and may work until then.
    Asked(Moment),
    /// The program was let publish it, its time is over, and nothing is known of it.
    Unheard,
}

/// A publication that ended at the recipient of an open proposal after that was made.
pub struct Overtaken {
    /// What the version is called that works there since; `None` when that is not known.
    pub version: Option<String>,
    pub at: Moment,
}

/// A commit as a page names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitView {
    pub short: String,
    pub whole: String,
}

/// A change of a candidate.
pub struct ChangeView {
    pub name: String,
    pub revision: CommitView,
    /// How many commits it adds.
    pub adds: u32,
    /// What it is about. It may be empty.
    pub title: String,
    pub ticket: Option<TicketView>,
}

/// The program that publishes a candidate.
pub struct WayView {
    pub program: String,
    pub version: String,
    /// What it is set to, by the names of its settings.
    pub settings: Vec<(String, String)>,
    /// The variables that it gets from the terminal of whoever publishes.
    pub variables: Vec<String>,
}

/// Who may approve a proposal.
pub enum Approvers {
    /// Nobody: the settings name recipients, and not this one.
    RecipientNotNamed,
    /// Nobody who may is in the project.
    Nobody,
    /// These members.
    Members(Vec<PersonView>),
}

/// How the version before a candidate is brought back.
pub struct WayBack {
    /// The last version that is known to have worked there.
    pub last_live: Option<Before>,
    /// The publication that failed there after that.
    pub failed_since: Option<Before>,
    /// What the project says of it.
    pub words: Option<String>,
    /// What does not come back with an older version.
    pub by_hand: Vec<ByHandView>,
}

/// A proposal that closed before this one at the same recipient.
pub struct Before {
    pub href: String,
    /// The beginning of the candidate's id.
    pub candidate: String,
    pub commit: CommitView,
    /// What the version is called there, when it worked.
    pub version: Option<String>,
    pub at: Moment,
}

/// What a person has to do by hand after an older version was brought back.
pub struct ByHandView {
    pub what: String,
    /// The files, each with the change it belongs to.
    pub files: Vec<(String, String)>,
    /// How many more files there are.
    pub more: u32,
}

impl InspectorView {
    /// The proposal as it stands at `now`, beside a list that is `showing` so much.
    pub fn of(
        shown: ShownProposal,
        links: &LinkContext,
        showing: Showing,
        now: OffsetDateTime,
    ) -> Self {
        let last_live = shown.last_live.as_ref();
        let last = last_live.map(|one| &one.proposal.proposed.candidate);
        let named = shown.named;
        let proposal = &named.proposal;
        let proposed = &proposal.proposed;
        let is_open = proposal.is_open();
        let approved = named.approved_by.as_ref().zip(proposal.approval());
        let led = Led::of(&named, now);
        let can_go_out = is_open && shown.overtaken_by.is_none();
        let may_be_published = can_go_out && shown.is_approval_standing && !proposal.is_led(now);
        let outside = proposal.done_outside();
        let is_overtaken = shown.overtaken_by.is_some();
        Self {
            candidate: proposed.candidate.short().to_owned(),
            name: proposed.name.to_string(),
            recipient: proposed.recipient.to_string(),
            place: PlaceView::of(proposal, shown.is_approval_standing, is_overtaken),
            proposed: Done::of(&named.by, proposal.at, now),
            approved: approved.map(|(by, approval)| Approved {
                done: Done::of(by, approval.at, now),
                has_lapsed: can_go_out && !shown.is_approval_standing,
            }),
            closed: Closed::of(&named, now),
            led,
            read_outside: (outside.as_ref())
                .and_then(|outside| serde_json::to_string(outside).ok()),
            outside: outside.and_then(|outside| Outside::of(outside, now)),
            overtaken: shown.overtaken_by.map(|last| Overtaken {
                version: last.version.map(|version| version.to_string()),
                at: moment(last.at, now),
            }),
            refused: refused(proposal),
            base: proposed.base.name.to_string(),
            base_commit: CommitView::of(&proposed.base.commit),
            commit: CommitView::of(&proposed.commit),
            changes: (proposed.changes.iter())
                .map(|change| ChangeView::of(change, links))
                .collect(),
            checks: proposed.check.by.iter().map(ToString::to_string).collect(),
            checked_at: moment(proposed.check.at, now),
            checked_on: proposed.check.host.to_string(),
            way: WayView::of(&proposed.way),
            key: proposal.key(),
            approvers: can_go_out.then(|| Approvers::of(shown.approvers.as_deref())),
            address: address_of(proposal.id),
            is_all: showing.is_all,
            is_moving: is_open && proposal.approval().is_some(),
            choices: ChoicesView::of(shown.choices, now),
            compared: Compared::of(proposed, last),
            way_back: WayBack {
                last_live: last_live.map(|one| Before::of(one, showing, now)),
                failed_since: (shown.failed_since.as_ref())
                    .map(|one| Before::of(one, showing, now)),
                words: proposed.way_back.as_ref().map(said),
                by_hand: proposed.by_hand.iter().map(ByHandView::of).collect(),
            },
            publish: may_be_published
                .then(|| format!("yw candidate publish {}", proposed.candidate.short())),
            publish_here: (shown.choices.publish)
                .then(|| PublishHere::of(proposal))
                .flatten(),
        }
    }
}

/// What somebody or a program said, as a reader sees it.
fn said(words: &ProposalWords) -> String {
    seen_text(words.as_str())
}

fn refused(proposal: &Proposal) -> Option<String> {
    match &proposal.state {
        ProposalState::Approved { refused, .. } => refused.as_ref().map(said),
        ProposalState::Waiting | ProposalState::Publishing { .. } | ProposalState::Closed(_) => {
            None
        }
    }
}

impl ChoicesView {
    fn of(choices: Choices, now: OffsetDateTime) -> Self {
        let Choices {
            approve,
            decline,
            publish: _,
            take_back,
        } = choices;
        Self {
            approve,
            decline,
            withdraw: take_back == TakingBack::Withdraw,
            give_up: take_back == TakingBack::GiveUp,
            not_before: match take_back {
                TakingBack::NotYet { until } => Some(moment(until, now)),
                TakingBack::No | TakingBack::Withdraw | TakingBack::GiveUp => None,
            },
        }
    }

    /// Whether there is anything to decide, now or soon.
    pub const fn is_any(&self) -> bool {
        let is_now = self.approve || self.decline || self.withdraw || self.give_up;
        is_now || self.not_before.is_some()
    }
}

impl Done {
    fn of(by: &Handle, at: OffsetDateTime, now: OffsetDateTime) -> Self {
        Self {
            by: PersonView::of(by),
            at: moment(at, now),
        }
    }
}

impl Closed {
    fn of(named: &NamedProposal, now: OffsetDateTime) -> Option<Self> {
        let closing = named.proposal.closing()?;
        let by = named.closed_by.as_ref()?;
        Some(Self {
            done: Done::of(by, closing.at, now),
            end: End::of(&closing.end),
        })
    }
}

impl Led {
    fn of(named: &NamedProposal, now: OffsetDateTime) -> Option<Self> {
        let leader = named.proposal.running(now)?.led_by?;
        Some(Self {
            by: PersonView::of(named.led_by.as_ref()?),
            host: leader.host.to_string(),
            since: moment(leader.since, now),
        })
    }
}

impl End {
    fn of(end: &ProposalEnd) -> Self {
        match end {
            ProposalEnd::Declined { why } => Self::Declined { why: said(why) },
            ProposalEnd::Withdrawn { why } => Self::TakenBack {
                why: why.as_ref().map(said),
            },
            ProposalEnd::Published {
                version,
                names_commit,
            } => Self::Published {
                version: version.to_string(),
                names_commit: *names_commit,
            },
            ProposalEnd::Failed { fault } => match fault {
                PublicationFault::Told { why } => Self::Failed { why: said(why) },
                PublicationFault::OtherCommit { version, commit } => Self::OtherCommit {
                    version: version.to_string(),
                    commit: CommitView::of(commit),
                },
                PublicationFault::NotKnown { why } => Self::NotKnown { why: said(why) },
            },
        }
    }
}

impl Outside {
    fn of(outside: DoneOutside, now: OffsetDateTime) -> Option<Self> {
        let DoneOutside {
            asked_until,
            begun,
            taken,
        } = outside;
        (taken.map(|name| Self::Taken(name.to_string())))
            .or_else(|| begun.map(|words| Self::Begun(said(&words))))
            .or_else(|| {
                asked_until.map(|until| {
                    if until > now {
                        Self::Asked(moment(until, now))
                    } else {
                        Self::Unheard
                    }
                })
            })
    }
}

impl CommitView {
    pub fn of(commit: &CommitSha) -> Self {
        Self {
            short: commit.short().to_owned(),
            whole: commit.to_string(),
        }
    }
}

impl ChangeView {
    fn of(change: &ProposedChange, links: &LinkContext) -> Self {
        let item = change.item.as_ref();
        Self {
            name: change.name.to_string(),
            revision: CommitView::of(&change.revision),
            adds: change.adds,
            title: plain_line(change.title.as_str()),
            ticket: item.map(|item| TicketView::named(item, links)),
        }
    }
}

impl WayView {
    fn of(way: &WayToPublish) -> Self {
        let settings = way.settings.iter();
        Self {
            program: way.program.to_string(),
            version: way.version.to_string(),
            settings: settings
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            variables: way.variables.iter().map(ToString::to_string).collect(),
        }
    }
}

impl Approvers {
    fn of(approvers: Option<&[Handle]>) -> Self {
        match approvers {
            None => Self::RecipientNotNamed,
            Some([]) => Self::Nobody,
            Some(members) => Self::Members(members.iter().map(PersonView::of).collect()),
        }
    }
}

impl Before {
    fn of(named: &NamedProposal, showing: Showing, now: OffsetDateTime) -> Self {
        let proposal = &named.proposal;
        let last = proposal.closing().map_or(proposal.at, |closing| closing.at);
        Self {
            href: showing.address(Some(proposal.id)),
            candidate: proposal.proposed.candidate.short().to_owned(),
            commit: CommitView::of(&proposal.proposed.commit),
            version: published_as(proposal),
            at: moment(last, now),
        }
    }
}

impl ByHandView {
    fn of(work: &ByHand) -> Self {
        let file = |path: &str, change: &str| (plain_line(path), change.to_owned());
        Self {
            what: said(&work.what),
            files: (work.files.iter())
                .map(|one| file(one.path.as_str(), one.change.as_str()))
                .collect(),
            more: work.more,
        }
    }
}
