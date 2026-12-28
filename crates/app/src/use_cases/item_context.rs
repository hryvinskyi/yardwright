//! An item as an agent reads it: its fields, holds, links, evidence, files and newest notes, and what yw
//! computes about it, in an answer whose notes fit the budget the reader gives.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::dependency::DependencySource;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, NoteId};
use yw_domain::item::{
    ExternalRef, FilePlace, ItemState, Link, Note, NoteOrigin, Reaction, Subtask, SubtaskCount,
};
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::run::order::ItemDigest;
use yw_domain::settings::TrackerSettings;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::evidence::digest_of_item;
use crate::item_facts::{ComputedLinks, PrState};
use crate::named::{NamedFile, Names};
use crate::ports::Store;
use crate::records::{GivenReaction, ItemRecord, StoredNote};
use crate::use_cases::common::tracked_pull;
use crate::use_cases::qa_outcomes::{NamedQaOutcome, outcomes_on};
use crate::work::Work;

/// The most bytes of one piece of evidence the context shows.
pub const EVIDENCE_HEAD: usize = 1_000;

/// Which item to read, and how many bytes of note text the answer may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemContextInput {
    /// The item.
    pub item: ItemId,
    /// The bytes of note text the answer may hold at most.
    pub notes_budget: usize,
}

/// An item as an agent reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemContext {
    /// Its fields, stage, reference, summary and holds.
    pub state: ItemState,
    /// The handle of the member who created it.
    pub created_by: Handle,
    /// The tracker's page for it.
    pub link: Option<String>,
    /// The issue yw writes the item to, when its reference names one of a repository the project
    /// tracks.
    pub published: Option<ExternalRef>,
    /// The item it is part of.
    pub parent: Option<ItemRecord>,
    /// What is part of it, in queue order.
    pub subtasks: Vec<ItemRecord>,
    /// How many of its subtasks are done; `None` when there is none to count.
    pub subtask_count: Option<SubtaskCount>,
    /// What it is blocked by, finished items among them, ordered by id.
    pub waits_for: Vec<Blocker>,
    /// What is blocked by it, ordered by id.
    pub holds_back: Vec<ItemRecord>,
    /// Every link from or to it, in the order they were recorded.
    pub links: Vec<Link>,
    /// The other items its links and its holds name, by id.
    pub mentioned: BTreeMap<ItemId, ItemRecord>,
    /// The evidence given on it, in the order it was given.
    pub evidence: Vec<EvidenceExcerpt>,
    /// The files that stand on the item itself, in the order they were attached.
    pub files: Vec<NamedFile>,
    /// Its newest notes, newest first, as many as the budget holds.
    pub notes: Vec<NamedNote>,
    /// How many older notes the budget left out.
    pub notes_left_out: usize,
    /// Its pull requests and footprints.
    pub computed: ComputedLinks,
    /// Whether the reader follows it.
    pub following: bool,
    /// What the last check of its work came to, when it was checked.
    pub qa: Option<NamedQaOutcome>,
}

impl ItemContext {
    /// The digest of what the item says to do now, by which a run is asked for on what was read.
    ///
    /// # Errors
    /// [`AppError::Store`] when what the item says cannot be put into its digest.
    pub fn digest(&self) -> Result<ItemDigest, AppError> {
        digest_of_item(&self.state, self.files.iter().map(|named| &named.file))
    }
}

/// An item that another one is blocked by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocker {
    /// The item.
    pub item: ItemRecord,
    /// Who recorded that the other waits for it.
    pub source: DependencySource,
}

/// The start of a piece of evidence, and its whole size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceExcerpt {
    /// The handle of the member who gave it.
    pub by: Handle,
    /// When.
    pub at: OffsetDateTime,
    /// Its first [`EVIDENCE_HEAD`] bytes at most, cut before a character they would split.
    pub head: String,
    /// Its whole size in bytes.
    pub size: usize,
}

/// A note with its author's handle and the reactions to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedNote {
    /// The note.
    pub note: Note,
    /// How it got into the project.
    pub origin: NoteOrigin,
    /// The handle of its author.
    pub author: Handle,
    /// Each reaction somebody gave it, with the handles of those who did, in the order they did.
    pub reactions: Vec<(Reaction, Vec<Handle>)>,
    /// Its files, in the order they were attached.
    pub files: Vec<NamedFile>,
}

