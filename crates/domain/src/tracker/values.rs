//! The values a write to the outside tracker carries: the repository an issue lives in, its
//! number, the names of the board's columns and fields, the text of a comment or an issue, and the
//! markers by which a retry recognises what an earlier attempt already left there.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::handle::Handle;
use crate::ids::{ItemId, NoteId};
use crate::item::{Evidence, EvidenceDigest, ExternalRef, NoteText, Summary};
use crate::text::{has_control, string_value};

/// Why a text is not one of the values of this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TrackerValueError {
    /// A column is named `Done`, which yw never writes: closing an issue moves its row there.
    #[error("yw never writes the column 'Done'; closing an issue moves its row there")]
    DoneColumn,
    /// A column or field name breaks its shape.
    #[error(
        "a column or field name is 1 to 100 characters with no control characters and no spaces at either end"
    )]
    Name,
    /// A comment is empty, all whitespace or longer than the tracker takes.
    #[error("a comment is 1 to 60000 bytes of text that is not all whitespace")]
    CommentBody,
    /// An issue's body is longer than the tracker takes.
    #[error("an issue's body is at most 60000 bytes")]
    IssueBody,
    /// A repository is not written `owner/name`.
    #[error("a repository is written owner/name, in letters, digits, '.', '_' or '-'")]
    Repo,
    /// An issue number is 0.
    #[error("an issue number is 1 or more")]
    IssueNumber,
    /// A marker is not one yw writes.
    #[error(
        "a marker is written '<!-- yw item <id> … -->' or '<!-- yw comment <key> -->' on one line"
    )]
    Marker,
    /// A comment's key breaks its shape.
    #[error(
        "a comment's key is 1 to 100 letters, digits or the signs '.', '_', ':', '/', '#' and '-'"
    )]
    CommentKey,
    /// An issue label breaks its shape.
    #[error(
        "an issue label is 1 to 100 characters with no control characters and no spaces at either end"
    )]
    IssueLabel,
    /// A run identifier breaks its shape.
    #[error(
        "a run identifier is 1 to 32 lowercase letters, digits and hyphens, starting with a letter or digit"
    )]
    LabelRun,
    /// A release or closure event reference breaks its shape.
    #[error(
        "an event reference is 1 to 256 bytes with no control characters and no spaces at either end"
    )]
    LabelEventRef,
}

/// The most characters an owner's name has on GitHub.
const LONGEST_OWNER: usize = 39;

/// The most characters a repository's name has on GitHub.
const LONGEST_NAME: usize = 100;

/// Whether `text` is a GitHub account name: 1 to 39 letters, digits or dashes, not starting with
/// a dash.
pub(crate) fn is_github_account(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= LONGEST_OWNER
        && !text.starts_with('-')
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A repository on GitHub, `owner/name`, kept in lower case as GitHub compares it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TrackerRepo(String);

impl TrackerRepo {
    /// Parses `owner/name`: an owner of 1 to 39 characters and a name of 1 to 100, each of
    /// letters, digits, `.`, `_` or `-`, in any case.
    ///
    /// # Errors
    /// [`TrackerValueError::Repo`] for any other text.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        let part_ok = |part: &str, longest: usize| {
            !part.is_empty()
                && part.chars().count() <= longest
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
        };
        match text.split_once('/') {
            Some((owner, name)) if part_ok(owner, LONGEST_OWNER) && part_ok(name, LONGEST_NAME) => {
                Ok(Self(text.to_ascii_lowercase()))
            }
            _ => Err(TrackerValueError::Repo),
        }
    }

    /// Whether `reference` names an issue of this repository.
    pub fn names(&self, reference: &ExternalRef) -> bool {
        reference.scheme() == "gh"
            && reference
                .value()
                .split_once('#')
                .is_some_and(|(repo, _)| repo == self.0)
    }

    /// The text every reference to an issue of this repository starts with (`gh:acme/widgets#`).
    pub fn reference_prefix(&self) -> String {
        format!("gh:{}#", self.0)
    }

    /// The reference to issue `number` of this repository.
    pub fn issue(&self, number: IssueNumber) -> ExternalRef {
        ExternalRef::assembled("gh", format!("{}#{}", self.0, number.get()))
    }
}

string_value!(TrackerRepo, TrackerValueError);

/// The number of an issue within its repository, 1 or more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct IssueNumber(u64);

impl IssueNumber {
    /// The number `number`.
    ///
    /// # Errors
    /// [`TrackerValueError::IssueNumber`] for 0.
    pub const fn new(number: u64) -> Result<Self, TrackerValueError> {
        if number == 0 {
            Err(TrackerValueError::IssueNumber)
        } else {
            Ok(Self(number))
        }
    }

    /// The number.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for IssueNumber {
    type Error = TrackerValueError;

    fn try_from(number: u64) -> Result<Self, Self::Error> {
        Self::new(number)
    }
}

