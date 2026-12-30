//! Questions to published code. They need no checkout.

use std::collections::HashMap;
use std::future::Future;

use yw_client::ClientError;
use yw_client::api::{BranchImpact, ExploreCode, ImpactOfBranch, TeamAnswer};
use yw_code_model::answer::{Continuation, Exploration};
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;

use super::Team;
use super::repository::read_as;
use crate::cli::Walk;
use crate::commands::check::settings_of;
use crate::commands::code::telling;
use crate::commands::work::quoted;
use crate::context::Connection;
use crate::failure::{Failure, sentence};
use crate::output::Printer;

/// Which published code a question is about.
pub struct Whole {
    /// The repository, by its id or the end of its address.
    pub repo: String,
    /// The branch; the default one without it.
    pub branch: Option<BranchName>,
    /// A published commit, by its full name.
    pub revision: Option<String>,
    /// The other repositories that the answer goes on into, as the server reads them.
    pub across: Option<String>,
}

/// Asks what stands around the definitions that a question names. Without a commit and a branch the
/// default branch answers.
///
/// # Errors
/// A [`Failure`] when the server refuses or cannot be asked.
pub fn explore(
    query: String,
    whole: Whole,
    walk: &Walk,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    let team = Team::connect(env, printer)?;
    let graph = team.answer(OpenGraph::of(&team.connection, &whole.repo))?;
    let limits = walk.limits();
    let question = ExploreCode {
        query,
        branch: whole.branch,
        across: whole.across,
        revision: whole.revision.as_deref().map(full).transpose()?,
        depth: limits.depth,
        limit: limits.limit,
        bytes: None,
        more: walk.more(),
    };
    let mut told = team.explore(&graph, &question, printer)?;
    if !walk.has_texts() {
        told.answer.result.fragments.clear();
    }
    let options = asked(
        &graph.repository,
        question.branch.as_ref(),
        question.revision.as_ref(),
        question.across.as_deref(),
    );
    printer.show_foreign(&told, || telling::team_exploration(&told, &options));
    Ok(())
}

/// Asks what a published branch changes, and whom that reaches.
///
/// # Errors
/// A [`Failure`] when the server refuses or cannot be asked.
pub fn impact(
    whole: Whole,
    base: Option<&str>,
    walk: &Walk,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    let branch = whole.branch.ok_or_else(|| {
        Failure::config(
            "no_branch",
            "Name the published branch whose changes are meant, with --branch.",
        )
    })?;
    let team = Team::connect(env, printer)?;
    let graph = team.answer(OpenGraph::of(&team.connection, &whole.repo))?;
    let limits = walk.limits();
    let question = ImpactOfBranch {
        branch,
        revision: whole.revision.as_deref().map(full).transpose()?,
        base: base.map(full).transpose()?,
        across: whole.across,
        depth: limits.depth,
        limit: limits.limit,
        bytes: None,
        more: walk.more(),
    };
    let mut told = team.impact(&graph, &question, printer)?;
    if let Some(answer) = &mut told.impact
        && !walk.has_texts()
    {
        answer.result.fragments.clear();
    }
    let options = asked(
        &graph.repository,
        Some(&question.branch),
        question.revision.as_ref(),
        question.across.as_deref(),
    );
    printer.show_foreign(&told, || telling::branch_impact(&told, &options));
    Ok(())
}

/// The options that lead to the same published code again.
fn asked(
    repository: &RepoId,
    branch: Option<&BranchName>,
    revision: Option<&Revision>,
    across: Option<&str>,
) -> String {
    let mut options = format!("--repo {repository}");
    if let Some(branch) = branch {
        options = format!("{options} --branch {}", quoted(branch.as_str()));
    }
    if let Some(revision) = revision {
        options = format!("{options} --rev {revision}");
    }
    if let Some(across) = across {
        options = format!("{options} --across {}", quoted(across));
    }
    options
}

/// The full name of a commit. The server knows no other names of it.
fn full(text: &str) -> Result<Revision, Failure> {
    Revision::parse(text)
        .map_err(|error| Failure::config("invalid_revision", sentence(&error.to_string())))
}

/// The published graph of one repository that the caller reads. Each question is sent once.
pub struct OpenGraph<'c> {
    connection: &'c Connection,
    repository: RepoId,
}

impl<'c> OpenGraph<'c> {
    /// The graph of the repository that a text names.
    ///
    /// # Errors
    /// A [`Failure`] when none that is open to the caller is called so, or the server cannot be asked.
    pub async fn of(connection: &'c Connection, named: &str) -> Result<Self, Failure> {
        let catalogue = connection.client.code_catalogue().await;
        let catalogue = catalogue.map_err(|error| connection.failed(error))?;
        let settings = settings_of(&connection.me)?;
        let repository = read_as(named, &catalogue, &settings)?.repository.clone();
        Ok(Self {
            connection,
            repository,
        })
    }

    /// What stands around the definitions that a question names.
    ///
    /// # Errors
    /// [`ClientError`]; with `scope_changed` or `view_expired` when the answer cannot be gone on with.
    pub async fn explore(
        &self,
        question: &ExploreCode,
    ) -> Result<TeamAnswer<Exploration>, ClientError> {
        let client = &self.connection.client;
        client.explore_code(&self.repository, question).await
    }

    /// What a branch changes, and whom that reaches.
    ///
    /// # Errors
    /// As [`explore`](Self::explore).
    pub async fn impact(&self, question: &ImpactOfBranch) -> Result<BranchImpact, ClientError> {
        let client = &self.connection.client;
        client.impact_of_branch(&self.repository, question).await
    }
}

impl Team {
    fn explore(
        &self,
        graph: &OpenGraph<'_>,
        question: &ExploreCode,
        printer: Printer,
    ) -> Result<TeamAnswer<Exploration>, Failure> {
        let ask = |more| {
            let question = ExploreCode {
                more,
                ..question.clone()
            };
            async move { graph.explore(&question).await }
        };
        self.gone_on(question.more.clone(), printer, ask)
    }

    fn impact(
        &self,
        graph: &OpenGraph<'_>,
        question: &ImpactOfBranch,
        printer: Printer,
    ) -> Result<BranchImpact, Failure> {
        let ask = |more| {
            let question = ImpactOfBranch {
                more,
                ..question.clone()
            };
            async move { graph.impact(&question).await }
        };
        self.gone_on(question.more.clone(), printer, ask)
    }

    /// Goes on with an answer, and begins it anew when the server no longer has the states it was about.
    fn gone_on<T, F>(
        &self,
        more: Option<Continuation>,
        printer: Printer,
        ask: impl Fn(Option<Continuation>) -> F,
    ) -> Result<T, Failure>
    where
        F: Future<Output = Result<T, ClientError>>,
    {
        let goes_on = more.is_some();
        let answered = self.answer(ask(more));
        let is_over =
            |error: &ClientError| ["scope_changed", "view_expired"].contains(&error.code());
        match answered {
            Err(error) if goes_on && is_over(&error) => {
                printer.note("The answer cannot be gone on with: what it was about is no longer kept, or what you may read changed. It begins anew.");
                self.wait(ask(None))
            }
            answered => answered.map_err(|error| self.connection.failed(error)),
        }
    }
}
