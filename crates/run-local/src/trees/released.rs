//! The last release of a project, as its tags tell it.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::iter;

use thiserror::Error;

use yw_domain::commit::CommitSha;

use super::git::{git, is_within};
use super::{TreeError, Trees};

/// What a tag that git shows by the commit behind it ends with.
const PEELED: &str = "^{}";

/// Why the last release of a project is not known.
#[derive(Debug, Error)]
pub enum ReleaseNotKnown {
    /// The checkout has these remotes, and nothing says which of them has the tags.
    #[error("none of the remotes {} is called origin", .0.join(", "))]
    NoRemote(Vec<String>),
    /// Neither the names of two tags nor their commits say which of them is the later one.
    #[error("neither of the tags {one} and {other} holds the commit of the other")]
    InNoOrder {
        /// One of them.
        one: String,
        /// The other.
        other: String,
    },
    /// Git could not say.
    #[error(transparent)]
    Git(#[from] TreeError),
}

impl Trees {
    /// The tag like `pattern` with the highest version, and its commit. The remote says which tags there
    /// are, and one that only the checkout has counts too. No ref changes for that.
    ///
    /// A word behind a version can mean what comes before it and what comes after it. Where a tag has one that
    /// is not known, the later tag is the one that holds the commit of the other.
    ///
    /// # Errors
    /// [`ReleaseNotKnown`] when it is not known which remote to ask, when that one does not answer or does
    /// not give the commit, when two tags stand in no order, and when git could not be run.
    pub fn last_release(
        &self,
        pattern: &str,
    ) -> Result<Option<(String, CommitSha)>, ReleaseNotKnown> {
        let remote = self.remote_of_tags()?;
        let mut tags = self.tags_here(pattern)?;
        if let Some(remote) = &remote {
            tags.extend(self.tags_there(remote, pattern)?);
        }
        let highest = tags
            .keys()
            .max_by(|one, other| by_version(one, other, Unknown::Before));
        let Some(highest) = highest else {
            return Ok(None);
        };
        let mut doubtful: Vec<&String> = tags
            .keys()
            .filter(|tag| by_version(tag, highest, Unknown::After).is_gt())
            .collect();
        doubtful.sort_by(|one, other| by_version(one, other, Unknown::After));
        let commit_of = |tag: &String| self.commit_of_tag(tag, &tags[tag], remote.as_deref());
        let (mut last, mut at) = (highest, commit_of(highest)?);
        for tag in doubtful {
            let commit = commit_of(tag)?;
            if is_within(self.checkout(), &commit, &at).map_err(TreeError::from)? {
                continue;
            }
            if !is_within(self.checkout(), &at, &commit).map_err(TreeError::from)? {
                return Err(ReleaseNotKnown::InNoOrder {
                    one: tag.clone(),
                    other: last.clone(),
                });
            }
            (last, at) = (tag, commit);
        }
        Ok(Some((last.clone(), at)))
    }

    /// The commit `at` which the `tag` stands, once the `remote` that has the tags gave it.
    fn commit_of_tag(
        &self,
        tag: &str,
        at: &str,
        remote: Option<&str>,
    ) -> Result<CommitSha, TreeError> {
        let at = CommitSha::parse(at)?;
        let is_here = match remote {
            Some(remote) => self.obtain_from(&at, remote)?,
            None => self.is_here(&at)?,
        };
        if is_here {
            return Ok(at);
        }
        Err(TreeError::Refused {
            command: "fetch".to_owned(),
            said: format!("the commit of the tag {tag} is not here"),
        })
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

/// How a word behind a version is read that is not known.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unknown {
    /// As one for what is tried out before the version.
    Before,
    /// As one for what comes after it.
    After,
}

/// Orders tags by the version they tell: `v1.10` comes after `v1.9`, `v2.0-rc.1` before `v2.0`, and `v2.0-p1`
/// after it and before `v2.0.1`.
fn by_version(one: &str, other: &str, unknown: Unknown) -> Ordering {
    parts(one, unknown).cmp(&parts(other, unknown))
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
    /// A word that is not known, read as one for what comes after the version.
    Unknown,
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
    /// It has a name that is not known.
    Named,
}

/// What a word means behind the number of a version.
enum Meaning {
    /// A stage before that version.
    Stage(Stage),
    /// What comes after it.
    Later,
    /// It is not known.
    Unknown,
}

/// What `word` means behind the number of a version. A single letter means a stage only with a number behind
/// it: `1.1a` can be what comes after `1.1`.
fn meaning_of(word: &str, is_numbered: bool) -> Meaning {
    if !is_numbered && word.chars().nth(1).is_none() {
        return Meaning::Later;
    }
    match word {
        "p" | "pl" | "patch" | "hotfix" | "fix" | "bugfix" | "post" | "r" | "rev" | "sp" | "u"
        | "update" | "build" | "final" | "ga" | "release" | "stable" | "lts" => Meaning::Later,
        "dev" | "nightly" | "snapshot" | "canary" | "next" => Meaning::Stage(Stage::Development),
        "a" | "alpha" => Meaning::Stage(Stage::Alpha),
        "b" | "beta" => Meaning::Stage(Stage::Beta),
        "m" | "milestone" | "ea" | "pre" | "preview" => Meaning::Stage(Stage::Preview),
        "c" | "cr" | "rc" => Meaning::Stage(Stage::Release),
        _ => Meaning::Unknown,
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

fn parts(tag: &str, unknown: Unknown) -> Vec<Part> {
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
                let meaning = if is_version && !is_built {
                    meaning_of(&word, is_numbered)
                } else {
                    Meaning::Later
                };
                let part = match (meaning, unknown) {
                    (Meaning::Later, _) => {
                        parts.push(Part::Word(word));
                        continue;
                    }
                    (Meaning::Stage(stage), _) => Part::Trial(stage),
                    (Meaning::Unknown, Unknown::Before) => Part::Trial(Stage::Named),
                    (Meaning::Unknown, Unknown::After) => Part::Unknown,
                };
                // `2.0-rc1` and `2.0rc1` are the same.
                if matches!(parts.last(), Some(Part::Added)) {
                    parts.pop();
                }
                parts.push(part);
            }
        }
    }
    parts.push(Part::End);
    parts
}

#[cfg(test)]
#[path = "released_tests.rs"]
mod tests;
