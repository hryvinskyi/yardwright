//! What is published of a checkout, beside what is kept of it here. The server is a help and never a
//! condition: when it is slow, away, old or closed, nothing of it is told.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::time::timeout;
use yw_client::api::{CodePublication, CodeRepository, CodeTarget, DefaultBranch};
use yw_client::credentials::{CredentialKey, ReadMode, TokenLookup};
use yw_client::{Client, ClientOptions};
use yw_code_graph::{Distance, Graph, Order};
use yw_code_model::publication::{Moment, Target};
use yw_code_model::reader::Coverage;
use yw_code_model::snapshot::Revision;
use yw_domain::repo::RepoId;

use super::nearest::nearest;
use super::{context, runtime};
use crate::commands::code::failure;
use crate::failure::Failure;
use crate::output::Printer;

/// How long the server is waited for in all.
const PATIENCE: Duration = Duration::from_secs(2);

/// What is published of the repository of a checkout.
#[derive(Debug, Serialize)]
pub struct Published {
    pub repository: RepoId,
    /// The default branch.
    pub branch: DefaultBranch,
    /// Where it stands; none when nothing is published of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<Now>,
    /// The publications that have not ended.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub publications: Vec<CodePublication>,
}

/// The published commit of a branch, seen from `HEAD`.
#[derive(Debug, Serialize)]
pub struct Now {
    pub revision: Revision,
    pub generation: u64,
    /// When it was published.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<Moment>,
    pub coverage: Coverage,
    /// How `HEAD` stands to it.
    pub head: Order,
    /// How many commits each of the two has that the other does not have.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commits: Option<Distance>,
}

/// A published commit that would have saved reading files.
#[derive(Debug, Serialize)]
pub struct Saving {
    pub revision: Revision,
    /// How many files would have been left to read at most.
    pub differing: u64,
}

/// What is published of the checkout; none when the server does not say so in time.
///
/// # Errors
/// A [`Failure`] when Git does not answer.
pub fn seen(
    graph: &Graph,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<Option<Published>, Failure> {
    // Who does not read the graph is not told enough of it.
    let Some(entry) = asked(env, printer).filter(|entry| entry.readable) else {
        return Ok(None);
    };
    let now = match of_default(&entry) {
        Some(target) => now(graph, target)?,
        None => None,
    };
    Ok(Some(Published {
        repository: entry.repository,
        branch: entry.branch,
        now,
        publications: entry.publications,
    }))
}

/// The published commit that would have saved reading files, when so many were read; none when it would
/// have saved nothing, or the server does not say so in time.
///
/// # Errors
/// A [`Failure`] when Git does not answer.
pub fn saving(
    graph: &Graph,
    env: &HashMap<String, String>,
    printer: Printer,
    parsed: u64,
) -> Result<Option<Saving>, Failure> {
    if parsed == 0 {
        return Ok(None);
    }
    let entry = asked(env, printer);
    let Some(target) = entry.as_ref().and_then(of_default) else {
        return Ok(None);
    };
    let history = graph.history();
    // Before the first commit nothing published can lie under the files.
    let Ok(head) = history.revision("HEAD") else {
        return Ok(None);
    };
    let Some(generation) = nearest(history, target, &head).map_err(failure)? else {
        return Ok(None);
    };
    let differing = history.files_since(&generation.revision).map_err(failure)?;
    Ok((parsed > differing).then(|| Saving {
        revision: generation.revision.clone(),
        differing,
    }))
}

fn of_default(entry: &CodeRepository) -> Option<&CodeTarget> {
    entry.target(&Target::Branch(entry.branch.name.to_string()))
}

fn now(graph: &Graph, target: &CodeTarget) -> Result<Option<Now>, Failure> {
    let Some(generation) = target.now() else {
        return Ok(None);
    };
    let (head, commits) = graph.standing(&generation.revision).map_err(failure)?;
    Ok(Some(Now {
        revision: generation.revision.clone(),
        generation: generation.number,
        at: target.moves.first().map(|last| last.at),
        coverage: generation.coverage.clone(),
        head,
        commits,
    }))
}

/// The repository of the checkout in the catalogue. The checkout says which one it is, and nothing is
/// asked of anybody: a token that needs a person to be read is none.
fn asked(env: &HashMap<String, String>, printer: Printer) -> Option<CodeRepository> {
    let began = Instant::now();
    let options = ClientOptions {
        connect_timeout: PATIENCE,
        timeout: PATIENCE,
        ..ClientOptions::default()
    };
    let context = context(env, printer, options).ok()?;
    let checkout = context.checkout().ok()??;
    let key = CredentialKey {
        server: checkout.config().server.clone(),
        project: checkout.config().project.clone(),
    };
    let credentials = context.credentials().ok()?;
    let token = match credentials.token(&key, ReadMode::Hook).ok()? {
        TokenLookup::Found { token, .. } => token,
        TokenLookup::Missing | TokenLookup::StoreUnavailable => return None,
    };
    let runtime = runtime().ok()?;
    let answered = runtime.block_on(async {
        let client = Client::new(key.server, token, options).ok()?;
        let left = PATIENCE.saturating_sub(began.elapsed());
        timeout(left, client.code_catalogue()).await.ok()
    });
    // Looking up a name goes on after nobody waits for it, and dropping the runtime would.
    runtime.shutdown_background();
    let catalogue = answered?
        .inspect_err(|error| tracing::debug!(%error, "what is published is not known"))
        .ok()?;
    let mut repositories = catalogue.repositories.into_iter();
    repositories.find(|one| one.repository == checkout.named_repo())
}
