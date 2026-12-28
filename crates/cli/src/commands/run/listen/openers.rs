//! The processes a listener begins for the trees that are opened for the member: one opens a tree and
//! prepares it, one removes it. How far each is stands in the run's journal, and a member reads it there
//! through the listener.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Child;
use std::time::{Duration, Instant};

use yw_domain::run::tree::{OpenedTree, RunTrees, TreePath};
use yw_run::RunKey;

use super::super::journal::{Journal, OpenedStage};
use super::super::order::output_in;
use super::super::work::opened::{left_of, may_be_left_over, opened_path, told, trees_of};
use super::attendants::last_words;
use super::runs::{Runs, written};

/// How long after the trees that nobody may need were looked for they are looked for again.
const LOOKS_AGAIN: Duration = Duration::from_secs(10 * 60);

/// What a process is begun for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TreeAim {
    /// The member asked for a tree.
    Open,
    /// The member asked that it be removed.
    Close,
    /// It is removed when the run is over, which nobody asked.
    Clear,
}

/// What became of what a member asked.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct TreeNews {
    pub aim: TreeAim,
    /// Why it was not done; none when it was.
    pub failed: Option<String>,
    /// Why not all was cleaned up after a tree that was removed; none when it was.
    pub uncleaned: Option<String>,
    /// Where files of removed trees are that could not be deleted, those the member was not told of yet.
    pub left: Vec<PathBuf>,
}

/// The processes begun for trees, by their runs.
#[derive(Debug)]
pub(super) struct Openers {
    /// Where what each prints is kept.
    dir: PathBuf,
    begun: BTreeMap<RunKey, Opener>,
    /// What the member asked of a tree while a process was begun for something else of it.
    waiting: BTreeMap<RunKey, TreeAim>,
    /// Where files of removed trees are that the member was told of.
    told_left: BTreeSet<PathBuf>,
    /// The runs whose trees are to be removed when nobody needs them.
    left_over: Vec<RunKey>,
    looked: Option<Instant>,
}

#[derive(Debug)]
struct Opener {
    child: Child,
    aim: TreeAim,
    /// Whether a tree was open for the run when the process was begun.
    had_tree: bool,
}

