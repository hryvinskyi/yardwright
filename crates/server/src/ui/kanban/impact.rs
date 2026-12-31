//! `GET /ui/api/kanban/items/{id}/impact`: what the branches of an item's claim change and whom that
//! reaches, out of the graphs of code that the team published.

mod view;

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use futures_util::future::try_join_all;
use serde::Deserialize;

use yw_app::Actor;
use yw_code_model::publication::{Generation, Target};
use yw_code_model::snapshot::Revision;
use yw_code_team::{
    Across, Before, CodeError, EngineError, ImpactAsk, MOST_BYTES, RepositoryEntry, TargetEntry,
    publish_command,
};
use yw_domain::radar::BranchName;

use crate::auth::Authed;
use crate::code_answer::CodeAnswer;
use crate::code_graphs::{CodeGraphs, Graphs};
use crate::error::ApiError;
use crate::fields::{item_in_path, parse};
use crate::http::AppState;
use crate::routes::code::questions::{USUAL_DEPTH, USUAL_LIMIT};
use crate::ui::language::stop_words;
use crate::ui::links::{BranchView, LinkContext};

use super::on_the_board;
use view::{BranchPart, Compared, ImpactView, RevisionView, Told};

/// The query of the route.
#[derive(Deserialize)]
pub struct ImpactQuery {
    /// The revisions to show, with commas between them. Each branch is shown at the one that is
    /// published on it, and at its newest when none is.
    revision: Option<String>,
}

/// Tells what each branch of an item's live claim affects. The default branch of a repository is not one
/// of them: it left no other branch that it could be compared with. Without a branch in a repository that
/// has a graph the member reads, the answer is only that there is nothing to look into.
///
/// # Errors
/// `not_found` for an address that names no item of the project; `invalid_request` for a revision that
/// cannot be read; `code_graph_unavailable` when the file of the graphs cannot be used; `code_graph_busy`;
/// `question_stopped` for an answer that is too large; the answer for a use case's failure.
pub async fn impact(
    State(state): State<AppState>,
    Authed(actor): Authed,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<ImpactQuery>, QueryRejection>,
    headers: HeaderMap,
) -> Result<CodeAnswer<Json<ImpactView>>, ApiError> {
    let Path(segment) = path?;
    let id = item_in_path(&segment)?;
    let Query(query) = query?;
    let asked = revisions(query.revision.as_deref())?;
    let item = state.app.get_item.execute(&actor, id).await?;
    let none = |headers| Ok(CodeAnswer::new(Json(ImpactView::None), headers));
    let graphs = match &state.code {
        CodeGraphs::Off => return none(headers),
        CodeGraphs::Unusable | CodeGraphs::On(_) => state.code.graphs()?,
    };
    let me = state.app.me.execute(&actor).await?;
    let (now, stale_after) = (state.clock.now(), me.settings.stale_after());
    let claim = item.claim.map(|named| named.claim);
    let Some(claim) = claim.filter(|claim| claim.is_live(now, stale_after)) else {
        return none(headers);
    };
    let catalogue = graphs.catalog.execute(&actor).await?;
    let branches: Vec<Published<'_>> = (claim.branches.iter())
        .filter_map(|(repo, recorded)| {
            let mut entries = catalogue.repositories.iter();
            let entry = entries.find(|entry| entry.repository == *repo)?;
            let has_graph = entry.readable && !entry.targets.is_empty();
            let is_default = recorded.branch == entry.branch.name;
            (has_graph && !is_default).then(|| Published::of(entry, &recorded.branch, &asked))
        })
        .collect();
    if branches.is_empty() {
        return none(headers);
    }

    let status = state.app.status.execute(&actor).await?;
    let links = LinkContext::new(
        me.settings,
        state.ref_schemes.clone(),
        state.forges.clone(),
        on_the_board(&status),
    );
    let is_there = |revision: &&Revision| {
        branches
            .iter()
            .any(|one| one.generation_of(revision).is_some())
    };
    let gone = asked.iter().filter(|one| !is_there(one)).cloned().collect();
    let parts = branches.iter().map(|one| one.told(graphs, &actor, &links));
    let branches = try_join_all(parts).await?;
    let told = ImpactView::Told { gone, branches };
    Ok(CodeAnswer::new(Json(told), headers))
}