/// Reads one item of the caller's project as an agent reads it.
pub struct GetItemContext {
    store: Arc<dyn Store>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl GetItemContext {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// The item's context.
    ///
    /// # Errors
    /// [`AppError::NotFound`] when the project has no such item; [`AppError::Store`] when the store
    /// fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: ItemContextInput,
    ) -> Result<ItemContext, AppError> {
        let project = actor.project;
        let id = input.item;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let state = work
            .item_state(project, id)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(id)))?;
        let subtasks: Vec<Subtask> = work
            .subtasks(project)
            .await?
            .into_iter()
            .filter(|part| part.parent == id)
            .collect();
        let edges = work.dependencies(project).await?;
        let parts: Vec<ItemId> = subtasks.iter().map(|part| part.item).collect();
        let blockers: Vec<(ItemId, DependencySource)> = edges
            .iter()
            .filter(|edge| edge.item == id)
            .map(|edge| (edge.blocked_by, edge.source))
            .collect();
        let waiting: Vec<ItemId> = edges
            .iter()
            .filter(|edge| edge.blocked_by == id)
            .map(|edge| edge.item)
            .collect();
        let links = work.links_of(project, id).await?;
        let mentioned: BTreeSet<ItemId> = links
            .iter()
            .map(|link| if link.from == id { link.to } else { link.from })
            .chain(state.holds.iter().filter_map(|hold| hold.kind.waits_for()))
            .collect();
        let related: BTreeSet<ItemId> = parts
            .iter()
            .chain(&waiting)
            .copied()
            .chain(blockers.iter().map(|(blocker, _)| *blocker))
            .chain(state.parent)
            .chain(mentioned.iter().copied())
            .collect();
        let related: BTreeMap<ItemId, ItemRecord> = work
            .items_of(project, &related)
            .await?
            .into_iter()
            .map(|item| (item.id, item))
            .collect();
        let named = |ids: &[ItemId]| -> Vec<ItemRecord> {
            ids.iter()
                .filter_map(|id| related.get(id).cloned())
                .collect()
        };
        let given = work.evidence_given(project, id).await?;
        let notes = work.notes_of(project, id).await?;
        let reactions = work.reactions_of(project, id).await?;
        let files = work.files_of(project, id).await?;
        let following = work.follows(project, id, actor.member).await?;
        let mut computed = work.computed_links(project, id).await?;
        for reported in &mut computed.pull_requests {
            if reported.state == PrState::Open {
                reported.merges_cleanly = work.pr_mergeable(project, &reported.pr).await?;
            }
            let Some((repo, number)) = tracked_pull(&reported.pr) else {
                continue;
            };
            let Some(commit) = work
                .tracker_pull_items(project, &repo, number)
                .await?
                .into_iter()
                .find_map(|pull| pull.merge_commit)
            else {
                continue;
            };
            reported.deployed_to = work.tracker_reached(project, &repo, &commit).await?;
            reported.merge_commit = Some(commit);
        }
        let qa = outcomes_on(&mut work, &BTreeSet::from([id]))
            .await?
            .remove(&id);
        let document = work.settings(project).await?.unwrap_or_default();
        let published = TrackerSettings::from_document(&document)
            .map_err(AppError::StoredSettings)?
            .and_then(|tracker| {
                tracker
                    .publication(state.external_ref.as_ref())
                    .issue()
                    .cloned()
            });
        let names = Names::load(&mut work).await?;
        let files_at = |place: FilePlace| -> Result<Vec<NamedFile>, AppError> {
            let there = files.iter().filter(|file| file.place == place);
            there.map(|file| names.file(file.clone())).collect()
        };
        let (notes, notes_left_out) = newest_within(notes, input.notes_budget);
        let notes = notes
            .into_iter()
            .map(|stored| {
                Ok(NamedNote {
                    author: names.handle(stored.note.by)?,
                    reactions: reactions_to(stored.note.id, &reactions, &names)?,
                    files: files_at(FilePlace::Note(stored.note.id))?,
                    origin: stored.origin(),
                    note: stored.note,
                })
            })
            .collect::<Result<_, AppError>>()?;
        let evidence = given
            .into_iter()
            .map(|given| {
                let text = given.text.as_str();
                Ok(EvidenceExcerpt {
                    by: names.handle(given.by)?,
                    at: given.at,
                    head: head(text).to_owned(),
                    size: text.len(),
                })
            })
            .collect::<Result<_, AppError>>()?;
        Ok(ItemContext {
            created_by: names.handle(state.created_by)?,
            link: state
                .external_ref
                .as_ref()
                .and_then(|reference| self.ref_schemes.link(reference)),
            published,
            parent: state.parent.and_then(|id| related.get(&id).cloned()),
            subtasks: named(&parts),
            subtask_count: SubtaskCount::of(&subtasks),
            waits_for: blockers
                .iter()
                .filter_map(|(id, source)| {
                    let item = related.get(id)?.clone();
                    Some(Blocker {
                        item,
                        source: *source,
                    })
                })
                .collect(),
            holds_back: named(&waiting),
            state,
            mentioned: mentioned
                .iter()
                .filter_map(|id| Some((*id, related.get(id)?.clone())))
                .collect(),
            links,
            evidence,
            files: files_at(FilePlace::Item)?,
            notes,
            notes_left_out,
            computed,
            following,
            qa,
        })
    }
}

/// The newest notes whose text fits `budget` bytes together, newest first, and how many are left
/// out. The notes are taken newest first and the first that does not fit ends the list, so an
/// older note is never shown while a newer one is not.
fn newest_within(newest_first: Vec<StoredNote>, budget: usize) -> (Vec<StoredNote>, usize) {
    let total = newest_first.len();
    let mut left = budget;
    let shown: Vec<StoredNote> = newest_first
        .into_iter()
        .take_while(
            |stored| match left.checked_sub(stored.note.text.as_str().len()) {
                Some(rest) => {
                    left = rest;
                    true
                }
                None => false,
            },
        )
        .collect();
    let left_out = total - shown.len();
    (shown, left_out)
}

/// The reactions among `given` that are to `note`, in the order reactions are shown, each with who
/// gave it. One that nobody gave is left out.
fn reactions_to(
    note: NoteId,
    given: &[GivenReaction],
    names: &Names,
) -> Result<Vec<(Reaction, Vec<Handle>)>, AppError> {
    let mut shown = Vec::new();
    for reaction in Reaction::ALL {
        let by = given
            .iter()
            .filter(|one| one.note == note && one.reaction == reaction)
            .map(|one| names.handle(one.by))
            .collect::<Result<Vec<Handle>, AppError>>()?;
        if !by.is_empty() {
            shown.push((reaction, by));
        }
    }
    Ok(shown)
}

/// The first [`EVIDENCE_HEAD`] bytes of `text` at most, cut before a character they would split.
fn head(text: &str) -> &str {
    if text.len() <= EVIDENCE_HEAD {
        return text;
    }
    let mut end = EVIDENCE_HEAD;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests;
