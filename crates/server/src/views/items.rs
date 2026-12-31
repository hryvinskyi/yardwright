//! What the routes of the item contract answer: an item with its context, the pages of the ready
//! list, of the items and of an item's history, and the limits each answer keeps to.
//!
//! An answer is measured as it is sent. One that would be larger than its limit gives up what
//! matters least first — an item its oldest notes, a ready page the open items that wait — and says
//! how much it left out; a page of a list that still does not fit holds fewer entries, and its
//! cursor continues after the last one it holds.

use std::collections::BTreeSet;

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::AppError;
use yw_app::item_facts::{PrState, ReportedPr};
use yw_app::named::NamedEvent;
use yw_app::paging::{HistoryCursor, QueueCursor};
use yw_app::records::ItemRecord;
use yw_app::use_cases::{
    EvidenceExcerpt, HistoryPage, ItemContext, ItemView as ItemWithClaim, ItemsPage, ListedItem,
    NamedNote, NamedQaOutcome, ReadyPage, SimilarCandidate,
};
use yw_domain::commit::CommitSha;
use yw_domain::event::Event;
use yw_domain::handle::Handle;
use yw_domain::ids::{HoldId, ItemId, NoteId};
use yw_domain::item::{
    Environment, ExternalRef, Hold, HoldKind, HoldText, ItemState, ItemStatus, Link, LinkKind,
    QaResult, QaStanding, QaSummary, Reaction, Severity, Stage, SubtaskCount, Summary, Title,
};
use yw_domain::label::LabelName;
use yw_domain::member::ExternalLogin;
use yw_domain::radar::{BranchName, Footprint};
use yw_domain::repo::RepoId;
use yw_domain::review::PrRef;
use yw_domain::run::order::ItemDigest;

use crate::versions::ClientReads;
use crate::views::files::FileView;
use crate::views::{ClaimView, EventView, ExcludedItemView, ItemView, NotReadyView, ReadyItemView};

/// The most bytes the answer about one item holds beside the text of its summary, unless what is
/// never left out takes more.
pub const ITEM_ANSWER_LIMIT: usize = 8 * 1024;

/// The most bytes one page of a list holds.
pub const LIST_ANSWER_LIMIT: usize = 16 * 1024;

/// The bytes `value` takes as JSON on the wire; a value that cannot be written takes no less than
/// any limit.
pub fn bytes_of<T: Serialize>(value: &T) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len())
}

/// One item: the keys it has always had, its claim, and its context.
#[derive(Debug, Serialize)]
pub struct ItemAnswer {
    /// The item.
    pub item: ItemView,
    /// Its claim, live or stale.
    pub claim: Option<ClaimView>,
    /// What its title, its summary, its areas and its own files say, in short: once one of them is
    /// another, so is the digest.
    pub digest: ItemDigest,
    /// What an agent reads to work on it.
    pub context: ContextView,
}

impl ItemAnswer {
    /// The answer of an item, its claim and its context.
    ///
    /// # Errors
    /// [`AppError::Store`] when what the item says cannot be put into its digest.
    pub fn of(item: ItemWithClaim, context: ItemContext) -> Result<Self, AppError> {
        Ok(Self {
            item: ItemView::of(item.item),
            claim: item.claim.map(ClaimView::of),
            digest: context.digest()?,
            context: ContextView::of(context),
        })
    }

    /// Leaves out what matters least, one entry at a time, until the answer holds at most `limit`
    /// bytes beside the text of its summary, which is always whole: the oldest notes first, then
    /// the oldest evidence, the footprints, its last files, the links, the items it holds back, its
    /// last subtasks, the items it waits for, the oldest pull requests and the last holds. Each
    /// list counts what it left out. An answer that already fits is left whole. The item, its
    /// claim, its labels, its parent and its last check are never cut either, so an answer where
    /// these alone are longer stays longer.
    pub fn fit(&mut self, limit: usize) {
        let summary = bytes_of(&self.context.summary) - bytes_of(&Summary::default());
        loop {
            let size = bytes_of(self) - summary;
            if size <= limit {
                return;
            }
            let mut excess = size - limit;
            let mut cut = false;
            for leave_out in LEAVE_OUT {
                while excess > 0 {
                    match leave_out(&mut self.context) {
                        Some(freed) => {
                            cut = true;
                            excess = excess.saturating_sub(freed);
                        }
                        None => break,
                    }
                }
            }
            if !cut {
                return;
            }
        }
    }
}