impl From<IssueNumber> for u64 {
    fn from(number: IssueNumber) -> Self {
        number.0
    }
}

impl fmt::Display for IssueNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The most characters the name of a column or a field has.
const LONGEST_BOARD_NAME: usize = 100;

/// Whether `text` has the shape of a column or field name.
fn is_board_name(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= LONGEST_BOARD_NAME
        && !has_control(text)
        && text.trim() == text
}

/// A label that can be named on an issue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct IssueLabel(String);

impl IssueLabel {
    /// Parses the label, preserving its spelling.
    ///
    /// # Errors
    /// [`TrackerValueError::IssueLabel`] when the display name is empty, oversized, padded
    /// or contains a control character.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        if !is_board_name(text) {
            return Err(TrackerValueError::IssueLabel);
        }
        Ok(Self(text.to_owned()))
    }
}

string_value!(IssueLabel, TrackerValueError);

/// The run whose event the label records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LabelRun(String);

impl LabelRun {
    /// Parses a run identifier, preserving its spelling.
    ///
    /// # Errors
    /// [`TrackerValueError::LabelRun`] when the identifier is not a valid run key.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        if text.len() <= 32 && text.starts_with(plain) && text.chars().all(|c| plain(c) || c == '-')
        {
            Ok(Self(text.to_owned()))
        } else {
            Err(TrackerValueError::LabelRun)
        }
    }
}

string_value!(LabelRun, TrackerValueError);

/// The external reference of the verified event that justifies the label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LabelEventRef(String);

impl LabelEventRef {
    /// Parses the external reference, preserving its spelling.
    ///
    /// # Errors
    /// [`TrackerValueError::LabelEventRef`] when it is empty, oversized, padded or contains a
    /// control character.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        if text.is_empty() || text.len() > 256 || text.trim() != text || has_control(text) {
            return Err(TrackerValueError::LabelEventRef);
        }
        Ok(Self(text.to_owned()))
    }
}

string_value!(LabelEventRef, TrackerValueError);

/// The name of a column of the board an item's row is moved to: 1 to 100 characters with no
/// control characters and no spaces at either end, and never `Done` in any case.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ColumnName(String);

impl ColumnName {
    /// Parses a column's name.
    ///
    /// # Errors
    /// [`TrackerValueError::DoneColumn`] for `Done`; [`TrackerValueError::Name`] for a text that
    /// breaks the shape.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        if text.eq_ignore_ascii_case("done") {
            Err(TrackerValueError::DoneColumn)
        } else if is_board_name(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(TrackerValueError::Name)
        }
    }
}

string_value!(ColumnName, TrackerValueError);

/// The name of a field of the board an item's value is written to: 1 to 100 characters with no
/// control characters and no spaces at either end.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BoardFieldName(String);

impl BoardFieldName {
    /// Parses a field's name.
    ///
    /// # Errors
    /// [`TrackerValueError::Name`] for a text that breaks the shape.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        if is_board_name(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(TrackerValueError::Name)
        }
    }
}

string_value!(BoardFieldName, TrackerValueError);

/// The most bytes the text of a comment or an issue holds, leaving room under the tracker's own
/// limit for yw's marker.
const LONGEST_TEXT_BYTES: usize = 60_000;

/// The most bytes a stored comment holds: the longest text with the line that names who gave it.
const LONGEST_STORED_COMMENT_BYTES: usize = LONGEST_TEXT_BYTES + 1_000;

/// The text of a comment yw posts on an issue, without its marker: never all whitespace, and at
/// most 60000 bytes as a member writes it. A comment that carries evidence is that evidence under
/// one line naming who gave it, so it may pass 60000 bytes by the length of that line.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommentBody(String);

impl CommentBody {
    /// Parses a comment's text.
    ///
    /// # Errors
    /// [`TrackerValueError::CommentBody`] when the text is all whitespace or longer than 60000
    /// bytes.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        Self::within(text, LONGEST_TEXT_BYTES)
    }

    /// The comment that posts `evidence`, its first line naming the member `by` who gave it.
    pub fn evidence(by: &Handle, evidence: &Evidence) -> Self {
        Self(format!(
            "Evidence given in yw by {by}:\n{}",
            evidence.as_str()
        ))
    }

    /// The comment that posts a note.
    pub fn note(note: &NoteText) -> Self {
        Self(note.as_str().to_owned())
    }

    /// The comment a close posts when its item was dropped as the same work as the item
    /// `into` names (its reference, or its id in yw).
    pub fn dropped_into(into: &str) -> Self {
        Self(format!("Dropped in yw as the same work as {into}."))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn within(text: &str, longest: usize) -> Result<Self, TrackerValueError> {
        if text.trim().is_empty() || text.len() > longest {
            Err(TrackerValueError::CommentBody)
        } else {
            Ok(Self(text.to_owned()))
        }
    }
}

