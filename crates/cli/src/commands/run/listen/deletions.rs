//! The processes a listener begins to delete the work that runs left on this machine. Each writes down in
//! the run's journal what came of it, so a listener that began after it can tell that too.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Child;
use std::time::{Duration, Instant};

use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::run::RunReason;
use yw_domain::run::deletion::WorkDeletion;
use yw_run::RunKey;

use super::super::journal::Deletion;
use super::super::order::output_in;
use super::attendants::last_words;
use super::runs::Runs;

/// How long what came of a deletion is waited for. Whoever asks later wants to know how it is then.
const WAITED_FOR: Duration = Duration::from_secs(60);

/// What became of a deletion, for the terminal.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct DeletionNews {
    /// Why the work is still there; none when it is gone.
    pub failed: Option<String>,
    /// Why not all was cleaned up after its trees; none when it was.
    pub uncleaned: Option<String>,
}

/// The deletions that were asked of this machine.
#[derive(Debug)]
pub(super) struct Deletions {
    /// Where what each process prints is kept.
    dir: PathBuf,
    begun: BTreeMap<RunKey, Child>,
    /// The runs whose process ended without a note, and when that was seen.
    without_a_word: BTreeMap<RunKey, Instant>,
}

impl Deletions {
    /// None yet; what the processes to come print is kept under `dir`.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            begun: BTreeMap::new(),
            without_a_word: BTreeMap::new(),
        }
    }

    /// How the deletion of the work of `run` stands. One is begun when none is under way and there is
    /// nothing to tell of the last one, which is told once: whoever asks again then wants it tried again.
    /// The person who asks `agreed` to lose the commits up to this one.
    pub fn asked(&mut self, run: &RunKey, agreed: Option<&CommitSha>, runs: &Runs) -> WorkDeletion {
        let journal = runs.journal(run);
        if self.begun.contains_key(run) || journal.is_being_deleted() {
            return WorkDeletion::Deleting;
        }
        let ended = self.without_a_word.remove(run);
        if ended.is_some_and(|ended| ended.elapsed() < WAITED_FOR) {
            return kept(
                "The process that deleted it ended before it was done. Ask again, and it goes on with what is left.",
            );
        }
        if let Some(deletion) = journal.deletion() {
            if let Err(error) = journal.write_deletion(None) {
                tracing::debug!(%error, %run, "what came of a deletion could not be forgotten");
            }
            if is_waited_for(&deletion, agreed) {
                return deletion.became;
            }
        }
        self.begin(run, agreed, runs)
    }

    fn begin(&mut self, run: &RunKey, agreed: Option<&CommitSha>, runs: &Runs) -> WorkDeletion {
        let Some(record) = runs.record(run) else {
            return kept("What its machine wrote down of the run cannot be read there.");
        };
        let begun = output_in(&self.output_of(run))
            .and_then(|output| runs.command(&record.checkout, output))
            .and_then(|mut command| {
                command.args(["delete", run.as_str()]);
                if let Some(agreed) = agreed {
                    command.args(["--with-commits", agreed.as_str()]);
                }
                command.arg("--noted").spawn()
            });
        match begun {
            Ok(child) => {
                self.begun.insert(run.clone(), child);
                WorkDeletion::Deleting
            }
            Err(error) => {
                tracing::debug!(%error, %run, "no process could be begun to delete the work of a run");
                kept("The process that deletes it could not be started.")
            }
        }
    }

    /// What became of the deletions that ended since this was last asked.
    pub fn news(&mut self, runs: &Runs) -> Vec<(RunKey, DeletionNews)> {
        let mut news = Vec::new();
        for run in self.begun.keys().cloned().collect::<Vec<_>>() {
            let Some(child) = self.begun.get_mut(&run) else {
                continue;
            };
            if matches!(child.try_wait(), Ok(None)) {
                continue;
            }
            self.begun.remove(&run);
            let last_words = || last_words(&self.output_of(&run));
            let told = match runs.journal(&run).deletion() {
                Some(Deletion {
                    became, uncleaned, ..
                }) => DeletionNews {
                    failed: match became {
                        WorkDeletion::Deleted => None,
                        WorkDeletion::OnlyHere { .. } => {
                            Some("its branch has commits that are nowhere else.".to_owned())
                        }
                        // The browser was told less than the terminal may say.
                        WorkDeletion::Kept { .. } | WorkDeletion::Deleting => Some(last_words()),
                    },
                    uncleaned,
                },
                None => {
                    let failed = Some(last_words());
                    self.without_a_word.insert(run.clone(), Instant::now());
                    DeletionNews {
                        failed,
                        uncleaned: None,
                    }
                }
            };
            news.push((run, told));
        }
        news
    }

    fn output_of(&self, run: &RunKey) -> PathBuf {
        self.dir.join(format!("{run}-delete"))
    }
}

/// Whether what came of `deletion` answers somebody who asks now and `agreed` to this.
fn is_waited_for(deletion: &Deletion, agreed: Option<&CommitSha>) -> bool {
    let age = OffsetDateTime::now_utc() - deletion.ended_at;
    age < WAITED_FOR && deletion.agreed.as_ref() == agreed
}

fn kept(why: &'static str) -> WorkDeletion {
    // The sentences here are reasons, so none of them is without one.
    RunReason::of(why).map_or(WorkDeletion::Deleting, |why| WorkDeletion::Kept { why })
}

#[cfg(test)]
#[path = "deletions_tests.rs"]
mod tests;
