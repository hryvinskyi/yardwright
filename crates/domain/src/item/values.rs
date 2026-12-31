//! The values an item's fields, reasons and evidence take, each valid by construction.

use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

use serde::{Deserialize, Serialize};

use super::error::ItemError;
use crate::settings::{ItemLists, ListKind, is_list_name};
use crate::text::{is_sha256, is_slug, string_value};

/// How severe the problem an item describes is: `S1` is the most severe, `S4` the least. Written
/// in either case, printed in upper case; ordered so that the most severe comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Severity {
    /// The most severe.
    S1,
    /// Severe.
    S2,
    /// Moderate.
    S3,
    /// The least severe.
    S4,
}

impl Severity {
    /// Parses `S1` to `S4`, in either case.
    ///
    /// # Errors
    /// [`ItemError::Severity`] for any other text.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        match text.to_ascii_uppercase().as_str() {
            "S1" => Ok(Self::S1),
            "S2" => Ok(Self::S2),
            "S3" => Ok(Self::S3),
            "S4" => Ok(Self::S4),
            _ => Err(ItemError::Severity),
        }
    }

    /// The upper-case name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::S1 => "S1",
            Self::S2 => "S2",
            Self::S3 => "S3",
            Self::S4 => "S4",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for Severity {
    type Error = ItemError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Severity> for String {
    fn from(value: Severity) -> Self {
        value.as_str().to_owned()
    }
}

/// One of the lists a project's settings declare, as the type a name of it is parsed into.
pub trait NameList {
    /// The list.
    const LIST: ListKind;
}

/// The list of modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Modules;

impl NameList for Modules {
    const LIST: ListKind = ListKind::Modules;
}

/// The list of environments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Environments;

impl NameList for Environments {
    const LIST: ListKind = ListKind::Environments;
}

/// The list of work types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkTypes;

impl NameList for WorkTypes {
    const LIST: ListKind = ListKind::WorkTypes;
}

/// A name of one of the lists a project's settings declare.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Listed<L> {
    name: String,
    list: PhantomData<L>,
}

/// The module an item belongs to.
pub type ModuleName = Listed<Modules>;
/// The environment an item's symptom was reported in.
pub type EnvironmentName = Listed<Environments>;
/// The kind of work an item is.
pub type WorkType = Listed<WorkTypes>;

impl<L: NameList> Listed<L> {
    /// The name, when the project's list holds it.
    ///
    /// # Errors
    /// [`ItemError::NotInList`] naming the list and every name it holds.
    pub fn parse(name: &str, lists: &ItemLists) -> Result<Self, ItemError> {
        if lists.contains(L::LIST, name) {
            Ok(Self::named(name))
        } else {
            Err(ItemError::NotInList {
                list: L::LIST,
                name: name.to_owned(),
                allowed: lists.names(L::LIST).to_vec(),
            })
        }
    }

    /// A name set while the list held it, read back from storage: the list may have dropped it
    /// since, so only its shape is checked.
    ///
    /// # Errors
    /// [`ItemError::ListedName`] when the text is not 1 to 40 lowercase letters, digits or dashes.
    pub fn restore(name: &str) -> Result<Self, ItemError> {
        if is_list_name(name) {
            Ok(Self::named(name))
        } else {
            Err(ItemError::ListedName)
        }
    }

    fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            list: PhantomData,
        }
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.name
    }
}

impl<L> fmt::Display for Listed<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// Whether every character of `text` is printable, apart from those in `allowed`.
pub(super) fn controls_only(text: &str, allowed: &[char]) -> bool {
    text.chars()
        .all(|c| !c.is_control() || allowed.contains(&c))
}

/// Text of 1 to `longest` characters after trimming, on one line.
fn one_line(text: &str, longest: usize) -> Option<&str> {
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= longest && controls_only(text, &[]))
        .then_some(text)
}

/// What an item is about, as its writer typed it: at most 8000 characters after trimming, with no
/// control characters but line breaks and tabs. Empty means the item has none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Summary(String);

