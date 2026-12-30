//! The name the radar reads from a checkout and a forge: a branch.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::commit::CommitSha;
use crate::text::string_value;

/// The short name of a branch (`main`, `bob/42-refund-rounding`), as git names the branch a checkout
/// is on. The rules are the part of git's own that matter here: 1 to 255 bytes; no whitespace,
/// control character, `~`, `^`, `:`, `?`, `*`, `[` or `\`; no `..`, `@{` or `//`; it neither starts
/// with `-` or `/` nor ends with `/`, `.` or `.lock`, and no segment starts with `.`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BranchName(String);

/// Why a text is not a branch name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BranchNameError {
    /// The text breaks the rules above.
    #[error("'{0}' is not a branch name git accepts")]
    Malformed(String),
    /// Git reads it as something else than a branch.
    #[error(
        "'{0}' is not the name of a branch: git reads HEAD, the full name of a commit and what begins with 'refs/' as something else"
    )]
    ReadOtherwise(BranchName),
}

impl BranchName {
    /// The longest branch name, in bytes.
    pub const MAX_BYTES: usize = 255;

    /// Parses a branch name.
    ///
    /// # Errors
    /// [`BranchNameError::Malformed`] when the text breaks the rules of [`BranchName`].
    pub fn parse(value: &str) -> Result<Self, BranchNameError> {
        let forbidden = |c: char| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c);
        let ok = !value.is_empty()
            && value.len() <= Self::MAX_BYTES
            && !value.chars().any(forbidden)
            && !value.contains("..")
            && !value.contains("@{")
            && !value.contains("//")
            && !value.starts_with(['-', '/'])
            && !value.ends_with(['/', '.'])
            && !value.ends_with(".lock")
            && value != "@"
            && value.split('/').all(|segment| !segment.starts_with('.'));
        if ok {
            Ok(Self(value.to_owned()))
        } else {
            Err(BranchNameError::Malformed(value.chars().take(80).collect()))
        }
    }
}

impl BranchName {
    /// Parses a branch as a forge names a pull request's base or head: `main`, or the full ref
    /// `refs/heads/main`.
    ///
    /// # Errors
    /// [`BranchNameError::Malformed`] when what is left is no branch name.
    pub fn parse_ref(value: &str) -> Result<Self, BranchNameError> {
        Self::parse(value.strip_prefix("refs/heads/").unwrap_or(value))
    }

    /// Parses the branch that a run is to work from or its pull request is to go into, as a person names it.
    ///
    /// # Errors
    /// [`BranchNameError::Malformed`] when the text breaks the rules of [`BranchName`], and
    /// [`BranchNameError::ReadOtherwise`] when [`is_no_branch`] holds for it.
    pub fn parse_base(value: &str) -> Result<Self, BranchNameError> {
        let name = Self::parse(value)?;
        if is_no_branch(value) {
            return Err(BranchNameError::ReadOtherwise(name));
        }
        Ok(name)
    }
}

string_value!(BranchName, BranchNameError);

/// Whether Git takes this `name` for something else than a branch, on a remote too, in whatever case its
/// letters are, as some disks do not tell that apart. The whole name of a commit is always that commit;
/// what can be the short one of a commit can name a branch as well.
pub fn is_no_branch(name: &str) -> bool {
    let is_commit = CommitSha::parse_full(name).is_ok();
    let is_ref = name
        .split_once('/')
        .is_some_and(|(first, _)| first.eq_ignore_ascii_case("refs"));
    is_commit || is_ref || name.eq_ignore_ascii_case("HEAD")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_takes_some_names_for_no_branch_in_any_case_of_their_letters() {
        let commit = "0123456789abcdef".repeat(4);
        for (name, is_none) in [
            ("HEAD", true),
            ("head", true),
            ("refs/heads/zero", true),
            ("Refs/heads/zero", true),
            (&commit, true),
            (&commit.to_uppercase(), true),
            (commit.split_at(40).0, true),
            (commit.split_at(39).0, false),
            (commit.split_at(41).0, false),
            ("alice/HEAD", false),
            ("alice/refs/zero", false),
            ("refs", false),
        ] {
            assert_eq!(is_no_branch(name), is_none, "{name}");
        }
    }

    #[test]
    fn a_base_is_a_branch_that_git_takes_for_nothing_else() {
        assert_eq!(
            BranchName::parse_base("release/2").unwrap().as_str(),
            "release/2"
        );
        for bad in ["HEAD", "release..2"] {
            assert!(BranchName::parse_base(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn branch_names_follow_the_rules_git_holds_them_to() {
        for good in [
            "main",
            "bob/42-refund-rounding",
            "release-2.4",
            "feature/x_y",
            "a",
            "Ünïcode",
        ] {
            assert_eq!(BranchName::parse(good).unwrap().as_str(), good, "{good:?}");
        }
        let long = "b".repeat(256);
        for bad in [
            "",
            " main",
            "main ",
            "with space",
            "tab\there",
            "a..b",
            "a@{1}",
            "a//b",
            "-main",
            "/main",
            "main/",
            "main.",
            "main.lock",
            "a/.hidden",
            ".hidden",
            "a~1",
            "a^",
            "a:b",
            "a?",
            "a*",
            "a[b",
            "a\\b",
            "@",
            long.as_str(),
        ] {
            assert!(BranchName::parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(
            BranchName::parse(&"b".repeat(255)).unwrap().as_str().len(),
            255
        );
    }
}
