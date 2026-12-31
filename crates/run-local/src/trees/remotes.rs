//! The remotes of a checkout, by which the name of a base says where the work against it goes.

use std::collections::BTreeSet;
use std::fmt;

use thiserror::Error;

use yw_domain::radar::{BranchName, is_no_branch};
use yw_domain::run::setup::BranchPrefix;

use super::git::{git, run};
use super::names::as_compared;
use super::{TreeError, Trees};

/// The remotes of a checkout, by their names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Remotes(BTreeSet<String>);

/// Why a branch cannot be the base in place of another.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NotBeside {
    /// The work would go elsewhere.
    #[error(
        "'{branch}' is a branch of the remote {remote} here, and the work of runs goes to {goes_to}"
    )]
    OtherRemote {
        /// The branch.
        branch: BranchName,
        /// The remote its name leads to.
        remote: String,
        /// The remote the work goes to.
        goes_to: String,
    },
    /// Git takes the name for something else, or finds nothing by it.
    #[error(
        "there is no branch by the name '{0}' alone: name one without its remote, and not as HEAD, refs/… or a commit"
    )]
    NoBranch(BranchName),
}

/// Where a branch is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchPlace {
    /// In the checkout.
    Here,
    /// At the remote of this name.
    Remote(String),
}

impl fmt::Display for BranchPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Here => f.write_str("on this machine"),
            Self::Remote(remote) => write!(f, "at the remote {remote}"),
        }
    }
}

/// The branches that can be the base in place of another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bases {
    /// By their names, without the remote.
    pub names: Vec<BranchName>,
    /// Whether these are all there are: the remote was asked, and not only what was last fetched of it.
    pub are_all: bool,
}

/// A name that branches are to be made by.
#[derive(Clone, Copy)]
pub(super) enum Wanted<'a> {
    /// One branch has it.
    Itself(&'a str),
    /// All that are made lie beneath it.
    AllBeneath(&'a str),
}

impl Wanted<'_> {
    /// Whether nothing can be made by the name while there is `branch`: Git keeps no branch beneath
    /// another one, and some disks take the same letters in another case for the same name.
    pub(super) fn is_kept_from_by(self, branch: &str) -> bool {
        let branch = as_compared(branch);
        match self {
            Self::Itself(name) => {
                let name = as_compared(name);
                leads_to(&branch, &name) || leads_to(&name, &branch)
            }
            Self::AllBeneath(name) => leads_to(&branch, &as_compared(name)),
        }
    }
}

/// Whether `name` is `on_the_way` or lies beneath it.
fn leads_to(on_the_way: &str, name: &str) -> bool {
    name.strip_prefix(on_the_way)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The remote that work against a base is pushed to: the one the base is a branch of, else `origin`.
pub(super) fn published_to(remote: Option<String>) -> String {
    remote.unwrap_or_else(|| "origin".to_owned())
}

impl Remotes {
    /// The remotes of these names.
    pub fn new(names: impl IntoIterator<Item = String>) -> Self {
        Self(names.into_iter().collect())
    }

    /// Their names.
    pub(super) fn names(&self) -> Vec<String> {
        self.0.iter().cloned().collect()
    }

    /// The remote to ask for what no name leads to: the one that work goes to when nothing names another, or
    /// else the only one. `None` when there is none, or nothing says which of several it is.
    pub(super) fn usual(&self) -> Option<String> {
        let usual = published_to(None);
        if self.0.contains(&usual) {
            return Some(usual);
        }
        self.0.first().filter(|_| self.0.len() == 1).cloned()
    }

    /// The remote `base` is a branch of, if it is one, and the branch's name there.
    pub fn split<'b>(&self, base: &'b str) -> (Option<String>, &'b str) {
        // The name of a remote can hold a slash itself.
        let of_remote = |remote: &String| {
            let branch = base.strip_prefix(remote.as_str())?.strip_prefix('/')?;
            Some((Some(remote.clone()), branch))
        };
        self.0
            .iter()
            .rev()
            .find_map(of_remote)
            .unwrap_or((None, base))
    }

    /// The branch `branch` where `base` is one: of the same remote, or of the checkout itself.
    ///
    /// # Errors
    /// [`NotBeside`] when work against it would go to another remote than work against `base`, and when
    /// no branch has such a name, or it is told with its remote where that is known.
    pub fn beside(&self, base: &str, branch: &BranchName) -> Result<String, NotBeside> {
        let of = self.split(base).0;
        let is_told_twice = of.is_some() && self.split(branch.as_str()).0 == of;
        let named = of
            .as_ref()
            .map_or_else(|| branch.to_string(), |remote| format!("{remote}/{branch}"));
        let (remote, name) = self.split(&named);
        if is_told_twice || is_no_branch(name) {
            return Err(NotBeside::NoBranch(branch.clone()));
        }
        let (goes_to, remote) = (published_to(of), published_to(remote));
        if remote == goes_to {
            return Ok(named);
        }
        Err(NotBeside::OtherRemote {
            branch: branch.clone(),
            remote,
            goes_to,
        })
    }
}