/// Each list of a context in the order its entries are left out; each call leaves one entry out,
/// counts it, and answers the bytes it took with the comma before it, or `None` when the list has
/// no entry left.
const LEAVE_OUT: [fn(&mut ContextView) -> Option<usize>; 10] = [
    |view| last_out(&mut view.notes, &mut view.notes_left_out),
    |view| first_out(&mut view.evidence, &mut view.evidence_left_out),
    |view| last_out(&mut view.footprints, &mut view.footprints_left_out),
    |view| last_out(&mut view.files, &mut view.files_left_out),
    |view| last_out(&mut view.links, &mut view.links_left_out),
    |view| last_out(&mut view.holds_back, &mut view.holds_back_left_out),
    |view| last_out(&mut view.subtasks, &mut view.subtasks_left_out),
    |view| last_out(&mut view.waits_for, &mut view.waits_for_left_out),
    |view| first_out(&mut view.pull_requests, &mut view.pull_requests_left_out),
    |view| last_out(&mut view.holds, &mut view.holds_left_out),
];

fn last_out<T: Serialize>(list: &mut Vec<T>, left_out: &mut usize) -> Option<usize> {
    let gone = list.pop()?;
    *left_out += 1;
    Some(bytes_of(&gone) + 1)
}

fn first_out<T: Serialize>(list: &mut Vec<T>, left_out: &mut usize) -> Option<usize> {
    if list.is_empty() {
        return None;
    }
    let gone = list.remove(0);
    *left_out += 1;
    Some(bytes_of(&gone) + 1)
}

/// An item as an agent reads it to work on it.
#[derive(Debug, Serialize)]
pub struct ContextView {
    /// How far its work got.
    pub stage: Stage,
    /// How severe the problem is.
    pub severity: Option<Severity>,
    /// The module it belongs to.
    pub module: Option<String>,
    /// Where its symptom was reported.
    pub environment: Option<String>,
    /// The kind of work it is.
    pub work_type: Option<String>,
    /// Its labels, by name. Never left out: they choose the pipeline of a run of it.
    pub labels: BTreeSet<LabelName>,
    /// What it is about; empty when nobody wrote it.
    pub summary: Summary,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// Why it is not ready, in the order the holds were set.
    pub holds: Vec<HoldView>,
    /// How many holds the answer left out.
    pub holds_left_out: usize,
    /// What the last check of its work came to; `null` when it was not checked. Never left out: it is
    /// short, and without it nobody can tell that the work was checked.
    pub qa: Option<QaOutcomeView>,
    /// Its pull requests, in the order each was first recorded, with the state last reported.
    pub pull_requests: Vec<PullRequestView>,
    /// How many of the first pull requests the answer left out.
    pub pull_requests_left_out: usize,
    /// The item it is part of.
    pub parent: Option<RelatedView>,
    /// How many of its subtasks are done, of all of them, shown or not; `null` when there is none
    /// to count.
    pub subtask_count: Option<SubtaskCountView>,
    /// What is part of it, in queue order.
    pub subtasks: Vec<RelatedView>,
    /// How many of the last subtasks the answer left out.
    pub subtasks_left_out: usize,
    /// What it is blocked by, finished items among them.
    pub waits_for: Vec<RelatedView>,
    /// How many of those the answer left out.
    pub waits_for_left_out: usize,
    /// What is blocked by it.
    pub holds_back: Vec<RelatedView>,
    /// How many of those the answer left out.
    pub holds_back_left_out: usize,
    /// Every link from or to it, in the order they were recorded.
    pub links: Vec<LinkView>,
    /// How many links the answer left out.
    pub links_left_out: usize,
    /// What its claim's branches change against their base.
    pub footprints: Vec<FootprintView>,
    /// How many footprints the answer left out.
    pub footprints_left_out: usize,
    /// The files on the item itself, in the order they were attached.
    pub files: Vec<FileView>,
    /// How many of the last files the answer left out.
    pub files_left_out: usize,
    /// The start of each piece of evidence given on it, oldest first.
    pub evidence: Vec<EvidenceView>,
    /// How many of the oldest pieces of evidence the answer left out.
    pub evidence_left_out: usize,
    /// Its newest notes, newest first.
    pub notes: Vec<NoteView>,
    /// How many older notes the answer left out.
    pub notes_left_out: usize,
}

