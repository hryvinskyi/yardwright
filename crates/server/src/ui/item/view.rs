//! What the item page shows, as plain data: the fields, the claim, the summary, and a row for each
//! hold, link, pull request, branch, piece of evidence and note. The page's template prints it, and
//! the Kanban screen's item window reads it as JSON.

use std::collections::BTreeSet;

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::item_facts::{PrState, ReportedPr};
use yw_app::named::NamedFile;
use yw_app::records::{ItemRecord, KeptLabel};
use yw_app::use_cases::{EvidenceExcerpt, ItemContext, NamedNote};
use yw_domain::claim::Claim;
use yw_domain::colour::Colour;
use yw_domain::handle::Handle;
use yw_domain::ids::{FileId, ItemId, MemberId, NoteId};
use yw_domain::item::{FileSize, ItemRepository, ItemStatus, Reaction, Stage};
use yw_domain::label::{Label, LabelName};
use yw_domain::radar::Footprint;
use yw_domain::repo::RepoId;

use crate::ui::files::file_href;
use crate::ui::item::history::HistoryView;
use crate::ui::item::holds::{HoldRow, short};
use crate::ui::item::links::LinkRow;
use crate::ui::item::qa::QaRow;
use crate::ui::item::relations::{BlockerRow, RelatedRow};
use crate::ui::language::size_words;
use crate::ui::links::{
    AreaView, BranchView, LinkContext, LinkedText, PersonView, PullRequestView, TicketView,
};
use crate::ui::moments::{Moment, moment};
use crate::views::items::SubtaskCountView;

/// The member who looks at an item.
pub(in crate::ui) struct Viewer<'a> {
    /// Their id.
    pub member: MemberId,
    /// Their handle.
    pub handle: &'a Handle,
    /// Whether they manage the project.
    pub is_admin: bool,
}

/// The item page.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct ItemPageView {
    /// The title with the references in it linked.
    pub title: LinkedText,
    /// The title alone.
    pub title_text: String,
    /// The stage, in words.
    pub stage: &'static str,
    /// What the last check of its work came to, when it was checked.
    pub qa: Option<QaRow>,
    /// The item as a ticket.
    pub ticket: TicketView,
    /// Who holds it, or where it stands when nobody does.
    pub claim: ClaimLine,
    /// The issue it has in the tracker, when it is published.
    pub published: Option<TicketView>,
    /// Whether the tracker closed it.
    pub closed_in_tracker: bool,
    /// How soon it should be done, 0 to 4; lower is sooner.
    #[serde(skip)]
    pub priority: u8,
    /// Its other fields, each with the words for a missing value.
    pub fields: Vec<FieldRow>,
    /// Its labels, by name.
    pub labels: Vec<LabelTag>,
    /// The areas the work will probably touch.
    pub areas: Vec<AreaView>,
    /// Who created it.
    pub created_by: PersonView,
    /// The tracker login its issue was opened under, when someone who is no member opened it.
    pub tracker_author: Option<String>,
    /// When.
    pub created: Moment,
    /// What it is about; none when nobody wrote it.
    pub summary: Option<LinkedText>,
    /// The files on the item itself.
    pub files: Vec<FileRow>,
    /// Why it is not ready.
    pub holds: Vec<HoldRow>,
    /// The item it is part of.
    pub parent: Option<RelatedRow>,
    /// How many of its subtasks are done; none when there is none to count.
    pub subtask_count: Option<SubtaskCountView>,
    /// Its subtasks, in queue order.
    pub subtasks: Vec<RelatedRow>,
    /// What it waits for, finished items among them.
    pub waits_for: Vec<BlockerRow>,
    /// What waits for it.
    pub holds_back: Vec<RelatedRow>,
    /// Its links to other items.
    pub links: Vec<LinkRow>,
    /// Its pull requests.
    pub pull_requests: Vec<PullRequestRow>,
    /// What its claim's branches change.
    pub branches: Vec<BranchRow>,
    /// The evidence given on it.
    pub evidence: Vec<EvidenceRow>,
    /// Its newest notes.
    pub notes: Vec<NoteRow>,
    /// How many older notes are not shown.
    pub notes_left_out: usize,
    /// Its history.
    pub history: Option<HistoryView>,
}

