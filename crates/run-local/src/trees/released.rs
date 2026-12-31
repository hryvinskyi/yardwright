//! The last release of a project, as its tags tell it.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use yw_domain::commit::CommitSha;

use super::git::git;
use super::{TreeError, Trees};

/// What a tag that git shows by the commit behind it ends with.
const PEELED: &str = "^{}";

impl Trees {
    /// The tag like `pattern` with the highest version, and its commit. The remote says which tags there
    /// are, and one that only the checkout has counts too. No ref changes for that.
    ///
    /// # Errors
    /// [`TreeError`] when the remote does not answer or does not give the commit, or git could not be run.
    pub fn last_release(&self, pattern: &str) -> Result<Option<(String, CommitSha)>, TreeError> {
        let mut tags = self.tags_here(pattern)?;
        tags.extend(self.tags_there(pattern)?);
        let last = tags
            .into_iter()
            .max_by(|(one, _), (other, _)| by_version(one, other));
        let Some((name, at)) = last else {
            return Ok(None);
        };
        let at = CommitSha::parse(&at)?;
        if self.obtain(&at, pattern)? {
            return Ok(Some((name, at)));
        }
        Err(TreeError::Refused {
            command: "fetch".to_owned(),
            said: format!("the commit of the tag {name} is not here"),
        })
    }

    /// The tags like `pattern` that the checkout has, each with what it stands for.
    fn tags_here(&self, pattern: &str) -> Result<BTreeMap<String, String>, TreeError> {
        let shown = "--format=%(objectname)%09%(refname)%0a%(*objectname)%09%(refname)^{}";
        let listed = git(self.checkout(), ["tag", "--list", shown, pattern])?;
        Ok(tags_of(&listed))
    }

    /// Those that the remote has; none where the checkout has no remote.
    fn tags_there(&self, pattern: &str) -> Result<BTreeMap<String, String>, TreeError> {
        let remote = self.remote_of(pattern)?;
        let known = git(self.checkout(), ["remote"])?;
        if !known.lines().any(|one| one == remote) {
            return Ok(BTreeMap::new());
        }
        let wanted = format!("refs/tags/{pattern}");
        let behind = format!("{wanted}{PEELED}");
        let list = ["ls-remote", "--tags", "--", &remote, &wanted, &behind];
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

/// Orders tags by the version they tell: `v1.10` comes after `v1.9`, and `v2.0-rc.1` before `v2.0`.
fn by_version(one: &str, other: &str) -> Ordering {
    let (mut ones, mut others) = (one.split('-'), other.split('-'));
    loop {
        let order = match (ones.next(), others.next()) {
            (Some(one), Some(other)) => parts(one).cmp(parts(other)),
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (None, None) => return Ordering::Equal,
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// A run of digits or of other letters in a version. A number with more digits is the greater one.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Part<'a> {
    Text(&'a [u8]),
    Number(usize, &'a [u8]),
}

fn parts(text: &str) -> impl Iterator<Item = Part<'_>> {
    let runs = text
        .as_bytes()
        .chunk_by(|one, next| one.is_ascii_digit() == next.is_ascii_digit());
    runs.map(|run| {
        if !run.first().is_some_and(u8::is_ascii_digit) {
            return Part::Text(run);
        }
        let zeros = run.iter().take_while(|digit| **digit == b'0').count();
        let digits = run.get(zeros..).unwrap_or_default();
        Part::Number(digits.len(), digits)
    })
}

#[cfg(test)]
#[path = "released_tests.rs"]
mod tests;
