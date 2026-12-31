//! The last release of a project, as its tags tell it.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::iter;

use thiserror::Error;

use yw_domain::commit::CommitSha;

use super::git::git;
use super::{TreeError, Trees};

/// What a tag that git shows by the commit behind it ends with.
const PEELED: &str = "^{}";

/// Why the last release of a project is not known.
#[derive(Debug, Error)]
pub enum ReleaseNotKnown {
    /// The checkout has these remotes, and nothing says which of them has the tags.
    #[error("none of the remotes {} is called origin", .0.join(", "))]
    NoRemote(Vec<String>),
    /// Git could not say.
    #[error(transparent)]
    Git(#[from] TreeError),
}

impl Trees {
    /// The tag like `pattern` with the highest version, and its commit. The remote says which tags there
    /// are, and one that only the checkout has counts too. No ref changes for that.
    ///
    /// # Errors
    /// [`ReleaseNotKnown`] when it is not known which remote to ask, when that one does not answer or does
    /// not give the commit, and when git could not be run.
    pub fn last_release(
        &self,
        pattern: &str,
    ) -> Result<Option<(String, CommitSha)>, ReleaseNotKnown> {
        let mut tags = self.tags_here(pattern)?;
        if let Some(remote) = self.remote_of_tags()? {
            tags.extend(self.tags_there(&remote, pattern)?);
        }
        let last = tags
            .into_iter()
            .max_by(|(one, _), (other, _)| by_version(one, other));
        let Some((name, at)) = last else {
            return Ok(None);
        };
        let at = CommitSha::parse(&at).map_err(TreeError::from)?;
        if self.obtain(&at, pattern)? {
            return Ok(Some((name, at)));
        }
        Err(ReleaseNotKnown::Git(TreeError::Refused {
            command: "fetch".to_owned(),
            said: format!("the commit of the tag {name} is not here"),
        }))
    }

    /// The remote that has the tags of the project. `None` where the checkout has no remote.
    fn remote_of_tags(&self) -> Result<Option<String>, ReleaseNotKnown> {
        let remotes = self.remotes()?;
        let usual = remotes.usual();
        let names = remotes.names();
        if usual.is_none() && !names.is_empty() {
            return Err(ReleaseNotKnown::NoRemote(names));
        }
        Ok(usual)
    }

    /// The tags like `pattern` that the checkout has, each with what it stands for.
    fn tags_here(&self, pattern: &str) -> Result<BTreeMap<String, String>, TreeError> {
        let shown = "--format=%(objectname)%09%(refname)%0a%(*objectname)%09%(refname)^{}";
        let listed = git(self.checkout(), ["tag", "--list", shown, pattern])?;
        Ok(tags_of(&listed))
    }

    /// Those that the `remote` has.
    fn tags_there(
        &self,
        remote: &str,
        pattern: &str,
    ) -> Result<BTreeMap<String, String>, TreeError> {
        let wanted = format!("refs/tags/{pattern}");
        let behind = format!("{wanted}{PEELED}");
        let list = ["ls-remote", "--tags", "--", remote, &wanted, &behind];
        Ok(tags_of(&self.git_remote(
            self.checkout(),
            "ls-remote",
            list,
        )?))
    }
}

/// The tags in lines of an object and a ref. What stands behind a tag comes after it and takes its place.
fn tags_of(listed: &str) -> BTreeMap<String, String> {
    let lines = listed.lines().filter_map(|line| line.split_once('\t'));
    lines
        .filter(|(object, _)| !object.is_empty())
        .filter_map(|(object, name)| {
            let name = name.strip_prefix("refs/tags/")?;
            let name = name.strip_suffix(PEELED).unwrap_or(name);
            Some((name.to_owned(), object.to_owned()))
        })
        .collect()
}

/// Orders tags by the version they tell: `v1.10` comes after `v1.9`, `v2.0-rc.1` and `v2.0-next.3` before
/// `v2.0`, and `v2.0-p1` after it and before `v2.0.1`.
fn by_version(one: &str, other: &str) -> Ordering {
    parts(one).cmp(&parts(other))
}

/// What a version is made of, in the order in which two of them go on from where they are the same.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// It is only tried out before its release, at this stage.
    Trial(Stage),
    /// Nothing more.
    End,
    /// Something is added to the version.
    Added,
    /// Letters, in small ones.
    Word(String),
    /// A number without its zeros in front. One with more digits is the greater one.
    Number(usize, String),
}