/// A label of the item.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct LabelTag {
    /// What it is known by.
    pub name: LabelName,
    /// Its colour.
    pub colour: Colour,
}

/// Who holds the item, or where it stands.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "claim", rename_all = "snake_case")]
pub(in crate::ui) enum ClaimLine {
    /// A member's claim.
    Held {
        /// The holder.
        holder: PersonView,
        /// The host of the claim's session.
        host: String,
        /// When it was taken.
        since: Moment,
        /// The claim in Claims.
        href: String,
    },
    /// No claim: where the item stands in words.
    Words(&'static str),
}

/// A field of the item.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct FieldRow {
    /// The field's name.
    pub label: &'static str,
    /// Its value.
    pub value: Option<String>,
    /// What it says without one.
    pub none: &'static str,
}

/// A pull request of the item.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct PullRequestRow {
    /// The pull request.
    pub pr: PullRequestView,
    /// `open`, `merged` or `closed`.
    pub state: &'static str,
    /// The same as yw keeps it.
    #[serde(skip)]
    pub reported: PrState,
    /// The first characters of the commit it was merged as.
    pub merge_commit: Option<String>,
    /// The environments that commit reached.
    pub deployed_to: Vec<String>,
    /// Whether it conflicts with its base, as was last reported.
    pub conflicts: bool,
}

/// What a branch of the claim changes.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct BranchRow {
    /// The branch.
    pub branch: BranchView,
    /// How many paths it changes.
    pub paths: usize,
    /// Whether the list of paths was cut short.
    pub truncated: bool,
    /// The branch its pull request merges into, or would.
    pub base: String,
    /// Whether it is the branch a run of the claim works on, or would.
    pub of_run: bool,
    /// How many commits it has that the base does not; none when that was not measured.
    pub ahead: Option<u64>,
    /// How many commits the base has that it does not; none when that was not measured.
    pub behind: Option<u64>,
}

/// A piece of evidence.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct EvidenceRow {
    /// Who gave it.
    pub by: PersonView,
    /// When.
    pub at: Moment,
    /// Its first part.
    pub head: LinkedText,
    /// Its whole size in bytes.
    pub size: usize,
    /// Whether `head` is only a part of it.
    pub cut: bool,
}

/// A note.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct NoteRow {
    /// Its id.
    pub id: NoteId,
    /// Who wrote it.
    pub author: PersonView,
    /// When.
    pub at: Moment,
    /// What it says.
    pub text: LinkedText,
    /// Whether it is also posted on the item's issue.
    pub published: bool,
    /// The tracker login it was written under, when its writer there is no member.
    pub tracker_author: Option<String>,
    /// When its author last changed it.
    pub edited: Option<Moment>,
    /// Every reaction a note takes, those nobody gave it among them.
    pub reactions: Vec<ReactionRow>,
    /// Whether the reader may change and delete it.
    pub may_change: bool,
    /// Its files.
    pub files: Vec<FileRow>,
}

/// A file of the item or of a note.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct FileRow {
    /// Its id.
    pub id: FileId,
    /// What it is called.
    pub name: String,
    /// What it holds, as the API names it.
    pub kind: &'static str,
    /// Whether it is a picture a page may show.
    pub picture: bool,
    /// How many bytes it holds.
    pub size: u64,
    /// The same as a person reads it.
    pub size_words: String,
    /// Who attached it.
    pub by: PersonView,
    /// When.
    pub at: Moment,
    /// Where it is read.
    pub href: String,
    /// Whether the reader may remove it.
    pub may_remove: bool,
}