impl ContextView {
    /// The view of an item's context.
    pub fn of(context: ItemContext) -> Self {
        let state = context.state;
        Self {
            stage: state.stage,
            severity: state.severity,
            module: state.module.map(|name| name.as_str().to_owned()),
            environment: state.environment.map(|name| name.as_str().to_owned()),
            work_type: state.work_type.map(|name| name.as_str().to_owned()),
            labels: state.labels,
            summary: state.summary,
            link: context.link,
            holds: state.holds.into_iter().map(HoldView::of).collect(),
            holds_left_out: 0,
            qa: context.qa.map(QaOutcomeView::of),
            pull_requests: context
                .computed
                .pull_requests
                .into_iter()
                .map(PullRequestView::of)
                .collect(),
            pull_requests_left_out: 0,
            parent: context.parent.map(RelatedView::of),
            subtask_count: context.subtask_count.map(SubtaskCountView::of),
            subtasks: context.subtasks.into_iter().map(RelatedView::of).collect(),
            subtasks_left_out: 0,
            waits_for: context
                .waits_for
                .into_iter()
                .map(|blocker| RelatedView::of(blocker.item))
                .collect(),
            waits_for_left_out: 0,
            holds_back: context
                .holds_back
                .into_iter()
                .map(RelatedView::of)
                .collect(),
            holds_back_left_out: 0,
            links: context.links.into_iter().map(LinkView::of).collect(),
            links_left_out: 0,
            footprints: context
                .computed
                .footprints
                .into_iter()
                .map(FootprintView::of)
                .collect(),
            footprints_left_out: 0,
            files: FileView::of_all(context.files),
            files_left_out: 0,
            evidence: context.evidence.into_iter().map(EvidenceView::of).collect(),
            evidence_left_out: 0,
            notes: context.notes.into_iter().map(NoteView::of).collect(),
            notes_left_out: context.notes_left_out,
        }
    }
}

/// A hold: its id, what it waits for (`kind` and that kind's fields), its text and when it was set.
#[derive(Debug, Serialize)]
pub struct HoldView {
    /// Its id, which lifting it names.
    pub id: HoldId,
    /// What it waits for.
    #[serde(flatten)]
    pub kind: HoldKind,
    /// What it says.
    pub text: String,
    /// When it was set.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub set_at: OffsetDateTime,
}

impl HoldView {
    /// The view of a hold.
    pub fn of(hold: Hold) -> Self {
        Self {
            id: hold.id,
            kind: hold.kind,
            text: hold.text.as_str().to_owned(),
            set_at: hold.set_at,
        }
    }
}

/// What the last check of an item's work came to.
#[derive(Debug, Serialize)]
pub struct QaOutcomeView {
    /// The result: `passed`, `failed` or `blocked`.
    pub result: QaResult,
    /// The commit that was checked, when it was said.
    pub commit: Option<CommitSha>,
    /// What the check found.
    pub summary: QaSummary,
    /// What a person had to decide, when somebody had to.
    pub needs_person: Option<HoldText>,
    /// The hold that waits for them, while it stands.
    pub hold: Option<HoldId>,
    /// The handle of who told it.
    pub by: Handle,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
    /// Whether it speaks of the work as it stands: `current`, `other_commit` or `went_back`.
    pub standing: QaStanding,
}

impl QaOutcomeView {
    /// The view of an outcome.
    pub fn of(named: NamedQaOutcome) -> Self {
        let report = named.outcome.report;
        Self {
            result: report.result,
            commit: report.commit,
            summary: report.summary,
            needs_person: report.needs_person,
            hold: named.waits.map(|hold| hold.id),
            by: named.by,
            at: named.outcome.at,
            standing: named.standing,
        }
    }
}

/// A pull request of an item and its state: `open`, `merged` or `closed`.
#[derive(Debug, Serialize)]
pub struct PullRequestView {
    /// The pull request.
    pub pr: PrRef,
    /// Its state as last reported.
    pub state: &'static str,
    /// The commit it was merged as, once the tracker said so; left out before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_commit: Option<CommitSha>,
    /// The environments that commit reached, by name; left out when none did.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deployed_to: Vec<Environment>,
}

