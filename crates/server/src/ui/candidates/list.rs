//! The list of proposals: groups of rows, and the addresses that keep how much of it is shown.

use time::OffsetDateTime;

use yw_app::use_cases::{
    MOST_PROPOSALS_LISTED, NamedProposal, OverviewedProposal, ProposalsOverview,
};
use yw_domain::ids::ProposalId;
use yw_domain::proposal::ProposalPlace;

use super::place::{PlaceView, published_as};
use crate::ui::links::PersonView;
use crate::ui::moments::{Moment, moment};
use crate::ui::screen::Screen;

/// How many of those that closed the list shows until it is asked for all.
const CLOSED_ROWS: u32 = 25;

/// The list.
pub struct ListView {
    /// Its groups, none of them empty.
    pub groups: Vec<Group>,
    /// The address of the list alone, which closes the inspector.
    pub close: String,
    /// The address that shows more of those that closed, when there are more.
    pub more: Option<String>,
    /// How many of those that closed are shown, when older ones cannot be.
    pub cut_at: Option<u32>,
}

/// What the proposals of a group have in common.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading {
    /// They wait for the approval of whoever looks.
    ForViewer,
    /// They are open.
    Open,
    /// They closed.
    Closed,
}

/// Some of the proposals.
pub struct Group {
    pub heading: Heading,
    pub rows: Vec<Row>,
    /// Whether older open ones than these are not shown.
    pub is_cut: bool,
}

/// A proposal in the list.
pub struct Row {
    /// The address of the proposal beside the list.
    pub href: String,
    /// Whether it is the one in the inspector.
    pub is_current: bool,
    /// What the candidate is called.
    pub name: String,
    pub recipient: String,
    /// The beginning of the candidate's id.
    pub candidate: String,
    /// All of it.
    pub whole: String,
    /// What the scripts of the page know its place by.
    pub stands: &'static str,
    pub by: PersonView,
    /// How many changes it holds.
    pub changes: usize,
    /// What they are called.
    pub names: String,
    pub place: PlaceView,
    /// What it is called where it was published.
    pub version: Option<String>,
    /// When it closed, or was proposed while it is open.
    pub at: Moment,
}

/// How much the list shows, and which proposal stands beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Showing {
    /// Whether it shows as many of those that closed as the server lists.
    pub is_all: bool,
    /// The proposal in the inspector.
    pub current: Option<ProposalId>,
}

/// The address of the proposal with this number beside the list.
pub fn address_of(id: ProposalId) -> String {
    format!("{}/{id}", Screen::Candidates.path())
}

impl Showing {
    /// How many of those that closed are read for the list.
    pub const fn most_closed(self) -> u32 {
        if self.is_all {
            MOST_PROPOSALS_LISTED
        } else {
            CLOSED_ROWS
        }
    }

    /// The address of the list with `selected` beside it.
    pub fn address(self, selected: Option<ProposalId>) -> String {
        let path = selected.map_or_else(|| Screen::Candidates.path().to_owned(), address_of);
        let query = if self.is_all { "?all=1" } else { "" };
        format!("{path}{query}")
    }
}

impl ListView {
    /// The list of `overview`, which holds as many of those that closed as [`Showing::most_closed`] says.
    pub fn of(overview: ProposalsOverview, showing: Showing, now: OffsetDateTime) -> Self {
        let (for_viewer, open): (Vec<_>, Vec<_>) =
            (overview.open.into_iter()).partition(|one| one.waits_for_viewer);
        let row = |one: &OverviewedProposal| {
            let proposal = &one.named.proposal;
            let place = PlaceView::of(proposal, one.is_approval_standing, one.is_overtaken);
            Row::of(&one.named, place, showing, now)
        };
        let rows = |some: &[OverviewedProposal]| -> Vec<Row> { some.iter().map(row).collect() };
        let closed = overview.closed.iter();
        let closed = closed.map(|one| {
            let place = PlaceView::of(&one.proposal, true, false);
            Row::of(one, place, showing, now)
        });
        let groups = [
            (Heading::ForViewer, rows(&for_viewer)),
            (Heading::Open, rows(&open)),
            (Heading::Closed, closed.collect()),
        ];
        let groups = groups.into_iter().filter(|(_, rows)| !rows.is_empty());
        let mut groups: Vec<Group> = groups
            .map(|(heading, rows)| Group {
                heading,
                rows,
                is_cut: false,
            })
            .collect();
        if overview.has_more_open {
            let mut open = groups.iter_mut().rev();
            if let Some(last) = open.find(|group| group.heading != Heading::Closed) {
                last.is_cut = true;
            }
        }
        let all = Showing {
            is_all: true,
            ..showing
        };
        let has_more = overview.has_more_closed;
        Self {
            groups,
            close: showing.address(None),
            more: (has_more && !showing.is_all).then(|| all.address(showing.current)),
            cut_at: (has_more && showing.is_all).then_some(MOST_PROPOSALS_LISTED),
        }
    }
}

/// Whether a proposal at this place is still to be decided on or published, was published, or came to nothing.
const fn stands(place: ProposalPlace) -> &'static str {
    match place {
        ProposalPlace::Waiting
        | ProposalPlace::Approved
        | ProposalPlace::Publishing
        | ProposalPlace::Taken => "open",
        ProposalPlace::Published => "published",
        ProposalPlace::Failed | ProposalPlace::Declined | ProposalPlace::Withdrawn => "closed",
    }
}

impl Row {
    fn of(named: &NamedProposal, place: PlaceView, showing: Showing, now: OffsetDateTime) -> Self {
        let proposal = &named.proposal;
        let proposed = &proposal.proposed;
        let names: Vec<&str> = (proposed.changes.iter())
            .map(|change| change.name.as_str())
            .collect();
        let last = proposal.closing().map_or(proposal.at, |closing| closing.at);
        Self {
            href: showing.address(Some(proposal.id)),
            is_current: showing.current == Some(proposal.id),
            name: proposed.name.to_string(),
            recipient: proposed.recipient.to_string(),
            candidate: proposed.candidate.short().to_owned(),
            whole: proposed.candidate.to_string(),
            stands: stands(proposal.stands().place),
            by: PersonView::of(&named.by),
            changes: names.len(),
            names: names.join(", "),
            place,
            version: published_as(proposal),
            at: moment(last, now),
        }
    }
}