impl FileRow {
    fn of_all(files: &[NamedFile], viewer: &Viewer<'_>, now: OffsetDateTime) -> Vec<Self> {
        files
            .iter()
            .map(|NamedFile { file, by }| Self {
                id: file.id,
                name: file.name.as_str().to_owned(),
                kind: file.kind.as_str(),
                picture: file.kind.is_picture(),
                size: file.size,
                size_words: size_words(FileSize(file.size)),
                by: PersonView::of(by),
                at: moment(file.at, now),
                href: file_href(file.item, file.id),
                may_remove: file.may_remove(viewer.member, viewer.is_admin),
            })
            .collect()
    }
}

/// A reaction to a note.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct ReactionRow {
    /// Its name in the API.
    pub reaction: Reaction,
    /// What it is called.
    pub words: &'static str,
    /// The members who gave it, in the order they did.
    pub by: Vec<Handle>,
    /// Whether the reader is one of them.
    pub mine: bool,
}

/// The stage in words.
pub(super) fn stage_words(stage: Stage) -> &'static str {
    match stage {
        Stage::Open => tr_of!("a stage", "Open"),
        Stage::Claimed => tr_of!("a stage", "Claimed"),
        Stage::InReview => tr!("In review"),
        Stage::ReadyForQa => tr!("Ready for QA"),
        Stage::Closed => tr_of!("a stage", "Closed"),
    }
}

/// Every other item the page names in a row of its own; one may come twice.
pub(super) fn related(context: &ItemContext) -> impl Iterator<Item = &ItemRecord> {
    let blockers = context.waits_for.iter().map(|blocker| &blocker.item);
    (context.mentioned.values())
        .chain(&context.parent)
        .chain(&context.subtasks)
        .chain(blockers)
        .chain(&context.holds_back)
}

impl ItemPageView {
    /// The page of the item `context` describes, held by `claim` when someone holds it, as `viewer`
    /// sees it.
    pub fn of(
        context: &ItemContext,
        claim: Option<&yw_app::named::NamedClaim>,
        viewer: &Viewer<'_>,
        links: &LinkContext,
        now: OffsetDateTime,
    ) -> Self {
        let state = &context.state;
        let title = LinkedText::of(state.title.as_str(), None, links);
        let run_repo = claim.and_then(|held| run_repository(context, &held.claim, links));
        let summary = state.summary.as_str();
        Self {
            title_text: state.title.as_str().to_owned(),
            title,
            stage: stage_words(state.stage),
            qa: (context.qa.as_ref()).map(|outcome| QaRow::of(outcome, links, now)),
            ticket: TicketView::of(state.id, state.external_ref.as_ref(), links),
            claim: claim_line(state.status, claim, state.id, now),
            published: context
                .published
                .as_ref()
                .map(|issue| TicketView::of(state.id, Some(issue), links)),
            closed_in_tracker: state.closed,
            priority: state.priority.get(),
            fields: vec![
                FieldRow {
                    label: tr!("Severity"),
                    value: state.severity.map(|severity| severity.to_string()),
                    none: tr!("not set"),
                },
                FieldRow {
                    label: tr!("Module"),
                    value: state.module.as_ref().map(|name| name.as_str().to_owned()),
                    none: tr!("not set"),
                },
                FieldRow {
                    label: tr!("Environment"),
                    value: state
                        .environment
                        .as_ref()
                        .map(|name| name.as_str().to_owned()),
                    none: tr!("not set"),
                },
                FieldRow {
                    label: tr!("Work type"),
                    value: state
                        .work_type
                        .as_ref()
                        .map(|name| name.as_str().to_owned()),
                    none: tr!("not set"),
                },
                FieldRow {
                    label: tr!("Tracker status"),
                    value: state.source_status.as_ref().map(ToString::to_string),
                    none: tr!("none reported"),
                },
                FieldRow {
                    label: tr!("Repository"),
                    value: repository(&state.repository),
                    none: tr!("none named"),
                },
            ],
            labels: Vec::new(),
            areas: state.areas_hint.iter().map(AreaView::of).collect(),
            created_by: PersonView::of(&context.created_by),
            tracker_author: state.tracker_author.as_ref().map(ToString::to_string),
            created: moment(state.created_at, now),
            summary: (!summary.is_empty()).then(|| LinkedText::of(summary, None, links)),
            files: FileRow::of_all(&context.files, viewer, now),
            holds: state
                .holds
                .iter()
                .map(|hold| HoldRow::of(hold, links, now))
                .collect(),
            parent: context
                .parent
                .as_ref()
                .map(|parent| RelatedRow::of(parent, links)),
            subtask_count: context.subtask_count.map(SubtaskCountView::of),
            subtasks: context
                .subtasks
                .iter()
                .map(|part| RelatedRow::of(part, links))
                .collect(),
            waits_for: context
                .waits_for
                .iter()
                .map(|blocker| BlockerRow::of(blocker, links))
                .collect(),
            holds_back: context
                .holds_back
                .iter()
                .map(|waiting| RelatedRow::of(waiting, links))
                .collect(),
            links: context
                .links
                .iter()
                .map(|link| LinkRow::of(link, state.id, &context.mentioned, links))
                .collect(),
            pull_requests: context
                .computed
                .pull_requests
                .iter()
                .map(|reported| PullRequestRow::of(reported, links))
                .collect(),
            branches: context
                .computed
                .footprints
                .iter()
                .map(|footprint| BranchRow::of(footprint, run_repo, links))
                .collect(),
            evidence: context
                .evidence
                .iter()
                .map(|given| EvidenceRow::of(given, links, now))
                .collect(),
            notes: context
                .notes
                .iter()
                .map(|named| NoteRow::of(named, viewer, links, now))
                .collect(),
            notes_left_out: context.notes_left_out,
            history: None,
        }
    }