impl PullRequestView {
    /// The view of a pull request.
    pub fn of(reported: ReportedPr) -> Self {
        Self {
            pr: reported.pr,
            state: match reported.state {
                PrState::Open => "open",
                PrState::Merged => "merged",
                PrState::Closed => "closed",
            },
            merge_commit: reported.merge_commit,
            deployed_to: reported.deployed_to,
        }
    }
}

/// An item another one is part of, waits for or holds back, in short.
#[derive(Debug, Serialize)]
pub struct RelatedView {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Its claim state.
    pub status: ItemStatus,
    /// Whether the outside tracker closed it.
    pub closed: bool,
}

impl RelatedView {
    /// The view of an item another one relates to.
    pub fn of(item: ItemRecord) -> Self {
        Self {
            id: item.id,
            external_ref: item.external_ref,
            title: item.title,
            status: item.status,
            closed: item.closed,
        }
    }
}

/// How far the subtasks of an item got: the dropped ones are not counted.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct SubtaskCountView {
    /// Those done, or closed by their tracker.
    pub done: usize,
    /// All of them but the dropped ones.
    pub of: usize,
}

impl SubtaskCountView {
    /// The view of a count.
    pub fn of(count: SubtaskCount) -> Self {
        Self {
            done: count.done,
            of: count.of,
        }
    }
}

/// A link between two items.
#[derive(Debug, Serialize)]
pub struct LinkView {
    /// The item it was recorded on.
    pub from: ItemId,
    /// The item it points to.
    pub to: ItemId,
    /// How they relate.
    pub kind: LinkKind,
    /// When it was recorded.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
}

impl LinkView {
    /// The view of a link.
    pub fn of(link: Link) -> Self {
        Self {
            from: link.from,
            to: link.to,
            kind: link.kind,
            at: link.at,
        }
    }
}

/// What a branch of the item's claim changes, counted rather than listed.
#[derive(Debug, Serialize)]
pub struct FootprintView {
    /// The repository.
    pub repo: RepoId,
    /// The branch.
    pub branch: BranchName,
    /// How many paths it changes.
    pub path_count: usize,
    /// Whether the forge gave fewer paths than the branch changes.
    pub truncated: bool,
}

impl FootprintView {
    /// The view of a footprint.
    pub fn of(footprint: Footprint) -> Self {
        Self {
            repo: footprint.repo,
            branch: footprint.branch,
            path_count: footprint.path_count,
            truncated: footprint.truncated,
        }
    }
}

/// The start of a piece of evidence and its whole size.
#[derive(Debug, Serialize)]
pub struct EvidenceView {
    /// Who gave it.
    pub by: Handle,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
    /// Its first bytes.
    pub head: String,
    /// Its whole size in bytes.
    pub size: usize,
}

impl EvidenceView {
    /// The view of a piece of evidence.
    pub fn of(given: EvidenceExcerpt) -> Self {
        Self {
            by: given.by,
            at: given.at,
            head: given.head,
            size: given.size,
        }
    }
}

/// A note.
#[derive(Debug, Serialize)]
pub struct NoteView {
    /// Its id.
    pub id: NoteId,
    /// Who wrote it.
    pub author: Handle,
    /// When.
    #[serde(serialize_with = "time::serde::rfc3339::serialize")]
    pub at: OffsetDateTime,
    /// What it says.
    pub text: String,
    /// Whether it is also posted on the item's issue in the tracker.
    pub published: bool,
    /// The tracker login it was written under, when its writer there is no member; its author is
    /// then the project's tracker reader. Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracker_author: Option<ExternalLogin>,
    /// When its author last changed it. Left out of a note nobody changed.
    #[serde(
        serialize_with = "time::serde::rfc3339::option::serialize",
        skip_serializing_if = "Option::is_none"
    )]
    pub edited_at: Option<OffsetDateTime>,
    /// The reactions to it. Left out of a note nobody reacted to.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<ReactionView>,
    /// Its files, in the order they were attached. Left out of a note without one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileView>,
}

