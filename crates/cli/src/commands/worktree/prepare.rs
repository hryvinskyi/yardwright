//! `yw worktree prepare`: makes the pool's worktrees ready with the project's own command, each by what
//! the settings file says when its turn comes. The file can be changed while a worktree is prepared or
//! waited for, so it is read before each and again under its lock. Whoever changes it writes the file
//! first and looks at the locks then, so either this run sees the new settings or they see that somebody
//! is at the worktree.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use yw_agent_host::ports::Clock;
use yw_client::state::BrokenWorktree;
use yw_domain::worktree::{Silence, WorktreeName};

use crate::cli::WorktreePrepareArgs;
use crate::commands::worktree::locate;
use crate::commands::worktree::pool::Pool;
use crate::commands::worktree::project::{Output, ProjectCommands, ShellCommands, Site, Step};
use crate::context::Context;
use crate::failure::{Failure, sentence};
use crate::guard::SystemClock;

/// The variable that is `1` for a preparation yw begins by itself in the background: it leaves alone a
/// worktree that is prepared already, and writes the project's output to the worktree's log, as nobody
/// reads its standard error.
pub const BACKGROUND_PREPARE: &str = "YW_WORKTREE_PREPARE_IN_BACKGROUND";

/// The longest a preparation waits for another run to let go of a worktree.
const PATIENCE: Duration = Duration::from_secs(25 * 60);

/// Who asked for a preparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asker {
    /// A person, naming the worktree or the whole pool: a prepared worktree is prepared again,
    /// which is how one set aside is taken back.
    Person,
    /// yw itself, for worktrees that are missing: one that is prepared by now is left as it is.
    Background,
}

/// What a preparation of one worktree came to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Prepared {
    /// It was prepared.
    Done,
    /// It was prepared already and not set aside, so a run in the background left it alone.
    Already,
    /// This machine records a holder of it, or a sign of life younger than an agent's silence
    /// since it was last let go of, so it was left alone.
    Held(String),
}

/// Prepares the worktree that is named, or each of the pool.
///
/// # Errors
/// The [`Failure`] of a pool that cannot be used, of a worktree it does not have or that is held, and of
/// those that could not be prepared.
pub(super) async fn run(args: WorktreePrepareArgs, ctx: &Context) -> Result<(), Failure> {
    let (pool, _, _) = locate(ctx)?;
    let background = ctx.var(BACKGROUND_PREPARE);
    let preparation = Preparation {
        ctx,
        found: &pool,
        asker: if background.is_some_and(|value| value == "1") {
            Asker::Background
        } else {
            Asker::Person
        },
        commands: &ShellCommands,
        clock: &SystemClock,
    };
    match &args.worktree {
        Some(name) => preparation.named(name).await,
        None => preparation.all().await,
    }
}

/// One run of the command.
struct Preparation<'a> {
    ctx: &'a Context,
    /// The pool as it was when the command began.
    found: &'a Pool,
    asker: Asker,
    commands: &'a dyn ProjectCommands,
    clock: &'a dyn Clock,
}

