//! Turning a target to a generation that was published before.

use yw_app::Actor;
use yw_code_model::publication::{Pointer, Target};
use yw_domain::repo::RepoId;

use crate::blocking::{Lane, done};
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::publishing::Step;

/// Makes a target name an older generation, so that questions are answered from it.
pub struct GoBack {
    deps: Dependencies,
}

impl GoBack {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Turns the target from where the caller saw it to the generation of this number.
    ///
    /// # Errors
    /// [`CodeError::MayNotPublish`] and [`CodeError::NoRepository`] for whoever may not publish the
    /// target; [`CodeError::Archive`] when it stands elsewhere or has no such generation any more.
    pub async fn execute(
        &self,
        actor: &Actor,
        repo: &RepoId,
        target: Target,
        expected: Pointer,
        to: u64,
    ) -> Result<Pointer, CodeError> {
        let step = Step::begin(&self.deps, actor, repo).await?;
        step.require(&target)?;
        let turn = move || {
            let archive = &step.deps.archive;
            Ok(archive.go_back(&step.shelf, &target, &step.by, &expected, to, step.now)?)
        };
        done(&*self.deps.blocking, Lane::Write, turn).await
    }
}
