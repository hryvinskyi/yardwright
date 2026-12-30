//! How the commits of a clone stand to each other. A clone may lack commits, or the way between two of
//! them: then it does not know, and says so.

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;

use serde::Serialize;
use yw_code_model::snapshot::Revision;

use super::{Repo, command, output, text};
use crate::error::{Error, Result};

/// How a commit stands to an earlier known one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// They are the same.
    Same,
    /// It comes after the known one.
    After,
    /// It comes before the known one.
    Before,
    /// Each has commits that the other does not have.
    Apart,
    /// This clone does not have the known one, or not the whole way to it.
    Unknown,
}

/// How many commits two states have that the other one does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Distance {
    /// Those that only the first has.
    pub ahead: u64,
    /// Those that only the second has.
    pub behind: u64,
}

/// The commits of a clone.
#[derive(Debug, Clone, Copy)]
pub struct History<'g> {
    repo: &'g Repo,
}

impl<'g> History<'g> {
    pub(crate) const fn of(repo: &'g Repo) -> Self {
        Self { repo }
    }

    /// The commit that a name stands for.
    ///
    /// # Errors
    /// [`Error::Revision`] when it stands for none here.
    pub fn revision(&self, name: &str) -> Result<Revision> {
        self.repo.revision(name)
    }

    /// The branch that is checked out; none when a commit is checked out by itself.
    pub fn branch(&self) -> Option<String> {
        let told = text(&self.repo.root, &["symbolic-ref", "-q", "HEAD"]).ok()?;
        let branch = told.trim_end().strip_prefix("refs/heads/")?;
        Some(branch.to_owned())
    }

    /// Whether this clone has the commit.
    ///
    /// # Errors
    /// [`Error`] when Git cannot be started.
    pub fn holds(&self, revision: &Revision) -> Result<bool> {
        let commit = format!("{revision}^{{commit}}");
        self.says(&["cat-file", "-e", &commit])
            .map(|told| told == Some(true))
    }

    /// How a commit stands to a known one.
    ///
    /// # Errors
    /// [`Error`] when Git does not answer.
    pub fn order(&self, known: &Revision, one: &Revision) -> Result<Order> {
        if known == one {
            return Ok(Order::Same);
        }
        if !self.holds(known)? {
            return Ok(Order::Unknown);
        }
        if self.is_ancestor(known, one)? {
            return Ok(Order::After);
        }
        if self.is_ancestor(one, known)? {
            return Ok(Order::Before);
        }
        // Where the history was cut off, one may lead to the other all the same.
        Ok(if self.is_shallow()? {
            Order::Unknown
        } else {
            Order::Apart
        })
    }

    /// The commits that a branch stands at in this clone: what was last fetched of it, and its own.
    ///
    /// # Errors
    /// [`Error`] when Git does not answer.
    pub fn tips(&self, branch: &str) -> Result<Vec<Revision>> {
        let (fetched, own) = (self.fetched(branch)?, self.own(branch)?);
        let mut tips: Vec<_> = fetched.into_iter().chain(own).collect();
        tips.dedup();
        Ok(tips)
    }

    /// Whether a branch stands at a commit now, for all that this clone knows. A state of the branch
    /// here that does not follow what was fetched of it is an old one, or one that nobody else has.
    ///
    /// # Errors
    /// [`Error`] when Git does not answer.
    pub fn is_tip(&self, branch: &str, one: &Revision) -> Result<bool> {
        let Some(fetched) = self.fetched(branch)? else {
            return Ok(self.own(branch)?.as_ref() == Some(one));
        };
        if fetched == *one {
            return Ok(true);
        }
        Ok(self.own(branch)?.as_ref() == Some(one) && self.is_ancestor(&fetched, one)?)
    }

    fn fetched(&self, branch: &str) -> Result<Option<Revision>> {
        self.named(&format!("refs/remotes/origin/{branch}"))
    }

    fn own(&self, branch: &str) -> Result<Option<Revision>> {
        self.named(&format!("refs/heads/{branch}"))
    }

    fn named(&self, reference: &str) -> Result<Option<Revision>> {
        match self.repo.revision(reference) {
            Ok(revision) => Ok(Some(revision)),
            Err(Error::Revision) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Where a commit left the line that all of these lie on; none when it never was on it, as far as
    /// this clone knows.
    ///
    /// # Errors
    /// [`Error`] when Git does not answer.
    pub fn left_at(&self, one: &Revision, line: &[Revision]) -> Result<Option<Revision>> {
        if line.is_empty() {
            return Ok(None);
        }
        let mut args = vec!["merge-base", one.as_str()];
        args.extend(line.iter().map(Revision::as_str));
        let done = command(&self.repo.root).args(&args).output()?;
        match done.status.code() {
            Some(0) => {
                let told = String::from_utf8(done.stdout).map_err(|_| Error::Git)?;
                let base = Revision::parse(told.trim_end()).map_err(|_| Error::Git)?;
                Ok(Some(base))
            }
            Some(1) => Ok(None),
            _ => Err(Error::Git),
        }
    }

    /// How many commits each of two has that the other does not have.
    ///
    /// # Errors
    /// [`Error`] when this clone lacks one of them.
    pub fn distance(&self, one: &Revision, other: &Revision) -> Result<Distance> {
        let range = format!("{one}...{other}");
        let args = ["rev-list", "--count", "--left-right", &range, "--"];
        let told = text(&self.repo.root, &args)?;
        let (ahead, behind) = told.trim_end().split_once('\t').ok_or(Error::Git)?;
        let number = |text: &str| text.parse().map_err(|_| Error::Git);
        Ok(Distance {
            ahead: number(ahead)?,
            behind: number(behind)?,
        })
    }

    /// The most files on the disk that may differ from a commit: those that Git takes for changed without
    /// reading them, and those that it does not track.
    ///
    /// # Errors
    /// [`Error`] when this clone lacks the commit.
    pub fn files_since(&self, revision: &Revision) -> Result<u64> {
        let changed = [
            "diff-index",
            "--name-only",
            "--no-renames",
            "-z",
            revision.as_str(),
            "--",
        ];
        let new = ["ls-files", "--others", "--exclude-standard", "-z"];
        let count = |args: &[&str]| -> Result<usize> {
            let told = output(&self.repo.root, args)?;
            Ok(told
                .split(|byte| *byte == 0)
                .filter(|path| !path.is_empty())
                .count())
        };
        let files = count(&changed)?.saturating_add(count(&new)?);
        Ok(u64::try_from(files).unwrap_or(u64::MAX))
    }

    /// Whether the history of this clone was cut off.
    ///
    /// # Errors
    /// [`Error`] when Git does not answer.
    pub fn is_shallow(&self) -> Result<bool> {
        let told = text(&self.repo.root, &["rev-parse", "--is-shallow-repository"])?;
        Ok(told.trim_end() == "true")
    }

    fn is_ancestor(&self, one: &Revision, other: &Revision) -> Result<bool> {
        let args = ["merge-base", "--is-ancestor", one.as_str(), other.as_str()];
        self.says(&args)?.ok_or(Error::Git)
    }

    /// What Git says to a question that it answers by its status: 0 is yes and 1 is no. None for any
    /// other.
    fn says(&self, args: &[&str]) -> Result<Option<bool>> {
        let done = command(&self.repo.root).args(args).output()?;
        Ok(match done.status.code() {
            Some(0) => Some(true),
            Some(1) => Some(false),
            _ => None,
        })
    }
}