impl TryFrom<String> for CommentBody {
    type Error = TrackerValueError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::within(&text, LONGEST_STORED_COMMENT_BYTES)
    }
}

impl From<CommentBody> for String {
    fn from(body: CommentBody) -> Self {
        body.0
    }
}

/// The text of an issue yw opens, without its marker: at most 60000 bytes, and possibly empty.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct IssueBody(String);

impl IssueBody {
    /// Parses an issue's text.
    ///
    /// # Errors
    /// [`TrackerValueError::IssueBody`] when the text is longer than 60000 bytes.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        if text.len() > LONGEST_TEXT_BYTES {
            Err(TrackerValueError::IssueBody)
        } else {
            Ok(Self(text.to_owned()))
        }
    }

    /// The text of an item's issue: what the item is about. A summary is far shorter than an
    /// issue's text may be.
    pub fn of_summary(summary: &Summary) -> Self {
        Self(summary.as_str().to_owned())
    }

    /// The text as written to the issue of the item `item`: the text, then the item's marker on
    /// a line of its own; the marker alone when the text is empty.
    pub fn marked(&self, item: ItemId) -> String {
        if self.0.is_empty() {
            issue_marker(item)
        } else {
            format!("{}\n\n{}", self.0, issue_marker(item))
        }
    }
}

string_value!(IssueBody, TrackerValueError);

/// How a closed issue is marked as having ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    /// Its work was done.
    Completed,
    /// Its work will not be done.
    NotPlanned,
}

/// The number of the issue `reference` names; `None` for a reference of another scheme than
/// GitHub's, or one that names no number.
pub fn issue_number(reference: &ExternalRef) -> Option<IssueNumber> {
    if reference.scheme() != "gh" {
        return None;
    }
    let (_, number) = reference.value().rsplit_once('#')?;
    IssueNumber::new(number.parse().ok()?).ok()
}

/// The marker yw writes into the body of an issue it opens for the item `item`, by which a retry
/// finds the issue an earlier attempt made: `<!-- yw item 12 -->`.
pub fn issue_marker(item: ItemId) -> String {
    format!("<!-- yw item {item} -->")
}

/// The marker yw writes at the end of a comment, naming the item and what the comment posts, by
/// which a retry finds the comment an earlier attempt posted. One thing posted has one marker.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommentMarker(String);

impl CommentMarker {
    /// The marker of the comment that posts note `note` of item `item`.
    pub fn note(item: ItemId, note: NoteId) -> Self {
        Self(format!("<!-- yw item {item} note {note} -->"))
    }

    /// The marker of the comment that posts the evidence `digest` names, given on item `item`.
    pub fn evidence(item: ItemId, digest: &EvidenceDigest) -> Self {
        Self(format!("<!-- yw item {item} evidence {digest} -->"))
    }

    /// The marker of the comment a close of item `item`'s issue posts.
    pub fn close(item: ItemId) -> Self {
        Self(format!("<!-- yw item {item} close -->"))
    }

    /// The marker of the comment a member files under the key `key`: `<!-- yw comment <key> -->`.
    pub fn keyed(key: &CommentKey) -> Self {
        Self(format!("{KEYED_MARKER_START}{key} -->"))
    }

    /// Reads a stored marker back.
    ///
    /// # Errors
    /// [`TrackerValueError::Marker`] for a text that is not a marker yw writes.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        let marked = (text.starts_with(ITEM_MARKER_START) || text.starts_with(KEYED_MARKER_START))
            && text.ends_with(" -->");
        if marked && !has_control(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(TrackerValueError::Marker)
        }
    }
}

string_value!(CommentMarker, TrackerValueError);

/// The start of every marker yw writes that names an item.
pub(crate) const ITEM_MARKER_START: &str = "<!-- yw item ";

/// The start of the marker of a comment a member files under a key.
pub(crate) const KEYED_MARKER_START: &str = "<!-- yw comment ";

/// The most characters a comment's key has.
const LONGEST_KEY: usize = 100;

/// The name a member gives a comment they file on an issue or a pull request, unique in their
/// project, by which a second filing finds the first and a retry finds the comment it posted:
/// 1 to 100 letters, digits or the signs `.`, `_`, `:`, `/`, `#` and `-`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommentKey(String);

impl CommentKey {
    /// Parses a key.
    ///
    /// # Errors
    /// [`TrackerValueError::CommentKey`] for an empty or longer text, or one holding any other
    /// character.
    pub fn parse(text: &str) -> Result<Self, TrackerValueError> {
        let allowed =
            |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '#' | '-');
        let ok =
            !text.is_empty() && text.chars().count() <= LONGEST_KEY && text.chars().all(allowed);
        if ok {
            Ok(Self(text.to_owned()))
        } else {
            Err(TrackerValueError::CommentKey)
        }
    }
}

string_value!(CommentKey, TrackerValueError);