impl Preparation<'_> {
    async fn named(&self, name: &WorktreeName) -> Result<(), Failure> {
        let outcome = loop {
            let pool = self.found.reread()?;
            pool.known(name)?;
            if let Some(outcome) = self.one(&pool, name).await {
                break outcome;
            }
        };
        if let Ok(Prepared::Held(held)) = outcome {
            return Err(Failure::refused("worktree_held", held));
        }
        if self.tell(name, outcome) {
            Ok(())
        } else {
            Err(set_aside(&[name.as_str()]))
        }
    }

    /// Prepares the first worktree not tried yet for as long as the pool has one. They are told apart by
    /// their paths: a pool that moves has others of the same names.
    async fn all(&self) -> Result<(), Failure> {
        let mut tried = BTreeSet::new();
        let mut failed: BTreeSet<PathBuf> = BTreeSet::new();
        loop {
            let pool = self.found.reread()?;
            let names = pool.names();
            let next = names.iter().find(|name| !tried.contains(&pool.path(name)));
            let Some(name) = next else {
                let failed = names
                    .iter()
                    .filter(|name| failed.contains(&pool.path(name)));
                let failed: Vec<_> = failed.map(WorktreeName::as_str).collect();
                return if failed.is_empty() {
                    Ok(())
                } else {
                    Err(set_aside(&failed))
                };
            };
            let Some(outcome) = self.one(&pool, name).await else {
                continue;
            };
            let path = pool.path(name);
            if !self.tell(name, outcome) {
                failed.insert(path.clone());
            }
            tried.insert(path);
        }
    }

    /// Says what the preparation of the worktree `name` came to. Whether it did not fail.
    fn tell(&self, name: &WorktreeName, outcome: Result<Prepared, String>) -> bool {
        let printer = self.ctx.printer;
        match outcome {
            Ok(Prepared::Done) => printer.note(&format!("{name} is prepared.")),
            Ok(Prepared::Already) => printer.note(&format!(
                "{name} was prepared already; it was left as it is."
            )),
            Ok(Prepared::Held(held)) => printer.warn(&held),
            Err(reason) => {
                printer.warn(&format!("{name} could not be prepared: {reason}."));
                return false;
            }
        }
        true
    }

    /// Prepares the worktree `name` under its lock. `None`, with the worktree as it was, when the `pool`
    /// is another one, or cannot be read, once the lock is had.
    async fn one(&self, pool: &Pool, name: &WorktreeName) -> Option<Result<Prepared, String>> {
        if pool.is_locked(name) {
            self.ctx.printer.note(&format!(
                "Another yw is preparing, resetting or stopping {name}; waiting for it."
            ));
        }
        let _lock = match pool.lock(name, PATIENCE).await {
            Ok(Some(lock)) => lock,
            Ok(None) => {
                let why = "another yw is still preparing, resetting or stopping it";
                return Some(Err(why.to_owned()));
            }
            Err(error) => {
                tracing::debug!(%error, "a worktree's lock could not be taken");
                let why = "its lock could not be taken on this machine";
                return Some(Err(why.to_owned()));
            }
        };
        let now = pool.reread().ok()?;
        (now.settings() == pool.settings()).then(|| self.under_lock(pool, name))
    }

    /// Runs the project's `prepare`, marks the worktree prepared and takes it back into the pool; sets it
    /// aside when the preparation fails. Leaves alone a worktree somebody may still work in — one this
    /// machine records a holder of, or one with a sign of life younger than an agent's silence since it
    /// was last let go of, as an agent that ended may be continued in it — since the preparation would
    /// run over their work.
    fn under_lock(&self, pool: &Pool, name: &WorktreeName) -> Result<Prepared, String> {
        let files = pool.files();
        if let Some(record) = files.hold(name) {
            let who = record.agent.as_ref().map_or_else(
                || "a session".to_owned(),
                |agent| format!("the agent {agent}"),
            );
            return Ok(Prepared::Held(format!(
                "{name} is held for {who} on this machine, so it was not prepared over its work; release it first with yw worktree release {name}."
            )));
        }
        if pool.in_use(name, self.clock.now()) {
            return Ok(Prepared::Held(format!(
                "{name} is still worked in on this machine: it shows a sign of life since it was last let go of, so it was not prepared over that work; try again once nobody has worked in it for {} minutes.",
                Silence::DEFAULT.agent.whole_minutes()
            )));
        }
        let is_ready = pool.is_prepared(name) && files.broken(name).is_none();
        if self.asker == Asker::Background && is_ready {
            return Ok(Prepared::Already);
        }
        let outcome = self.make(pool, name);
        match &outcome {
            Ok(()) => {
                if let Err(error) = files.clear_broken(name) {
                    tracing::debug!(error = %error, "a worktree could not be taken back");
                }
            }
            Err(reason) => {
                let broken = BrokenWorktree {
                    at: self.clock.now(),
                    reason: sentence(reason),
                };
                if let Err(error) = files.mark_broken(name, &broken) {
                    tracing::debug!(error = %error, "a worktree could not be set aside");
                }
            }
        }
        outcome.map(|()| Prepared::Done)
    }

    /// Has the project's command make the worktree, and marks it.
    fn make(&self, pool: &Pool, name: &WorktreeName) -> Result<(), String> {
        let path = pool.path(name);
        let settings = pool.settings();
        let site = Site {
            name,
            path: &path,
            base: &settings.base,
            checkout: pool.checkout().root(),
        };
        let log = pool.log(name);
        let output = match self.asker {
            Asker::Person => Output::Stderr,
            Asker::Background => Output::Log(&log),
        };
        let step = Step::Prepare;
        self.commands
            .run_to(step, &settings.prepare, &site, step.limit(), output)
            .map_err(|failed| match output {
                Output::Log(log) => {
                    format!("{}; its output is in {}", failed.reason(), log.display())
                }
                Output::Stderr => failed.reason(),
            })?;
        pool.mark_prepared(name).map_err(|error| {
            tracing::debug!(error = %error, "a worktree could not be marked prepared");
            error.reason()
        })
    }
}

/// The failure of a run that could not prepare the worktrees `names`.
fn set_aside(names: &[&str]) -> Failure {
    let text = format!(
        "{} could not be prepared and stays set aside; the output above says why.",
        names.join(", ")
    );
    Failure::refused("worktree_unusable", text).after_answer()
}