/// How near a version is to its release.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Development,
    Alpha,
    Beta,
    Preview,
    Release,
    /// It has a name that only the project knows.
    Named,
}

/// The stage that `word` means behind the number of a version, or `None` when it tells what comes after the
/// version. A single letter means a stage only with a number behind it: `1.1a` can be what comes after `1.1`.
fn stage_of(word: &str, is_numbered: bool) -> Option<Stage> {
    if !is_numbered && word.chars().nth(1).is_none() {
        return None;
    }
    match word {
        "p" | "pl" | "patch" | "hotfix" | "fix" | "bugfix" | "post" | "r" | "rev" | "sp" | "u"
        | "update" | "build" | "final" | "ga" | "release" | "stable" | "lts" => None,
        "dev" | "nightly" | "snapshot" | "canary" | "next" => Some(Stage::Development),
        "a" | "alpha" => Some(Stage::Alpha),
        "b" | "beta" => Some(Stage::Beta),
        "m" | "milestone" | "ea" | "pre" | "preview" => Some(Stage::Preview),
        "c" | "cr" | "rc" => Some(Stage::Release),
        _ => Some(Stage::Named),
    }
}

/// What a character is to a version.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sign {
    Digit,
    Letter,
    /// It begins what is added.
    Plus,
    /// It only parts what stands around it.
    Point,
}

const fn sign(one: char) -> Sign {
    match one {
        '0'..='9' => Sign::Digit,
        '-' | '_' | '+' => Sign::Plus,
        '.' | '/' => Sign::Point,
        _ => Sign::Letter,
    }
}

fn parts(tag: &str) -> Vec<Part> {
    let signs: Vec<char> = tag.chars().collect();
    let runs = signs.chunk_by(|one, next| sign(*one) == sign(*next));
    let runs = runs.map(|run| (run.first().map_or(Sign::Point, |one| sign(*one)), run));
    let runs: Vec<(Sign, String)> = runs
        .map(|(sign, run)| (sign, run.iter().collect()))
        .collect();
    let mut parts = Vec::with_capacity(runs.len() + 1);
    // Words in front of the version, and those that only tell how it was built, are no stage of it.
    let mut is_version = false;
    let mut is_built = false;
    let next = runs.iter().skip(1).map(Some).chain(iter::once(None));
    for ((sign, run), next) in runs.iter().zip(next) {
        match sign {
            Sign::Point => {}
            Sign::Plus => {
                is_built |= run.contains('+');
                parts.push(Part::Added);
            }
            Sign::Digit => {
                is_version = true;
                let digits = run.trim_start_matches('0');
                parts.push(Part::Number(digits.len(), digits.to_owned()));
            }
            Sign::Letter => {
                let word = run.to_lowercase();
                let is_numbered = next.is_some_and(|(sign, _)| *sign == Sign::Digit);
                let stage = stage_of(&word, is_numbered).filter(|_| is_version && !is_built);
                let Some(stage) = stage else {
                    parts.push(Part::Word(word));
                    continue;
                };
                // `2.0-rc1` and `2.0rc1` are the same.
                if matches!(parts.last(), Some(Part::Added)) {
                    parts.pop();
                }
                parts.push(Part::Trial(stage));
            }
        }
    }
    parts.push(Part::End);
    parts
}

#[cfg(test)]
#[path = "released_tests.rs"]
mod tests;
