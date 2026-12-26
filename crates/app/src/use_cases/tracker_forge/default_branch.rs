//! The branch a repository merges work into when nothing else says so, for the steps that compare
//! other branches with it.

use yw_domain::radar::BranchName;
use yw_domain::tracker::TrackerRepo;

use super::Forge;
use super::record::answered;
use crate::ports::{Conditional, DefaultBranch};
use crate::use_cases::reader_pass::{PassRun, StepFault};
use crate::work::Work;

impl Forge {
    /// The default branch of `repo`, asked with the tag of the last answer; `None` when it could
    /// not be had.
    pub(super) async fn default_branch(
        &self,
        run: &mut PassRun<'_>,
        repo: &TrackerRepo,
    ) -> Result<Option<BranchName>, StepFault> {
        let kept = {
            let mut read = self.store.read().await?;
            read.forge_default_branch(run.project, repo).await?
        };
        let result = self
            .reads
            .default_branch(
                &run.token,
                repo,
                kept.as_ref().and_then(|kept| kept.etag.as_ref()),
            )
            .await;
        let what = || format!("default branch {repo}");
        match answered(run, what, result)? {
            None => Ok(None),
            Some(Conditional::Unchanged) => {
                if kept.is_none() {
                    run.could_not_read(format!("default branch {repo}"));
                }
                Ok(kept.map(|kept| kept.name))
            }
            Some(Conditional::Changed { value, etag }) => {
                let mut work = Work::begin_unattended(&*self.store, run.project).await?;
                let branch = DefaultBranch {
                    name: value.clone(),
                    etag,
                };
                work.put_forge_default_branch(run.project, repo, &branch)
                    .await?;
                work.commit_quietly().await?;
                Ok(Some(value))
            }
        }
    }
}