impl Openers {
    /// Nobody yet; what those to come print is kept under `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            begun: BTreeMap::new(),
            waiting: BTreeMap::new(),
            told_left: BTreeSet::new(),
            left_over: Vec::new(),
            looked: None,
        }
    }

    /// Where the work of `run` can be looked at now.
    pub fn trees(&self, run: &RunKey, runs: &Runs) -> RunTrees {
        let journal = runs.journal(run);
        let Some(record) = written(&journal) else {
            return RunTrees {
                own: None,
                opened: OpenedTree::None { why: None },
            };
        };
        let mut trees = trees_of(&journal, &record);
        if let Some(begun) = self.begun.get(run)
            && let Some(path) = told(&opened_path(&record))
        {
            let aim = self.waiting.get(run).copied().unwrap_or(begun.aim);
            trees.opened = on_its_way(aim, trees.opened, path);
        }
        trees
    }

    /// Begins a process for the tree of `run`. While one is at it for something else, what the member
    /// asks waits until that one ended; for one that is not of this listener, the process itself
    /// waits. What there is to tell when none could be begun.
    pub fn begin(&mut self, run: &RunKey, aim: TreeAim, runs: &Runs) -> Option<TreeNews> {
        if let Some(begun) = self.begun.get(run) {
            if aim == begun.aim {
                self.waiting.remove(run);
            } else if aim != TreeAim::Clear {
                self.waiting.insert(run.clone(), aim);
            }
            return None;
        }
        let record = runs.record(run)?;
        // A place that is free again may get the files of the next tree.
        self.told_left.retain(|place| place.exists());
        let arguments: &[&str] = match aim {
            TreeAim::Open => &["--in-turn"],
            TreeAim::Close => &["--close", "--in-turn"],
            TreeAim::Clear => &["--close", "--once-over"],
        };
        let opened = runs.journal(run).opened();
        let had_tree = opened.is_some_and(|opened| opened.is_there());
        let begun = output_in(&self.output_of(run))
            .and_then(|output| runs.command(&record.checkout, output))
            .and_then(|mut command| {
                command.args(["tree", run.as_str()]).args(arguments);
                command.spawn()
            });
        match begun {
            Ok(child) => {
                let begun = Opener {
                    child,
                    aim,
                    had_tree,
                };
                self.begun.insert(run.clone(), begun);
                None
            }
            Err(error) => {
                tracing::debug!(%error, %run, "no process could be begun for the tree of a run");
                Some(TreeNews {
                    aim,
                    failed: Some("Its process could not be started.".to_owned()),
                    uncleaned: None,
                    left: Vec::new(),
                })
            }
        }
    }

    /// What became of what was asked since this was last asked. What waited for a process that ended is
    /// begun.
    pub fn news(&mut self, runs: &Runs) -> Vec<(RunKey, TreeNews)> {
        let mut news = Vec::new();
        for run in self.begun.keys().cloned().collect::<Vec<_>>() {
            let Some(begun) = self.begun.get_mut(&run) else {
                continue;
            };
            let Some(ended) = begun.child.try_wait().transpose() else {
                continue;
            };
            let (aim, had_tree) = (begun.aim, begun.had_tree);
            self.begun.remove(&run);
            let is_done = ended.is_ok_and(|status| status.success());
            let failed = (!is_done).then(|| last_words(&self.output_of(&run)));
            let mut left = match runs.record(&run) {
                Some(record) if is_done && aim != TreeAim::Open => left_of(&record),
                Some(_) | None => Vec::new(),
            };
            left.retain(|place| self.told_left.insert(place.clone()));
            let may_have_removed = match aim {
                TreeAim::Open => false,
                // A tree may have been made while the process waited for its turn.
                TreeAim::Close => true,
                // One that found no tree may find the reason of an earlier removal.
                TreeAim::Clear => had_tree,
            };
            let uncleaned = (is_done && may_have_removed)
                .then(|| uncleaned(&runs.journal(&run)))
                .flatten();
            if aim != TreeAim::Clear || !left.is_empty() || uncleaned.is_some() {
                let news_of = TreeNews {
                    aim,
                    failed,
                    uncleaned,
                    left,
                };
                news.push((run.clone(), news_of));
            }
            if let Some(aim) = self.waiting.remove(&run)
                && let Some(unbegun) = self.begin(&run, aim, runs)
            {
                news.push((run, unbegun));
            }
        }
        news
    }

    /// Has a tree removed that nobody may need any more, one at a time: each is a look at a whole tree,
    /// and at the forge when its pull request may be merged.
    pub fn clear(&mut self, runs: &Runs) {
        if self
            .looked
            .is_none_or(|looked| looked.elapsed() >= LOOKS_AGAIN)
        {
            self.looked = Some(Instant::now());
            let journals = runs.all().into_iter();
            let left_over = journals.filter(|journal| {
                written(journal).is_some_and(|record| may_be_left_over(journal, &record))
            });
            self.left_over = left_over.map(|journal| journal.key().clone()).collect();
        }
        let is_clearing = |begun: &Opener| begun.aim == TreeAim::Clear;
        if !self.begun.values().any(is_clearing)
            && let Some(run) = self.left_over.pop()
        {
            self.begin(&run, TreeAim::Clear, runs);
        }
    }

    fn output_of(&self, run: &RunKey) -> PathBuf {
        self.dir.join(format!("{run}-tree"))
    }
}

/// Why not all was cleaned up after the tree of a run, by its `journal`, once the tree was removed.
fn uncleaned(journal: &Journal) -> Option<String> {
    let opened = journal.opened()?;
    opened.why.filter(|_| opened.stage == OpenedStage::Failed)
}

/// How the tree at `path` stands while a process with this `aim` runs, or waits for the one before it,
/// and the journal shows `opened`: it may not have written anything yet.
fn on_its_way(aim: TreeAim, opened: OpenedTree, path: TreePath) -> OpenedTree {
    match (aim, opened) {
        (
            TreeAim::Open,
            OpenedTree::Closed { .. }
            | OpenedTree::Closing { .. }
            | OpenedTree::Open {
                is_ready: false, ..
            },
        ) => OpenedTree::Opening { path },
        (TreeAim::Close, OpenedTree::Open { .. } | OpenedTree::Opening { .. }) => {
            OpenedTree::Closing { path }
        }
        (_, opened) => opened,
    }
}

#[cfg(test)]
#[path = "openers_tests.rs"]
mod tests;