    /// The page with the labels the item has, of all those of its project.
    #[must_use]
    pub fn with_labels(self, has: &BTreeSet<LabelName>, all: Vec<KeptLabel>) -> Self {
        Self {
            labels: (all.into_iter())
                .map(|KeptLabel { label, .. }| label)
                .filter(|label| has.contains(&label.name))
                .map(|Label { name, colour }| LabelTag { name, colour })
                .collect(),
            ..self
        }
    }

    /// The page with its history.
    #[must_use]
    pub fn with_history(self, history: HistoryView) -> Self {
        Self {
            history: Some(history),
            ..self
        }
    }
}

/// Who holds the item, or where its claim state leaves it.
fn claim_line(
    status: ItemStatus,
    claim: Option<&yw_app::named::NamedClaim>,
    item: ItemId,
    now: OffsetDateTime,
) -> ClaimLine {
    match claim {
        Some(held) => ClaimLine::Held {
            holder: PersonView::of(&held.holder),
            host: held.claim.host.to_string(),
            since: moment(held.claim.claimed_at, now),
            href: format!("/ui/claims/{item}"),
        },
        None => ClaimLine::Words(match status {
            ItemStatus::Open => tr!("Not claimed"),
            ItemStatus::Claimed => tr_of!("a stage", "Claimed"),
            ItemStatus::Done => tr_of!("an item", "Done"),
            ItemStatus::Dropped => tr_of!("an item", "Dropped"),
        }),
    }
}

/// The repository an item belongs to, in words.
fn repository(repository: &ItemRepository) -> Option<String> {
    match repository {
        ItemRepository::Listed(repo) => Some(repo.to_string()),
        ItemRepository::Unlisted(remote) => Some(remote.to_string()),
        ItemRepository::Unnamed => None,
    }
}

