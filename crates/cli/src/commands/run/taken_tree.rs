//! The tree of a run that is taken up again: its branch brought back into one, and that given back.

use std::sync::Arc;
use std::time::Instant;

use yw_run::Workplace;
use yw_run_local::{Standing, Trees};

use super::super::journal::record::Record;
use super::layout::{run_trees, runs_root};
use super::open_pull::{OpenPull, TIME, Taking, not_brought_back};
use super::passing;
use super::resume::Aim;
use super::tree::{missing_lease, pooled, release_tree, standalone_tree, take_slot};
use crate::failure::Failure;

impl Taking<'_> {
    /// The trees of the run's checkout, once the run gave up the tree it was still to give up, has the one
    /// of the pool it is to work in, and holds its item again, to go on for this `aim`.
    pub async fn trees(
        &self,
        record: &mut Record,
        pull: &OpenPull,
        aim: &Aim,
    ) -> Result<Trees, Failure> {
        let trees = |record: &Record, deadline| {
            run_trees(record).with_budget(deadline, Arc::clone(self.stop))
        };
        let mut deadline = pull.deadline;
        if record.cleanup_pending {
            let until_then = trees(record, deadline);
            release_tree(self.connection, &until_then, self.journal, record, self.ctx).await?;
            deadline = Instant::now() + TIME;
        }
        if pooled(record) && record.lease.is_none() {
            take_slot(self.connection, self.ctx, self.journal, record, deadline).await?;
        }
        let trees = trees(record, deadline);
        // The server passes a claim to a run of the pool that has its tree.
        let again = aim.command(record.progress.run.key());
        let taken = passing::take_again(self.connection, self.journal, record, &again).await;
        if let Err(failure) = taken {
            self.give_tree_back(&trees, record).await;
            return Err(failure);
        }
        Ok(trees)
    }

    /// Checks the run's branch out again, in its slot of the pool or in the tree that was its own.
    pub async fn bring_back(
        &self,
        trees: &Trees,
        record: &Record,
        standing: &Standing<'_>,
    ) -> Result<Workplace, Failure> {
        let tree = if pooled(record) {
            let lease = record.lease.as_ref().ok_or_else(missing_lease)?;
            lease.confirm(self.connection, self.ctx).await?;
            lease.check_local(&record.checkout, self.ctx)?;
            lease.clear_for_a_run_without_copies(trees)?;
            lease.path.clone()
        } else {
            let own = runs_root(&record.checkout).join(record.progress.run.key().as_str());
            standalone_tree(record, &own)?;
            own
        };
        trees
            .bring_back(&tree, pooled(record), standing)
            .map_err(not_brought_back)
    }

    /// Lets go of the tree of a run that is not taken up after all, and of the claim it took on for that.
    pub async fn give_tree_back(&self, trees: &Trees, record: &mut Record) {
        passing::give_back_or_owe(self.connection, self.journal, record).await;
        let given_back = release_tree(self.connection, trees, self.journal, record, self.ctx);
        if let Err(kept) = given_back.await {
            tracing::debug!(code = kept.code, "the tree of a run not taken up is kept");
        }
    }
}
