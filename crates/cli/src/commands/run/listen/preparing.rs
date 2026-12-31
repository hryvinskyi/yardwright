//! The process a listener begins to have the worktrees of the pool prepared, one at a time. Each prepares
//! what the settings ask for while it runs, and goes on when the listener ends. One more follows it for a
//! change that came once it had read them last.

use std::fs;
use std::path::PathBuf;
use std::process::Child;

use yw_domain::worktree::WorktreeName;

use super::super::order::{OUTPUT, output_in};
use super::super::setup::{Lender, is_ready};
use super::attendants::last_words;
use super::runs::Runs;
use crate::commands::work_dir::program_in;
use crate::commands::worktree::prepare::BACKGROUND_PREPARE;

/// The preparations a listener begins.
#[derive(Debug)]
pub(super) struct Preparing {
    lender: Lender,
    /// Where what each prints is kept.
    dir: PathBuf,
    child: Option<Child>,
    rounds: Rounds,
}

/// The preparations that are still to end.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Rounds {
    #[default]
    None,
    /// The one that runs.
    Last,
    /// The one that runs, and one after it for what was asked meanwhile.
    OneMore,
}

impl Rounds {
    /// One is asked for. Whether it is to begin now.
    fn asked(&mut self) -> bool {
        let begins = *self == Self::None;
        *self = if begins { Self::Last } else { Self::OneMore };
        begins
    }

    /// The one that ran ended. Whether another is to begin now.
    fn ended(&mut self) -> bool {
        let goes_on = *self == Self::OneMore;
        *self = if goes_on { Self::Last } else { Self::None };
        goes_on
    }
}

impl Preparing {
    /// None yet for the pool of `lender`; what those to come print is kept in `dir`.
    pub fn new(lender: Lender, dir: PathBuf) -> Self {
        Self {
            lender,
            dir,
            child: None,
            rounds: Rounds::default(),
        }
    }

    /// Where the pool is.
    pub const fn lender(&self) -> &Lender {
        &self.lender
    }

    /// Whether one runs or is to begin.
    pub fn is_under_way(&self) -> bool {
        self.rounds != Rounds::None
    }

    /// Has the worktrees prepared, after the preparation that runs when there is one. What there is to
    /// tell of it.
    pub fn begin(&mut self, runs: &Runs) -> String {
        let unbegun = if self.rounds.asked() {
            self.next(runs)
        } else {
            None
        };
        unbegun.unwrap_or_else(|| "Its worktrees are being prepared.".to_owned())
    }

    /// What became of the worktrees, once no preparation runs any more.
    pub fn news(&mut self, runs: &Runs) -> Option<String> {
        match self.child.as_mut()?.try_wait() {
            Ok(None) => return None,
            Ok(Some(_)) => {}
            Err(error) => tracing::debug!(%error, "a preparation could not be waited for"),
        }
        self.child = None;
        if self.rounds.ended() {
            self.next(runs)
        } else {
            Some(self.went())
        }
    }

    /// Begins a process. What there is to tell when that could not be.
    fn next(&mut self, runs: &Runs) -> Option<String> {
        let begun = output_in(&self.dir)
            .and_then(|output| program_in(runs.program(), &self.lender.checkout, output))
            .and_then(|mut command| {
                command.args(["worktree", "prepare", "--all"]);
                command.env(BACKGROUND_PREPARE, "1").spawn()
            });
        match begun {
            Ok(child) => {
                self.child = Some(child);
                None
            }
            Err(error) => {
                tracing::debug!(%error, "no process could be begun for the worktrees");
                self.rounds = Rounds::None;
                Some("The worktrees of the pool here are not being prepared: the process for it could not be started. See which are not ready with yw worktree list, and prepare each with yw worktree prepare <name>.".to_owned())
            }
        }
    }

    /// How many of the worktrees can be worked in, and why the others cannot.
    fn went(&self) -> String {
        let pool = match self.lender.pool() {
            Ok(Some(pool)) => pool,
            Ok(None) => {
                return "There is no pool of worktrees here any more to prepare.".to_owned();
            }
            Err(failure) => {
                return format!(
                    "The worktrees of the pool here cannot be counted: {}",
                    failure.message
                );
            }
        };
        let names = pool.names();
        let count = names.len();
        let lacks: Vec<_> = names
            .into_iter()
            .filter(|name| !is_ready(&pool, name))
            .collect();
        if lacks.is_empty() {
            return format!("The worktrees of the pool here are ready: {count} of {count}.");
        }
        let output = self.dir.join(OUTPUT);
        let printed = fs::read_to_string(&output).unwrap_or_default();
        let why: Vec<_> = lacks
            .iter()
            .filter_map(|name| why(&printed, name))
            .collect();
        let why = if why.is_empty() {
            format!(
                "{} What it printed is in {}.",
                last_words(&self.dir),
                output.display()
            )
        } else {
            why.join(" ")
        };
        format!(
            "{} of {count} worktrees of the pool here are ready. {why}",
            count - lacks.len()
        )
    }
}

/// Why the worktree `name` was not prepared, by what the process `printed` last of it: a pool that moved
/// meanwhile had another one of that name before.
fn why(printed: &str, name: &WorktreeName) -> Option<String> {
    let warnings = printed
        .lines()
        .filter_map(|line| line.strip_prefix("warning: "));
    let mut of_it = warnings.filter(|line| line.split(' ').next() == Some(name.as_str()));
    of_it.next_back().map(str::to_owned)
}

#[cfg(test)]
#[path = "preparing_tests.rs"]
mod tests;
