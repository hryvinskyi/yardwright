//! The last release of a project, as its tags tell it.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use thiserror::Error;

use yw_domain::commit::CommitSha;

use super::git::{git, is_within, run};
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
    /// The remote did not give what this tag stands for.
    #[error("the commit of the tag {0} is not here, and the remote did not give it")]
    NotGiven(String),
    /// Git could not say.
    #[error(transparent)]
    Git(#[from] TreeError),
}

impl Trees {
    /// The tag like `pattern` with the highest version, and its commit. The remote says which tags there
    /// are, and one that only the checkout has counts too. No ref changes for that.
    ///
    /// A word behind a version can mean what comes before it and what comes after it, and two different words
    /// say nothing of each other, but for single letters, which count by the alphabet. Where the names leave it open, the last release is the tag that holds the
    /// commits of the others. A tag that stands for no commit is no release.
    ///
    /// # Errors
    /// [`ReleaseNotKnown`] when it is not known which remote to ask, when that one does not answer or does
    /// not give a commit, when two tags stand in no order, and when git could not be run.
    pub fn last_release(
        &self,
        pattern: &str,
    ) -> Result<Option<(String, CommitSha)>, ReleaseNotKnown> {
        let remote = self.remote_of_tags()?;
        let mut tags = self.tags_here(pattern)?;
        if let Some(remote) = &remote {
            tags.extend(self.tags_there(remote, pattern)?);
        }
        loop {
            let mut found = Vec::new();
            let mut no_release = None;
            for tag in highest(tags.keys()) {
                match self.commit_of_tag(tag, &tags[tag], remote.as_deref())? {
                    Some(commit) => found.push((tag.clone(), commit)),
                    None => no_release = Some(tag.clone()),
                }
            }
            match no_release {
                Some(tag) => tags.remove(&tag),
                None => return self.last_of(found),
            };
        }
    }

    /// The one of the tags `found` that holds the commits of all of them. Of several at one commit it is the one
    /// with the shortest name.
    fn last_of(
        &self,
        mut found: Vec<(String, CommitSha)>,
    ) -> Result<Option<(String, CommitSha)>, ReleaseNotKnown> {
        found.sort_by_key(|(tag, _)| tag.len());
        let holds = |head: &CommitSha, commit: &CommitSha| {
            is_within(self.checkout(), commit, head).map_err(TreeError::from)
        };
        let mut tags = found.iter();
        let Some(mut last) = tags.next() else {
            return Ok(None);
        };
        for tag in tags {
            if !holds(&last.1, &tag.1)? && holds(&tag.1, &last.1)? {
                last = tag;
            }
        }
        for (tag, commit) in &found {
            if !holds(&last.1, commit)? {
                return Err(ReleaseNotKnown::InNoOrder {
                    one: tag.clone(),
                    other: last.0.clone(),
                });
            }
        }
        Ok(Some(last.clone()))
    }

    /// The commit `at` which the `tag` stands, once the `remote` that has the tags gave it. `None` when it
    /// stands for something else, such as a file.
    fn commit_of_tag(
        &self,
        tag: &str,
        at: &str,
        remote: Option<&str>,
    ) -> Result<Option<CommitSha>, ReleaseNotKnown> {
        let commit = CommitSha::parse(at).map_err(TreeError::from)?;
        let is_here = match remote {
            Some(remote) => self.obtain_from(&commit, remote)?,
            None => self.is_here(&commit)?,
        };
        if is_here {
            return Ok(Some(commit));
        }
        let object = run(self.checkout(), ["cat-file", "-e", at]).map_err(TreeError::from)?;
        if object.status.success() {
            Ok(None)
        } else {
            Err(ReleaseNotKnown::NotGiven(tag.to_owned()))
        }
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

/// Those of the `tags` that no other one is known to come after.
fn highest<'a>(tags: impl Iterator<Item = &'a String>) -> Vec<&'a String> {
    let mut highest: Vec<(&String, Vec<Part>)> = Vec::new();
    for tag in tags {
        let version = parts(tag);
        let is_before = |one: &[Part], other: &[Part]| in_order(one, other) == Some(Ordering::Less);
        if highest.iter().any(|(_, other)| is_before(&version, other)) {
            continue;
        }
        highest.retain(|(_, other)| !is_before(other, &version));
        highest.push((tag, version));
    }
    highest.into_iter().map(|(tag, _)| tag).collect()
}

