//! What a branch takes along into another base, and what the short name of a commit stands for.

use yw_domain::commit::CommitSha;
use yw_run::PublicationTarget;

use super::{TreeError, Trees, git, run};

/// The base that a branch is to leave for another one, in the form of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaves<'a> {
    /// It is there and is asked for its commits now.
    Asked(&'a str),
    /// It may be gone, as the branch of a merged pull request is. The commit is the newest one that the
    /// work was known to hold of it.
    Gone(&'a str, &'a CommitSha),
}

impl Trees {
    /// How many commits of the base that `head` `leaves` are in `head` and not in `to`: a pull request of
    /// `head` would bring them into `to` with its own. `to` is read as the checkout has it.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot say, and when a base that is there cannot be fetched.
    pub fn taken_along(
        &self,
        head: &CommitSha,
        leaves: Leaves<'_>,
        to: &str,
    ) -> Result<u32, TreeError> {
        let shared = match leaves {
            Leaves::Asked(base) => {
                self.refresh(base)?;
                self.shared_with(head, base)?
            }
            Leaves::Gone(base, last) => {
                match self.refresh(base).and(self.shared_with(head, base)) {
                    Ok(shared) => shared,
                    // Without the remote's word, what is here of the base may be older than what the work holds.
                    Err(_) => vec![last.to_string()],
                }
            }
        };
        let not_there = format!("^{to}");
        let look = ["rev-list", "--count"].map(str::to_owned).into_iter();
        let look = look.chain(shared).chain([not_there, "--".to_owned()]);
        let counted = git(&self.checkout, look)?;
        counted
            .parse()
            .map_err(|_| TreeError::WorkChanged("git did not count the commits of the old base"))
    }

    /// The commits where `head` left `base`, which hold all that `head` has of it.
    fn shared_with(&self, head: &CommitSha, base: &str) -> Result<Vec<String>, TreeError> {
        let look = ["merge-base", "--all", head.as_str(), base];
        Ok(git(&self.checkout, look)?
            .lines()
            .map(str::to_owned)
            .collect())
    }

    /// Brings the commits of the branch that `target` is on from the forge, and changes no branch here.
    ///
    /// # Errors
    /// [`TreeError`] when the branch cannot be fetched from where work against `base` goes.
    pub fn bring_here(&self, base: &str, target: &PublicationTarget) -> Result<(), TreeError> {
        let destination = self.checked_destination(base, target)?;
        let branch = format!("refs/heads/{}", target.branch);
        self.fetch(&self.checkout, &destination, &branch)
    }

    /// Whether `name`, whole or only its beginning, stands for `commit` and for nothing else that the
    /// checkout has.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn means(&self, name: &CommitSha, commit: &CommitSha) -> Result<bool, TreeError> {
        if name == commit {
            return Ok(true);
        }
        if !commit.as_str().starts_with(name.as_str()) {
            return Ok(false);
        }
        let look = format!("--disambiguate={name}");
        let found = run(&self.checkout, ["rev-parse", &look])?;
        let found = String::from_utf8_lossy(&found.stdout);
        Ok(found.lines().all(|found| found == commit.as_str()))
    }
}