/// A reaction to a note, with who gave it.
#[derive(Debug, Serialize)]
pub struct ReactionView {
    /// The reaction.
    pub reaction: Reaction,
    /// The members who gave it, in the order they did.
    pub by: Vec<Handle>,
}

impl NoteView {
    /// The view of a note and its author.
    pub fn of(named: NamedNote) -> Self {
        Self {
            id: named.note.id,
            author: named.author,
            at: named.note.at,
            text: named.note.text.as_str().to_owned(),
            published: named.note.publish,
            tracker_author: named.note.tracker_author,
            edited_at: named.note.edited_at,
            reactions: (named.reactions.into_iter())
                .map(|(reaction, by)| ReactionView { reaction, by })
                .collect(),
            files: FileView::of_all(named.files),
        }
    }
}

/// A page of a list, which holds fewer entries when it would not fit its limit.
pub trait ListPage: Serialize {
    /// How many entries it holds.
    fn entries(&self) -> usize;

    /// Leaves out what the page carries beside its entries until it fits `limit`, if it can.
    fn trim(&mut self, limit: usize);

    /// Records that the page holds fewer entries than were asked for, to fit its limit.
    fn mark_shrunk(&mut self);
}

/// A page of the ready list.
#[derive(Debug, Serialize)]
pub struct ReadyPageView {
    /// The items the caller can pick up, in queue order.
    pub ready: Vec<ReadyItemView>,
    /// The open items that are not ready among them, in the same order.
    pub excluded: Vec<ExcludedItemView>,
    /// How many of the last of those the page left out to fit its limit.
    pub excluded_left_out: usize,
    /// The cursor of the next page; `null` on the last one.
    pub next: Option<String>,
    /// Whether the page holds fewer ready items than were asked for, to fit its limit.
    pub shrunk: bool,
}

impl ReadyPageView {
    /// The view of a page of the ready list.
    pub fn of(page: ReadyPage) -> Self {
        Self {
            ready: page
                .ready
                .into_iter()
                .map(|entry| ReadyItemView {
                    item: ItemView::of(entry.item),
                    link: entry.link,
                    stale_holder: entry.stale_holder,
                })
                .collect(),
            excluded: page
                .excluded
                .into_iter()
                .map(|entry| ExcludedItemView {
                    item: ItemView::of(entry.item),
                    link: entry.link,
                    reasons: entry.reasons.into_iter().map(NotReadyView::of).collect(),
                })
                .collect(),
            excluded_left_out: 0,
            next: page.next.as_ref().map(QueueCursor::to_string),
            shrunk: false,
        }
    }
}

impl ListPage for ReadyPageView {
    fn entries(&self) -> usize {
        self.ready.len()
    }

    /// Leaves out the last of the open items that wait, one at a time, counting them.
    fn trim(&mut self, limit: usize) {
        let mut excess = bytes_of(self).saturating_sub(limit);
        while excess > 0 {
            match last_out(&mut self.excluded, &mut self.excluded_left_out) {
                Some(freed) => excess = excess.saturating_sub(freed),
                None => return,
            }
            if excess == 0 {
                excess = bytes_of(self).saturating_sub(limit);
            }
        }
    }

    fn mark_shrunk(&mut self) {
        self.shrunk = true;
    }
}

/// An item as a list shows it: the keys it has always had, and its work fields.
#[derive(Debug, Serialize)]
pub struct ListedItemView {
    /// The item.
    #[serde(flatten)]
    pub item: ItemView,
    /// How far its work got.
    pub stage: Stage,
    /// How severe the problem is.
    pub severity: Option<Severity>,
    /// The module it belongs to.
    pub module: Option<String>,
    /// Where its symptom was reported.
    pub environment: Option<String>,
    /// The kind of work it is.
    pub work_type: Option<String>,
    /// What each of its holds says.
    pub holds: Vec<String>,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// The item it is part of.
    pub parent: Option<ItemId>,
    /// Its labels, by name.
    pub labels: BTreeSet<LabelName>,
}

impl ListedItemView {
    /// The view of a listed item.
    pub fn of(listed: ListedItem) -> Self {
        Self::of_state(listed.state, listed.created_by, listed.link)
    }

