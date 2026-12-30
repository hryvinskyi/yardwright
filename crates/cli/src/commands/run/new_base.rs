//! The base that the pull request of a run is to get, before the run works for it.

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_run::{RunKey, Workplace};
use yw_run_local::{Leaves, Trees};

use super::super::journal::Journal;
use super::super::journal::record::NewBase;
use super::open_pull::{OpenPull, not_brought_back};
use super::told_apart::{goes_elsewhere, quoted};
use crate::failure::{Failure, sentence};

/// The base that the person of a run chose for its open pull request.
pub(super) struct Chosen {
    /// It in the form of the run settings.
    pub base: String,
    pub branch: BranchName,
    /// Whether others gave the pull request that base already.
    pub is_there: bool,
    /// The branch that the run works against until then.
    before: BranchName,
    /// Whether the branch holds the code of a fork that the run works with.
    pub has_fork_code: bool,
}

impl Chosen {
    /// `branch` for the `pull` request of run `key`, whose settings have it work against `base`.
    ///
    /// # Errors
    /// A [`Failure`] when the pull request goes there and the run knows it, when others gave it a third base,
    /// and when work cannot go against that branch.
    pub fn of(
        branch: &BranchName,
        key: &RunKey,
        base: &str,
        pull: &OpenPull,
        trees: &Trees,
    ) -> Result<Self, Failure> {
        let unfit = |why: String| Failure::refused("run_base_unfit", why);
        if *branch == pull.target.branch {
            return Err(unfit(format!(
                "{branch} is the branch of run {key} itself, so its pull request cannot go into it."
            )));
        }
        let is_there = *branch == pull.base;
        if pull.base != pull.target.base && !is_there {
            return Err(goes_elsewhere(key, pull));
        }
        if *branch == pull.target.base {
            return Err(Failure::refused(
                "run_base_unchanged",
                format!("The pull request of run {key} goes into {branch} already."),
            ));
        }
        let base = trees
            .beside(base, branch)
            .map_err(|error| unfit(sentence(&error.to_string())))?;
        Ok(Self {
            base,
            branch: branch.clone(),
            is_there,
            before: pull.target.base.clone(),
            has_fork_code: false,
        })
    }

    /// Counts the commits of the `old` base, in the form of the settings, that the pull request brings into
    /// this one: as many as are in whichever of the `heads` of its work holds more. Others who
    /// changed the base have done that already, so it is only told then.
    ///
    /// # Errors
    /// A [`Failure`] with their number where the run would do it, and when git cannot say it.
    pub fn takes_along(
        &self,
        trees: &Trees,
        journal: &Journal,
        item: ItemId,
        old: &str,
        place: &Workplace,
        heads: &[&CommitSha],
    ) -> Result<(), Failure> {
        let leaves = if self.is_there {
            Leaves::Gone(old, &place.base)
        } else {
            Leaves::Asked(old)
        };
        let mut most = 0;
        for head in heads {
            let along = trees.taken_along(head, leaves, &self.base);
            most = most.max(along.map_err(not_brought_back)?);
        }
        if most == 0 {
            return Ok(());
        }
        let (key, branch, before) = (journal.key(), &self.branch, &self.before);
        let commits = match most {
            1 => format!("1 commit of {before}"),
            _ => format!("{most} commits of {before}"),
        };
        if self.is_there {
            let told = format!("the pull request brings {commits} into {branch}");
            println!("{}", sentence(&told));
            journal.note(&told);
            return Ok(());
        }
        let anew = self.anew(item);
        Err(Failure::refused(
            "run_base_floods",
            format!(
                "The pull request of run {key} stays as it is: it would bring {commits} into {branch}. Choose a base that has them. Or have the work done anew from {branch}: close the pull request, use yw run status, then {anew}."
            ),
        ))
    }

    /// The commands by which the work for `item` is done anew from this base.
    fn anew(&self, item: ItemId) -> String {
        let base = quoted(self.branch.as_str());
        let agrees = if self.has_fork_code {
            " --run-fork-code"
        } else {
            ""
        };
        format!("yw release {item} and yw run {item} --base {base}{agrees}")
    }

    /// What is written down of it for a run whose branch `began` at that commit and whose work was in `place`.
    pub fn written(self, began: CommitSha, place: &Workplace) -> NewBase {
        NewBase {
            base: self.base,
            branch: self.branch,
            is_there: self.is_there,
            began,
            counted_from: place.base.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the consent, the second command would be refused.
    #[test]
    fn work_is_done_anew_with_the_consent_to_the_code_of_a_fork_where_the_base_holds_that() {
        let by = |has_fork_code| {
            let chosen = Chosen {
                base: "origin/release/2".to_owned(),
                branch: "release/2".parse().unwrap(),
                is_there: false,
                before: "main".parse().unwrap(),
                has_fork_code,
            };
            chosen.anew(ItemId(42))
        };
        let commands = "yw release 42 and yw run 42 --base 'release/2'";
        assert_eq!(by(false), commands);
        assert_eq!(by(true), format!("{commands} --run-fork-code"));
    }
}
