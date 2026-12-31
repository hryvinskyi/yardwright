//! What came into the branch of a pull request beside the work of its run.

use std::collections::HashMap;

use yw_domain::commit::CommitSha;
use yw_run::PublicationTarget;

use super::git::{git, is_within};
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
        if new.is_empty() {
            return Ok(false);
        }
        let Some(lowest) = below_the_line(&new, shown, known) else {
            return Ok(true);
        };
        Ok(!is_within(
            &self.checkout,
            known.work,
            &CommitSha::parse(lowest)?,
        )?)
    }
}

/// Where the line ends that the `new` commits, each with its parents, are from `shown` down: at the known work, or
/// at a commit all of whose parents are known. None where they are more than one line, or one of them brings the
/// code of a fork.
fn below_the_line<'a>(
    new: &HashMap<&'a str, Vec<&'a str>>,
    shown: &'a CommitSha,
    known: Known<'a>,
) -> Option<&'a str> {
    let work = known.work.as_str();
    let mut at = shown.as_str();
    while at != work {
        let has_fork_code = known.with_fork_code.iter().any(|its| its.as_str() == at);
        let parents = new.get(at).filter(|_| !has_fork_code)?;
        let mut below = parents
            .iter()
            .filter(|parent| **parent == work || new.contains_key(**parent));
        at = match (below.next(), below.next()) {
            (Some(next), None) => next,
            (None, _) => break,
            (Some(_), Some(_)) => return None,
        };
    }
    Some(at)
}