impl PullRequestRow {
    /// Its state as a person reads it.
    pub fn state_words(&self) -> &'static str {
        match self.reported {
            PrState::Open => tr_of!("a pull request", "open"),
            PrState::Merged => tr_of!("a pull request", "merged"),
            PrState::Closed => tr_of!("a pull request", "closed"),
        }
    }

    /// The row of a pull request with the state last reported of it.
    pub fn of(reported: &ReportedPr, links: &LinkContext) -> Self {
        Self {
            pr: PullRequestView::of(&reported.pr, None, None, links),
            state: match reported.state {
                PrState::Open => "open",
                PrState::Merged => "merged",
                PrState::Closed => "closed",
            },
            reported: reported.state,
            merge_commit: reported.merge_commit.as_ref().map(short),
            deployed_to: reported
                .deployed_to
                .iter()
                .map(ToString::to_string)
                .collect(),
            conflicts: reported.merges_cleanly == Some(false),
        }
    }
}

/// The repository a run of `claim` works in, or would: that of the pull request its work waits in, and before
/// there is one, the only one the claim names a branch in. With branches in several, nothing here
/// says which is the run's.
fn run_repository<'a>(
    context: &ItemContext,
    claim: &'a Claim,
    links: &'a LinkContext,
) -> Option<&'a RepoId> {
    if let Some(pull) = context.computed.open_pull(&claim.state) {
        return links.repo_of(pull);
    }
    let mut named = claim.branches.keys();
    named.next().filter(|_| named.next().is_none())
}

impl BranchRow {
    fn of(footprint: &Footprint, run_repo: Option<&RepoId>, links: &LinkContext) -> Self {
        Self {
            branch: BranchView::of(&footprint.repo, &footprint.branch, links),
            paths: footprint.path_count,
            truncated: footprint.truncated,
            base: footprint.base.branch.to_string(),
            of_run: run_repo == Some(&footprint.repo),
            ahead: footprint.distance.map(|apart| apart.ahead),
            behind: footprint.distance.map(|apart| apart.behind),
        }
    }
}

impl EvidenceRow {
    fn of(given: &EvidenceExcerpt, links: &LinkContext, now: OffsetDateTime) -> Self {
        Self {
            by: PersonView::of(&given.by),
            at: moment(given.at, now),
            head: LinkedText::of(&given.head, None, links),
            size: given.size,
            cut: given.size > given.head.len(),
        }
    }
}

impl NoteRow {
    fn of(
        named: &NamedNote,
        viewer: &Viewer<'_>,
        links: &LinkContext,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            id: named.note.id,
            author: PersonView::of(&named.author),
            at: moment(named.note.at, now),
            text: LinkedText::of(named.note.text.as_str(), None, links),
            published: named.note.publish,
            tracker_author: named.note.tracker_author.as_ref().map(ToString::to_string),
            edited: named.note.edited_at.map(|at| moment(at, now)),
            reactions: Reaction::ALL
                .into_iter()
                .map(|reaction| ReactionRow::of(reaction, named, viewer))
                .collect(),
            may_change: named.note.may_change(viewer.member, named.origin),
            files: FileRow::of_all(&named.files, viewer, now),
        }
    }
}

impl ReactionRow {
    fn of(reaction: Reaction, named: &NamedNote, viewer: &Viewer<'_>) -> Self {
        let by = (named.reactions.iter())
            .find(|(given, _)| *given == reaction)
            .map(|(_, by)| by.clone())
            .unwrap_or_default();
        Self {
            reaction,
            words: reaction_words(reaction),
            mine: by.contains(viewer.handle),
            by,
        }
    }
}

/// What a reaction is called.
fn reaction_words(reaction: Reaction) -> &'static str {
    match reaction {
        Reaction::Agree => tr!("Agree"),
        Reaction::Done => tr_of!("a reaction", "Done"),
        Reaction::Looking => tr!("Looking"),
        Reaction::Thanks => tr!("Thanks"),
    }
}

#[cfg(test)]
mod tests;
