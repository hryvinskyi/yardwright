//! What came into the branch of a pull request beside the work of its run.

use std::collections::HashSet;

use yw_domain::commit::CommitSha;
use yw_run::PublicationTarget;

use super::git::git;
use super::{TreeError, Trees};

/// What a run knows to be in its branch, or to come into it anyway.
#[derive(Debug, Clone, Copy)]
pub struct Known<'a> {
    /// The commit of the branch that all else was to be put on top of.
    pub work: &'a CommitSha,
    /// The commit of the base that the run works from.
    pub base: &'a CommitSha,
    /// The branch that the pull request is to go into, in the form of the settings, where it gets another one.
    pub goes_to: Option<&'a str>,
}

impl Trees {
    /// Whether the commit `shown`, at which the forge has the branch of `target`, holds commits that are not
    /// `known` and not on top of the known work either: a merge brought them in, or the work was put on top of
    /// them. Where the base that they are from stands now, and whether it is still there, says nothing of that.
    /// `base` names that one in the settings.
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
        let Known {
            work,
            base: from,
            goes_to,
        } = known;
        if shown == work {
            return Ok(false);
        }
        self.fetch_shown(base, target, shown)?;
        if let Some(goes_to) = goes_to {
            self.refresh(goes_to)?;
        }
        let without_known = [Some(work.as_str()), Some(from.as_str()), goes_to];
        let without_known = without_known
            .into_iter()
            .flatten()
            .map(|at| format!("^{at}"));
        let new = self.commits(
            ["rev-list", shown.as_str()].map(str::to_owned),
            without_known,
        )?;
        let on_top = ["rev-list", "--ancestry-path", shown.as_str()].map(str::to_owned);
        let on_top = self.commits(on_top, [format!("^{work}")])?;
        Ok(!new.is_subset(&on_top))
    }

    /// The commits that git lists for `look` without those that `known` names.
    fn commits(
        &self,
        look: impl IntoIterator<Item = String>,
        known: impl IntoIterator<Item = String>,
    ) -> Result<HashSet<String>, TreeError> {
        let look = look.into_iter().chain(known).chain(["--".to_owned()]);
        let listed = git(&self.checkout, look)?;
        Ok(listed.lines().map(str::to_owned).collect())
    }
}