    /// The view of an item as stored, with its creator's handle and its tracker's page.
    pub fn of_state(state: ItemState, created_by: Handle, link: Option<String>) -> Self {
        Self {
            stage: state.stage,
            severity: state.severity,
            module: state.module.as_ref().map(|name| name.as_str().to_owned()),
            environment: state
                .environment
                .as_ref()
                .map(|name| name.as_str().to_owned()),
            work_type: state
                .work_type
                .as_ref()
                .map(|name| name.as_str().to_owned()),
            holds: state
                .holds
                .iter()
                .map(|hold| hold.text.as_str().to_owned())
                .collect(),
            link,
            parent: state.parent,
            labels: state.labels.clone(),
            item: ItemView::of_state(state, created_by),
        }
    }
}

/// A page of the items.
#[derive(Debug, Serialize)]
pub struct ItemsPageView {
    /// The items, in queue order.
    pub items: Vec<ListedItemView>,
    /// The cursor of the next page; `null` on the last one.
    pub next: Option<String>,
    /// Whether the page holds fewer items than were asked for, to fit its limit.
    pub shrunk: bool,
}

impl ItemsPageView {
    /// The view of a page of items.
    pub fn of(page: ItemsPage) -> Self {
        Self {
            items: page.items.into_iter().map(ListedItemView::of).collect(),
            next: page.next.as_ref().map(QueueCursor::to_string),
            shrunk: false,
        }
    }

    /// The last page of a list that matches nothing.
    pub fn empty() -> Self {
        Self {
            items: Vec::new(),
            next: None,
            shrunk: false,
        }
    }

    /// The page with only the items in claim state `status`, when one is given. A stage holds
    /// items of one claim state, but `closed` holds both done and dropped ones, so a page may
    /// hold fewer items than its size and still be followed by another.
    #[must_use]
    pub fn with_status(mut self, status: Option<ItemStatus>) -> Self {
        if let Some(status) = status {
            self.items.retain(|listed| listed.item.status == status);
        }
        self
    }
}

impl ListPage for ItemsPageView {
    fn entries(&self) -> usize {
        self.items.len()
    }

    fn trim(&mut self, _limit: usize) {}

    fn mark_shrunk(&mut self) {
        self.shrunk = true;
    }
}

/// A page of an item's history, newest first.
#[derive(Debug, Serialize)]
pub struct HistoryPageView {
    /// The events.
    pub events: Vec<EventView>,
    /// The cursor of the page of older events; `null` when there are none.
    pub next: Option<String>,
    /// Whether the page holds fewer events than were asked for, to fit its limit.
    pub shrunk: bool,
}

impl HistoryPageView {
    /// The view of a page of history, holding what a client that reads `reads` can read. It may
    /// hold fewer events than its size, or none, and still be followed by another page.
    pub fn of(page: HistoryPage, reads: ClientReads) -> Self {
        Self {
            events: page
                .events
                .into_iter()
                .filter_map(|NamedEvent { event, members }| {
                    let kind = reads.event(event.kind)?;
                    let event = Event { kind, ..event };
                    Some(EventView::of(NamedEvent { event, members }))
                })
                .collect(),
            next: page.next.as_ref().map(HistoryCursor::to_string),
            shrunk: false,
        }
    }
}

impl ListPage for HistoryPageView {
    fn entries(&self) -> usize {
        self.events.len()
    }

    fn trim(&mut self, _limit: usize) {}

    fn mark_shrunk(&mut self) {
        self.shrunk = true;
    }
}

#[cfg(test)]
mod tests;

/// An open item similar to a new one, which its creator is asked about, or an item a search found.
#[derive(Debug, Serialize)]
pub struct SimilarItemView {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker.
    #[serde(rename = "ref")]
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// The start of what it is about.
    pub summary: String,
    /// Its claim state.
    pub status: ItemStatus,
    /// How far its work got.
    pub stage: Stage,
    /// How alike it is, or how well it matched: comparable only within one answer.
    pub score: f64,
}

impl SimilarItemView {
    /// The view of a similar open item.
    pub fn of(candidate: SimilarCandidate) -> Self {
        Self {
            id: candidate.item,
            external_ref: candidate.external_ref,
            title: candidate.title,
            summary: Summary::start_of(candidate.summary.as_str()).into_owned(),
            status: candidate.status,
            stage: candidate.stage,
            score: candidate.score,
        }
    }
}
