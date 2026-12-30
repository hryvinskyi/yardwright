//! What came into the branch of a pull request beside the work of its run.

use std::collections::HashMap;

use yw_domain::commit::CommitSha;
use yw_run::PublicationTarget;

use super::git::git;
use super::{TreeError, Trees};

/// What a run knows of its branch and of what can come there.
#[derive(Debug, Clone, Copy)]
pub struct Known<'a> {
    /// The commit of the branch that all else was to be put on top of.
    pub work: &'a CommitSha,
    /// The commit of the base that the run works from.
    pub base: &'a CommitSha,
    /// The branch that the pull request is to go into, in the form of the settings, where it gets another one.
    pub goes_to: Option<&'a str>,
    /// Commits with which the code of a fork comes along.
    pub with_fork_code: &'a [CommitSha],
}

impl Trees {
    /// Whether the branch of `target`, which the forge has at the commit `shown`, got something else than commits
    /// that were put on the known work one after the other. A merge of what is `known` is one of those. A merge of
    /// anything else is not, nor is a commit with the code of a fork, or the work put on top of other commits.
    /// Where the base stands now, and whether it is still there, says nothing of that. `base` is its name in the
    /// settings.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say, or what is not here yet cannot be fetched.
    pub fn has_got_more(
        &self,
        base: &str,
        target: &PublicationTarget,
        shown: &CommitSha,
        known: Known<'_>,
    ) -> Result<bool, TreeError> {
        if shown == known.work {
            return Ok(false);
        }
        self.fetch_shown(base, target, shown)?;
        if let Some(goes_to) = known.goes_to {
            self.refresh(goes_to)?;
        }
        let without = [
            Some(known.work.as_str()),
            Some(known.base.as_str()),
            known.goes_to,
        ];
        let without = without.into_iter().flatten().map(|at| format!("^{at}"));
        let look = ["rev-list", "--parents", shown.as_str()].map(str::to_owned);
        let look = look.into_iter().chain(without).chain(["--".to_owned()]);
        let listed = git(&self.checkout, look)?;
        let new = listed.lines().filter_map(|line| {
            let mut commits = line.split(' ');
            Some((commits.next()?, commits.collect()))
        });
        let new: HashMap<&str, Vec<&str>> = new.collect();
        Ok(!new.is_empty() && !are_on_top(&new, shown, known))
    }
}

/// Whether the `new` commits, each with its parents, are one line from `shown` down to the known work, without a
/// commit that brings the code of a fork.
fn are_on_top(new: &HashMap<&str, Vec<&str>>, shown: &CommitSha, known: Known<'_>) -> bool {
    let work = known.work.as_str();
    let mut at = shown.as_str();
    while at != work {
        let has_fork_code = known.with_fork_code.iter().any(|its| its.as_str() == at);
        let Some(parents) = new.get(at).filter(|_| !has_fork_code) else {
            return false;
        };
        let mut below = parents
            .iter()
            .filter(|parent| **parent == work || new.contains_key(**parent));
        let (Some(next), None) = (below.next(), below.next()) else {
            return false;
        };
        at = next;
    }
    true
}