/// Orders versions: `v1.10` comes after `v1.9`, `v2.0-rc.1` before `v2.0`, and `v2.0-p1` after it and before
/// `v2.0.1`. `None` when their names leave it open.
fn in_order(one: &[Part], other: &[Part]) -> Option<Ordering> {
    let mut pairs = one.iter().zip(other);
    let Some(place) = pairs.position(|(one, other)| one != other) else {
        return Some(Ordering::Equal);
    };
    let before = place.checked_sub(1).and_then(|before| one.get(before));
    let (Some(one), Some(other)) = (one.get(place), other.get(place)) else {
        return Some(Ordering::Equal);
    };
    // The number of `2.0-rc.1` counts the word before it, and makes no version with one more number.
    let is_counted = matches!(
        before,
        Some(Part::Trial(_) | Part::Later(_) | Part::Unknown(_))
    );
    let says_nothing = |part: &Part, beside: &Part| match part {
        Part::Unknown(_) => is_counted || !matches!(beside, Part::Number(..)),
        // `2.0-p` is the first of `2.0-p1` and `2.0-p2`.
        Part::Later(word) => match beside {
            Part::Letter(letter) => letter != word,
            Part::Later(_) | Part::Added => true,
            Part::Number(..) => is_counted,
            Part::Trial(_) | Part::End | Part::Word(_) | Part::Unknown(_) => false,
        },
        Part::Letter(_) => match beside {
            Part::Added => true,
            Part::Number(..) => is_counted,
            Part::Trial(_)
            | Part::End
            | Part::Word(_)
            | Part::Letter(_)
            | Part::Later(_)
            | Part::Unknown(_) => false,
        },
        // One of `1.9` and `v2.0` got or lost the letters in front.
        Part::Word(_) => matches!(beside, Part::Number(..)),
        Part::Trial(_) | Part::End | Part::Added | Part::Number(..) => false,
    };
    let is_open = says_nothing(one, other) || says_nothing(other, one);
    (!is_open).then(|| one.cmp(other))
}

/// What a version is made of, in the order in which two of them go on from where they are the same.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    /// It is only tried out before its release, at this stage.
    Trial(Stage),
    /// Nothing more.
    End,
    /// Something is added to the version.
    Added,
    /// Letters in front of the version, in small ones.
    Word(String),
    /// A letter that counts what comes after the version: `1.1a`, `1.1b`.
    Letter(String),
    /// A word for what comes after the version, or that tells how it was built.
    Later(String),
    /// A word that is not known. It can mean anything but a version with one more number.
    Unknown(String),
    /// A number without its zeros in front. One with more digits is the greater one.
    Number(usize, String),
}

/// How near a version is to its release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Development,
    Alpha,
    Beta,
    Preview,
    Release,
}

/// What a word means behind the number of a version.
enum Meaning {
    /// A stage before that version.
    Stage(Stage),
    /// What comes after it, by the order of the alphabet.
    Letter,
    /// What comes after it.
    Later,
    /// It is not known.
    Unknown,
}

/// What `word` means behind the number of a version. A single letter means a stage only with a number behind
/// it: `1.1a` can be what comes after `1.1`.
fn meaning_of(word: &str, is_numbered: bool) -> Meaning {
    if !is_numbered && word.chars().nth(1).is_none() {
        return Meaning::Letter;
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

/// Whether the run at `place` only parts a word from its number, as in `2.0-b.1` and `2.0-rc-1`. The letter
/// of `1.1a.1` counts by itself, and what stands behind a plus tells how the version was built.
fn parts_a_number(runs: &[(Sign, String)], place: usize) -> bool {
    let at = |place: Option<usize>| place.and_then(|place| runs.get(place));
    let is_digit = |run: Option<&(Sign, String)>| run.is_some_and(|(sign, _)| *sign == Sign::Digit);
    let is_word = at(place.checked_sub(1)).is_some_and(|(sign, word)| {
        let is_apart = !is_digit(at(place.checked_sub(2)));
        *sign == Sign::Letter && (is_apart || word.chars().nth(1).is_some())
    });
    let can_part = at(Some(place)).is_some_and(|(sign, run)| match sign {
        Sign::Point => true,
        Sign::Plus => !run.contains('+'),
        Sign::Digit | Sign::Letter => false,
    });
    is_word && can_part && is_digit(at(Some(place + 1)))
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
    let sign_at = |place: usize| runs.get(place).map(|(sign, _)| *sign);
    for (place, (sign, run)) in runs.iter().enumerate() {
        match sign {
            Sign::Point => {}
            Sign::Plus => {
                is_built |= run.contains('+');
                if !(is_version && parts_a_number(&runs, place)) {
                    parts.push(Part::Added);
                }
            }
            Sign::Digit => {
                is_version = true;
                let digits = run.trim_start_matches('0');
                parts.push(Part::Number(digits.len(), digits.to_owned()));
            }
            Sign::Letter => {
                let word = run.to_lowercase();
                if !is_version {
                    parts.push(Part::Word(word));
                    continue;
                }
                let is_numbered =
                    sign_at(place + 1) == Some(Sign::Digit) || parts_a_number(&runs, place + 1);
                let meaning = if is_built {
                    Meaning::Later
                } else {
                    meaning_of(&word, is_numbered)
                };
                let part = match meaning {
                    Meaning::Letter => Part::Letter(word),
                    Meaning::Later => Part::Later(word),
                    Meaning::Stage(stage) => Part::Trial(stage),
                    Meaning::Unknown => Part::Unknown(word),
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
