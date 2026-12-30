//! Taking a published commit as the ground of the local files, so that only those are read that differ.

use std::collections::HashMap;

use serde::Serialize;
use yw_client::ClientError;
use yw_code_graph::{
    Error, Graph, History, Over, PublishedState, RestoreError, Synchronised, View,
};
use yw_code_model::publication::{Generation, Pointer, Target};
use yw_code_model::snapshot::{Layer, Revision, Version};
use yw_domain::repo::RepoId;
use yw_secret::model::shown;

use super::nearest::nearest;
use super::{Ours, Team, patiently};
use crate::cli::RestoreCode;
use crate::commands::code::{failure, telling};
use crate::failure::{Failure, sentence};
use crate::output::Printer;

/// What a restoring came to, and what is known of the working files now.
#[derive(Debug, Serialize)]
pub struct Restoring {
    pub repository: RepoId,
    /// The branch, or the base of one, that was looked at.
    pub target: Target,
    #[serde(flatten)]
    pub outcome: Outcome,
    /// What bringing the working files up to date did.
    pub local: Synchronised,
}

#[derive(Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    /// The working files lie on a published commit.
    Restored {
        /// Whether they did so before.
        was_there: bool,
        restored: Over,
    },
    /// No published commit is one that the checkout lies on.
    Unavailable {
        /// The commit that is published now; none when nothing is.
        #[serde(skip_serializing_if = "Option::is_none")]
        available: Option<Available>,
    },
}

/// A published commit that was not taken by itself.
#[derive(Debug, Serialize)]
pub struct Available {
    pub revision: Revision,
    pub generation: u64,
    /// Whether this clone has the commit, so that it can be asked for.
    pub is_here: bool,
}

/// Restores the published commit that the checkout lies on, and brings the working files up to date.
///
/// # Errors
/// A [`Failure`] when the server cannot be asked, or a snapshot is not what it says it is. What was
/// restored before stays then.
pub fn restore(
    args: &RestoreCode,
    graph: &Graph,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    if !graph.is_kept() {
        return Err(Failure::refused(
            "nothing_kept",
            "Nothing was restored: nothing is kept of this checkout, because by the records of this machine nobody holds this worktree. Take it with yw worktree take, and restore then.",
        ));
    }
    let team = Team::connect(env, printer)?;
    let ours = team.ours()?;
    if !ours.entry.readable {
        return Err(Failure::refused(
            "no_code_graph",
            format!(
                "The code graph of {} is not open to you. An admin says in the settings who reads it.",
                ours.entry.repository
            ),
        ));
    }
    let history = graph.history();
    let name = args.rev.as_deref().unwrap_or("HEAD");
    let commit = history.revision(name).map_err(failure)?;
    let branch = args.target.as_ref().unwrap_or(&ours.default);
    let target = Target::Branch(branch.to_string());
    let published = ours.entry.target(&target);
    let near = match published {
        Some(published) => nearest(history, published, &commit).map_err(failure)?,
        None => None,
    };
    let (outcome, local) = match near {
        Some(generation) => taken(&team, &ours, graph, &target, generation)?,
        None => {
            let available = published.map(|published| available(history, &published.pointer));
            let local = graph.synchronise(&View::Working).map_err(failure)?;
            let available = available.transpose()?;
            (Outcome::Unavailable { available }, local)
        }
    };
    let done = Restoring {
        repository: ours.entry.repository.clone(),
        target,
        outcome,
        local,
    };
    printer.show_foreign(&done, || telling::restoring(&done));
    Ok(())
}

fn available(history: History<'_>, now: &Pointer) -> Result<Available, Failure> {
    Ok(Available {
        revision: now.revision.clone(),
        generation: now.generation,
        is_here: history.holds(&now.revision).map_err(failure)?,
    })
}

/// Takes a generation, unless the working files lie on it already.
fn taken(
    team: &Team,
    ours: &Ours,
    graph: &Graph,
    target: &Target,
    generation: &Generation,
) -> Result<(Outcome, Synchronised), Failure> {
    let published = PublishedState {
        target: target.clone(),
        version: Version {
            repository: ours.name.clone(),
            revision: generation.revision.clone(),
            layer: Layer::Published {
                generation: generation.number,
            },
            snapshot: generation.snapshot,
            built_at: generation.built_at.clone(),
        },
    };
    let before = graph.over(&View::Working).map_err(failure)?;
    let was_there = before.is_some_and(|before| before.published == published);
    if !was_there {
        let client = &team.connection.client;
        let repository = &ours.entry.repository;
        let snapshot = &generation.snapshot;
        let manifest = team.wait(patiently(|| client.snapshot(repository, snapshot)))?;
        let files = &team.files;
        let fetched = graph.restore(&published, manifest, |kind, after| {
            team.answer(patiently(|| {
                files.pack_of_snapshot(repository, snapshot, kind, after)
            }))
        });
        fetched.map_err(|error| unrestored(team, &published, error))?;
    }
    let local = graph.synchronise(&View::Working).map_err(failure)?;
    let restored = graph.over(&View::Working).map_err(failure)?;
    let restored = restored.ok_or_else(|| failure(Error::Moved))?;
    Ok((
        Outcome::Restored {
            was_there,
            restored,
        },
        local,
    ))
}

fn unrestored(
    team: &Team,
    published: &PublishedState,
    error: RestoreError<ClientError>,
) -> Failure {
    match error {
        RestoreError::Fetch(error) => team.connection.failed(error),
        RestoreError::Untrusted(distrust) => {
            let reason = shown(&distrust.to_string());
            Failure::refused(
                "snapshot_refused",
                format!(
                    "Nothing was restored: the published graph of {} is not taken, because of this: {} The questions go on with what this machine reads itself. Whoever published it should publish it again.",
                    published.version.revision,
                    sentence(&reason)
                ),
            )
        }
        RestoreError::Unkept(error) => {
            Failure::config("code_graph", sentence(&shown(&error.to_string())))
        }
        RestoreError::Graph(error) => failure(error),
    }
}