/// The names among `refs` that lie under `folder`, without it.
pub(super) fn names_under<'r>(folder: &str, refs: impl Iterator<Item = &'r str>) -> Vec<String> {
    refs.filter_map(|name| name.strip_prefix(folder))
        .map(str::to_owned)
        .collect()
}

fn first_in_the_way(
    wanted: Wanted<'_>,
    branches: &[String],
) -> Result<Option<BranchName>, TreeError> {
    let mut branches = branches.iter();
    let by = branches.find(|branch| wanted.is_kept_from_by(branch));
    Ok(by.map(|branch| BranchName::parse(branch)).transpose()?)
}

impl Trees {
    /// The remote `base` is a branch of, if it is one, and the branch's name there.
    pub(super) fn split<'b>(&self, base: &'b str) -> Result<(Option<String>, &'b str), TreeError> {
        if !base.contains('/') {
            return Ok((None, base));
        }
        let (remote, branch) = self.remotes()?.split(base);
        Ok((remote, branch))
    }

    /// The remotes of the checkout.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list them.
    pub fn remotes(&self) -> Result<Remotes, TreeError> {
        let listed = git(&self.checkout, ["remote"])?;
        Ok(Remotes::new(listed.lines().map(str::to_owned)))
    }

    /// The branch `branch` where `base` is one: of the same remote, or of the checkout itself.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes, when work against that branch would go to another
    /// remote than work against `base`, and when the checkout is to have the branch and does not.
    pub fn beside(&self, base: &str, branch: &BranchName) -> Result<String, TreeError> {
        let remotes = self.remotes()?;
        let named = remotes.beside(base, branch)?;
        // A remote can have got the branch since it was last asked.
        if remotes.split(&named).0.is_some() || self.has_branch(branch)? {
            return Ok(named);
        }
        Err(NotBeside::NoBranch(branch.clone()).into())
    }

    /// The branches of the remote that [`Self::beside`] takes in place of `base`, as the remote has them
    /// now, or as they were last fetched where it does not answer.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes or the branches of the checkout.
    pub fn bases_beside(&self, base: &str) -> Result<Bases, TreeError> {
        let remotes = self.remotes()?;
        let there = self
            .push_destination(base)
            .and_then(|destination| self.remote_branches(&destination));
        let (mut named, are_all) = match there {
            Ok(named) => (named, true),
            Err(error) => {
                tracing::debug!(%error, "the branches of the remote could not be read");
                let fetched = format!("refs/remotes/{}/", self.remote_of(base)?);
                (self.kept_under(&fetched)?, false)
            }
        };
        if remotes.split(base).0.is_none() {
            let here = self.named_here()?;
            named.retain(|name| here.contains(name));
        }
        let names = named
            .iter()
            .filter_map(|name| BranchName::parse_base(name).ok())
            .filter(|name| remotes.beside(base, name).is_ok())
            .collect();
        Ok(Bases { names, are_all })
    }

    /// The branches of the checkout that Git finds by their names alone. It tells one with more in front
    /// where a tag has the name too.
    fn named_here(&self) -> Result<BTreeSet<String>, TreeError> {
        let list = [
            "-c",
            "core.warnAmbiguousRefs=false",
            "for-each-ref",
            "--format=%(refname:short)",
            "refs/heads/",
        ];
        let listed = git(&self.checkout, list)?;
        Ok(listed.lines().map(str::to_owned).collect())
    }

    /// Whether Git takes `name` for a branch of the checkout. By a name alone it finds tags, branches of
    /// remotes and marks of its own as well.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn has_branch(&self, name: &BranchName) -> Result<bool, TreeError> {
        let branch = format!("refs/heads/{name}");
        let kept = run(&self.checkout, ["show-ref", "--verify", "--quiet", &branch])?;
        let asked = ["rev-parse", "--verify", "--quiet", "--symbolic-full-name"];
        let found = run(&self.checkout, asked.into_iter().chain([name.as_str()]))?;
        // A branch can stand for another one, whose name Git then answers.
        let is_found = String::from_utf8_lossy(&found.stdout).starts_with("refs/heads/");
        Ok(kept.status.success() && is_found)
    }

    /// Whether the checkout has `base` as a branch that it fetched from a remote.
    ///
    /// # Errors
    /// [`TreeError`] when git could not be run.
    pub fn has_fetched(&self, base: &str) -> Result<bool, TreeError> {
        let branch = format!("refs/remotes/{base}");
        let kept = run(&self.checkout, ["show-ref", "--verify", "--quiet", &branch])?;
        Ok(kept.status.success())
    }

    /// The remote a branch published against `base` is pushed to: the one `base` is a branch of,
    /// else `origin`.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes.
    pub fn remote_of(&self, base: &str) -> Result<String, TreeError> {
        Ok(published_to(self.split(base)?.0))
    }

    /// The branch that keeps Git from making any that begins with `prefix`: one of the checkout, or one
    /// of the remote that work against `base` goes to, as that was last fetched.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes or the branches.
    pub fn in_the_way_of(
        &self,
        prefix: &BranchPrefix,
        base: &str,
    ) -> Result<Option<BranchName>, TreeError> {
        let mut kept = self.kept_under("refs/heads/")?;
        kept.extend(self.kept_under(&format!("refs/remotes/{}/", self.remote_of(base)?))?);
        first_in_the_way(Wanted::AllBeneath(prefix.as_str()), &kept)
    }

    /// Proves that a branch of just the name `wanted` can be made in the checkout and, where it `goes_to` the
    /// remote that work against a base goes to, at that one too, as it is now.
    pub(super) fn require_free(
        &self,
        wanted: &BranchName,
        goes_to: Option<&str>,
    ) -> Result<(), TreeError> {
        let here = self.kept_under("refs/heads/")?;
        Self::require_unhindered(wanted, &here, BranchPlace::Here)?;
        let Some(base) = goes_to else {
            return Ok(());
        };
        let there = self.remote_branches(&self.push_destination(base)?)?;
        let remote = BranchPlace::Remote(self.remote_of(base)?);
        Self::require_unhindered(wanted, &there, remote)
    }

    /// Proves that none of `branches`, which are `at` one place, keeps `wanted` from being made there.
    pub(super) fn require_unhindered(
        wanted: &BranchName,
        branches: &[String],
        at: BranchPlace,
    ) -> Result<(), TreeError> {
        match first_in_the_way(Wanted::Itself(wanted.as_str()), branches)? {
            None => Ok(()),
            Some(by) => Err(TreeError::NameTaken {
                wanted: wanted.clone(),
                by,
                at,
            }),
        }
    }

    /// The names that the checkout keeps under `folder`, without it.
    pub(super) fn kept_under(&self, folder: &str) -> Result<Vec<String>, TreeError> {
        let list = ["for-each-ref", "--format=%(refname)", folder];
        Ok(names_under(folder, git(&self.checkout, list)?.lines()))
    }

    /// The name of the branch `base` is on the forge.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot list the remotes.
    pub fn forge_branch<'b>(&self, base: &'b str) -> Result<&'b str, TreeError> {
        Ok(self.split(base)?.1)
    }
}
