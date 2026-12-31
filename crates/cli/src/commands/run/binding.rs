//! The local run whose driver and worktree a hook or sync is acting under.

use std::collections::HashMap;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

use crate::failure::Failure;
use crate::guard::remote::RunSession;

#[cfg(unix)]
use {
    super::journal::Journal,
    super::journal::envelope::Unread,
    crate::commands::worktree::pool::Pool,
    crate::context::{host_name, label_on},
    crate::guard::remote::{Remote, checkout_of},
    yw_client::git_dirs::GitDirs,
    yw_client::locations::Locations,
    yw_client::paths::{canonical, same_dir},
    yw_run::RunKey,
    yw_run_local::{RUN_VAR, WorktreeMode},
};

pub(crate) struct Binding {
    #[cfg(unix)]
    journal: Journal,
    #[cfg(unix)]
    tree: PathBuf,
    pub(crate) session: Option<RunSession>,
}

impl Binding {
    #[cfg(unix)]
    pub(crate) fn requested(env: &HashMap<String, String>) -> bool {
        env.contains_key(RUN_VAR)
    }

    #[cfg(not(unix))]
    pub(crate) const fn requested(_env: &HashMap<String, String>) -> bool {
        false
    }

    /// The environment is only a lookup hint. Read the journal for this checkout's project,
    /// check that its driver still owns the run, then verify the exact worktree and holder.
    #[cfg(unix)]
    pub(crate) fn find(env: &HashMap<String, String>, cwd: &Path) -> Result<Option<Self>, Failure> {
        let Some(run) = env.get(RUN_VAR) else {
            return Ok(None);
        };
        if ["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR"]
            .iter()
            .any(|name| env.contains_key(*name))
        {
            return Err(refused());
        }
        let key = RunKey::parse(run).map_err(|_| refused())?;
        let cwd = canonical(cwd).map_err(|_| refused())?;
        let checkout = checkout_of(&cwd).ok().flatten().ok_or_else(refused)?;
        let locations =
            Locations::from_env(&|name| env.get(name).cloned()).map_err(|_| refused())?;
        let remote = Remote::new(&checkout, &locations, env);
        let journal = Journal::of(remote.state.runs(), &key, remote.principal());
        let record = journal.read().map_err(|unread| match unread {
            Unread::Newer(newer) => newer.refusal(),
            Unread::Broken(_) => refused(),
        })?;
        if journal.driver().is_none() || record.progress.run.key() != &key {
            return Err(refused());
        }
        let workplace = record.progress.run.workplace().ok_or_else(refused)?;
        let git = GitDirs::around(&cwd).ok_or_else(refused)?;
        let main = GitDirs::at(&record.checkout).ok_or_else(refused)?;
        let main_checkout = checkout_of(&record.checkout)
            .ok()
            .flatten()
            .ok_or_else(refused)?;
        if !git.same_repository(&main)
            || !same_dir(git.work_tree(), &workplace.tree)
            || !same_dir(checkout.root(), &workplace.tree)
            || checkout.config().server != main_checkout.config().server
            || checkout.config().project != main_checkout.config().project
            || checkout.named_repo() != main_checkout.named_repo()
        {
            return Err(refused());
        }
        let session = if let Some(lease) = &record.lease {
            if record.claim_session != Some(lease.session)
                || !same_dir(&lease.path, &workplace.tree)
            {
                return Err(refused());
            }
            let label = label_on(&host_name()?, key.as_str()).ok_or_else(refused)?;
            if remote.state.session(&label) != Some(lease.session) {
                return Err(refused());
            }
            let (pool, _) = Pool::locate(&checkout, locations.state_dir())?;
            lease.check_pool(&pool)?;
            Some(RunSession {
                id: lease.session,
                has_work: record.progress.run.pipeline().has_work(),
            })
        } else {
            if record
                .policy
                .as_ref()
                .is_some_and(|policy| policy.settings.worktree == WorktreeMode::Pool)
            {
                return Err(refused());
            }
            None
        };
        Ok(Some(Self {
            journal,
            session,
            tree: workplace.tree.clone(),
        }))
    }

    #[cfg(not(unix))]
    pub(crate) fn find(
        _env: &HashMap<String, String>,
        _cwd: &Path,
    ) -> Result<Option<Self>, Failure> {
        Ok(None)
    }

    pub(crate) fn check_hook_directory(&self) -> Result<(), Failure> {
        #[cfg(unix)]
        {
            let cwd = std::env::current_dir().map_err(|_| refused())?;
            let git = GitDirs::around(&cwd).ok_or_else(refused)?;
            if !same_dir(git.work_tree(), &self.tree) {
                return Err(refused());
            }
        }
        Ok(())
    }

    /// Records that a parsed hook ran in the worktree of this active run.
    pub(crate) fn hook_ran(&self) {
        #[cfg(unix)]
        if let Err(error) = self.journal.hooks_ran() {
            tracing::debug!(error = %error, "the sign that the hooks ran could not be left");
        }
    }
}

#[cfg(unix)]
fn refused() -> Failure {
    Failure::refused(
        "run_binding",
        "An active run does not own this checkout and worktree.",
    )
}
