//! The names of files that members are offered while they write. They go to whoever asked and nowhere
//! else: neither to the terminal nor to a log.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use yw_client::git_dirs::GitDirs;
use yw_domain::commit::CommitSha;
use yw_domain::run::tree_files::{SoughtName, TreeFiles};
use yw_run::RunKey;
use yw_run_local::named_files;

use super::super::super::journal::record::Record;
use super::super::super::work::opened::own_tree;
use super::Desk;

/// How long the files may take to be listed: the orders wait meanwhile.
const PATIENCE: Duration = Duration::from_secs(5);

/// A tree, and the commit its work goes from; none for the last one it has.
type Worked = (PathBuf, Option<CommitSha>);

impl Desk {
    /// The files that the work of `run` is in, those the run changed first.
    pub(super) async fn files_of(&self, run: &RunKey, sought: Option<SoughtName>) -> TreeFiles {
        let (runs, run) = (self.runs.clone(), run.clone());
        listed(sought, move || {
            runs.record(&run).map(|record| worked_in(&record))
        })
        .await
    }

    /// The files of the checkout this listener is in.
    pub(super) async fn files_here(&self, sought: Option<SoughtName>) -> TreeFiles {
        let checkout = self.orders.checkout().to_owned();
        listed(sought, move || Some((checkout, None))).await
    }
}

/// The files of the tree that `found` names. When they cannot be listed, that is told too, as a list
/// without a name that is not whole: whoever asked knows it at once, and does not have this machine try
/// again for as long as they wait.
async fn listed(
    sought: Option<SoughtName>,
    found: impl FnOnce() -> Option<Worked> + Send + 'static,
) -> TreeFiles {
    let deadline = Instant::now() + PATIENCE;
    let listing = move || {
        let (tree, since) = found()?;
        named_files(&tree, since.as_ref(), sought.as_ref(), deadline)
    };
    let done = tokio::task::spawn_blocking(listing).await;
    let files = done
        .inspect_err(|error| tracing::debug!(%error, "the files of a tree were not listed"))
        .ok()
        .flatten();
    files.unwrap_or_else(TreeFiles::unlisted)
}

/// The tree the run has now, and else the checkout it began from. An agent can put another repository in
/// the place of its tree's own, and git would do as the settings of that one say.
fn worked_in(record: &Record) -> Worked {
    let checkout = GitDirs::at(&record.checkout);
    let own = own_tree(record).filter(|tree| {
        let both = GitDirs::at(tree).zip(checkout);
        both.is_some_and(|(tree, checkout)| tree.same_repository(&checkout))
    });
    let Some(tree) = own else {
        return (record.checkout.clone(), None);
    };
    let place = record.progress.run.workplace();
    let place = place.or(record.preparing_tree.as_ref());
    (tree, place.map(|place| place.base.clone()))
}