/// The revisions that the query names.
fn revisions(text: Option<&str>) -> Result<BTreeSet<Revision>, ApiError> {
    let names = text.into_iter().flat_map(|text| text.split(','));
    names
        .map(|name| parse("revision", name, Revision::parse))
        .collect()
}

/// A branch of the claim, in a repository that the member reads.
struct Published<'a> {
    entry: &'a RepositoryEntry,
    branch: &'a BranchName,
    /// What is published on it, if anything is.
    target: Option<&'a TargetEntry>,
    /// The generation to show.
    shown: Option<&'a Generation>,
}

impl<'a> Published<'a> {
    fn of(entry: &'a RepositoryEntry, branch: &'a BranchName, asked: &BTreeSet<Revision>) -> Self {
        let named = Target::Branch(branch.to_string());
        let target = entry.targets.iter().find(|target| target.target == named);
        let mut one = Self {
            entry,
            branch,
            target,
            shown: None,
        };
        let mut chosen = asked
            .iter()
            .filter_map(|revision| one.generation_of(revision));
        one.shown = chosen.next().or_else(|| one.newest());
        one
    }

    /// The generation that the branch names now.
    fn newest(&self) -> Option<&'a Generation> {
        let target = self.target?;
        let mut generations = target.generations.iter();
        generations.find(|one| one.number == target.pointer.generation)
    }

    /// What is published of a revision on this branch.
    fn generation_of(&self, revision: &Revision) -> Option<&'a Generation> {
        let mut generations = self.target?.generations.iter();
        generations.find(|one| one.revision == *revision)
    }

    /// The revisions to choose from, each once, the newest first.
    fn revisions(&self) -> Vec<RevisionView> {
        let newest = self.newest().map(|one| &one.revision);
        let generations = self
            .target
            .into_iter()
            .flat_map(|target| &target.generations);
        let mut seen = BTreeSet::new();
        generations
            .filter(|one| seen.insert(&one.revision))
            .map(|one| RevisionView {
                revision: one.revision.clone(),
                base: one.base.clone(),
                current: Some(&one.revision) == newest,
            })
            .collect()
    }

    async fn told(
        &self,
        graphs: &Graphs,
        actor: &Actor,
        links: &LinkContext,
    ) -> Result<BranchPart, ApiError> {
        let told = match self.shown {
            Some(generation) => self.compared(graphs, actor, links, generation).await?,
            None => Told::Unpublished {
                command: publish_command(self.branch),
            },
        };
        let repository = self.entry.repository.clone();
        Ok(BranchPart {
            branch: BranchView::of(&repository, self.branch, links),
            repository,
            revisions: self.revisions(),
            told,
        })
    }

    async fn compared(
        &self,
        graphs: &Graphs,
        actor: &Actor,
        links: &LinkContext,
        generation: &Generation,
    ) -> Result<Told, ApiError> {
        let repository = &self.entry.repository;
        let ask = ImpactAsk {
            repository: repository.clone(),
            branch: self.branch.clone(),
            revision: Some(generation.revision.clone()),
            base: None,
            // Every other repository that the member reads, at its default branch.
            across: Some(Across::new()),
            depth: USUAL_DEPTH,
            limit: USUAL_LIMIT,
            bytes: MOST_BYTES,
            more: None,
        };
        let told = match graphs.impact.execute(actor, ask).await {
            Ok(told) => told,
            Err(CodeError::Engine(EngineError::Stopped(reason))) => {
                return Ok(Told::Stopped {
                    revision: generation.revision.clone(),
                    limit: stop_words(reason),
                });
            }
            Err(error) => return Err(error.into()),
        };
        Ok(match (told.before, told.impact) {
            (Before::Missing(missing), _) => Told::NoBase {
                revision: told.actual.revision,
                base: missing.revision,
                command: missing.command,
            },
            // The settings name this branch as the default one since the catalogue was read.
            (Before::DefaultBranch, _) => Told::NoBase {
                revision: told.actual.revision,
                base: None,
                command: None,
            },
            (Before::Compared { .. }, Some(answer)) => {
                let related = told.related.unwrap_or_default();
                Told::Compared(Box::new(Compared::of(repository, answer, related, links)))
            }
            (Before::Compared { .. }, None) => return Err(ApiError::internal()),
        })
    }
}