impl Summary {
    /// The most characters a summary holds.
    pub const LONGEST: usize = 8000;

    /// The most characters of a summary shown where it is one of many: in what a search found, or
    /// in the changes of an item.
    const START: usize = 600;

    /// Parses a summary, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`ItemError::Summary`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        let text = text.trim();
        if text.chars().count() <= Self::LONGEST && controls_only(text, &['\n', '\t']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ItemError::Summary)
        }
    }

    /// The start of the summary `text`: its first 600 characters and `…`, or all of it when it has
    /// no more than those.
    pub fn start_of(text: &str) -> Cow<'_, str> {
        match text.char_indices().nth(Self::START) {
            Some((end, _)) => Cow::Owned(format!("{}…", text.split_at(end).0)),
            None => Cow::Borrowed(text),
        }
    }

    /// Whether the item has no summary.
    pub fn is_none(&self) -> bool {
        self.0.is_empty()
    }
}

string_value!(Summary, ItemError);

/// Why a member changed an item: one line of 1 to 300 characters after trimming.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ChangeReason(String);

impl ChangeReason {
    /// The most characters a reason holds.
    pub const LONGEST: usize = 300;

    /// Parses a reason, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`ItemError::Reason`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        one_line(text, Self::LONGEST)
            .map(|text| Self(text.to_owned()))
            .ok_or(ItemError::Reason)
    }
}

string_value!(ChangeReason, ItemError);

/// Why a member dropped an item: one line of 1 to 300 characters after trimming.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DropReason(String);

impl DropReason {
    /// Parses a reason, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`ItemError::Reason`] when the text breaks the rules of a [`ChangeReason`].
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        ChangeReason::parse(text).map(|reason| Self(reason.0))
    }
}

string_value!(DropReason, ItemError);

/// What was verified, where and with what result, given as an item's work closes: 1 to 60000
/// bytes of text that is not all whitespace, kept as written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Evidence(String);

impl Evidence {
    /// The most bytes evidence holds, leaving room in a tracker's comment for yw's own marker.
    pub const LONGEST_BYTES: usize = 60_000;

    /// Parses evidence.
    ///
    /// # Errors
    /// [`ItemError::Evidence`] when the text is empty, all whitespace or longer than 60000 bytes.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        if text.trim().is_empty() || text.len() > Self::LONGEST_BYTES {
            Err(ItemError::Evidence)
        } else {
            Ok(Self(text.to_owned()))
        }
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The digest a piece of evidence is known by: 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EvidenceDigest(String);

impl EvidenceDigest {
    /// Parses a digest as stored.
    ///
    /// # Errors
    /// [`ItemError::EvidenceDigest`] when the text is not 64 lowercase hexadecimal digits.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ItemError::EvidenceDigest)
        }
    }
}

string_value!(EvidenceDigest, ItemError);

/// An environment a deployment names (`production`): 1 to 32 lowercase letters, digits or dashes,
/// starting with a letter or a digit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Environment(String);

impl Environment {
    /// Parses an environment's name.
    ///
    /// # Errors
    /// [`ItemError::Environment`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        if is_slug(text, 32, &['-']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ItemError::Environment)
        }
    }
}

string_value!(Environment, ItemError);

/// What a hold says to the person reading why an item is not ready: one line of 1 to 200
/// characters after trimming.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HoldText(String);

impl HoldText {
    /// Parses a hold's text, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`ItemError::HoldText`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        one_line(text, 200)
            .map(|text| Self(text.to_owned()))
            .ok_or(ItemError::HoldText)
    }
}

string_value!(HoldText, ItemError);

/// What a check of an item's work found: one line of 1 to 280 characters after trimming.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct QaSummary(String);

impl QaSummary {
    /// Parses a summary, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`ItemError::QaSummary`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, ItemError> {
        one_line(text, 280)
            .map(|text| Self(text.to_owned()))
            .ok_or(ItemError::QaSummary)
    }
}

string_value!(QaSummary, ItemError);
