//! The answer to "what is this, who uses it and what does it rest on".

use serde::{Deserialize, Serialize};

use super::{Address, Found, Link, Node, NodeKey};
use crate::evidence::{Confidence, Evidence};
use crate::place::{Site, Span};

/// The most lines of the text of a definition that an answer shows.
const MOST_LINES: usize = 12;

/// The most bytes of such a text. A generated file may hold all it has on one line.
const MOST_BYTES: usize = 2_000;

/// Definitions, what stands around them, and how they are joined.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exploration {
    /// The definitions that the question names.
    pub roots: Vec<Root>,
    /// Every definition that a part of this answer names.
    pub nodes: Vec<Node>,
    /// How they are joined.
    pub links: Vec<Link>,
    /// What may run where a contract is called.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub implementations: Vec<Implementation>,
    /// The tests that have to do with the roots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<RelatedTest>,
    /// The ways between the roots, when there are several of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<PathBetween>,
    /// The texts of definitions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fragments: Vec<Fragment>,
    /// Whether definitions were looked for by meaning; none where that has no place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meaning: Option<Meaning>,
    /// How many definitions were not compared by meaning because the repository has more than are
    /// described for that. It is told only to those who may read all of the repository.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub meaning_left_out: u64,
}

const fn is_zero(count: &u64) -> bool {
    *count == 0
}

/// A definition that the question names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Root {
    /// Where it stands.
    pub address: Address,
    /// How the question led to it.
    pub found_by: FoundBy,
}

/// How a question led to a definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundBy {
    /// The question gives its address.
    Address,
    /// The question gives its name.
    Name,
    /// Words of the question stand in its name.
    Words,
    /// Its name means something close to the question. Likeness is no relation.
    Meaning,
    /// A way this version does not know.
    #[serde(other)]
    Other,
}

impl FoundBy {
    /// The way as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Address => "found by its address",
            Self::Name => "found by its name",
            Self::Words => "found by words",
            Self::Meaning => "found by meaning",
            Self::Other => "found in a way this version has no words for",
        }
    }
}

/// Whether definitions were looked for by meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Meaning {
    /// They were.
    Used,
    /// It is switched off.
    Off,
    /// It could not be used for this answer. A state this version does not know is read as this one.
    #[serde(other)]
    NotReady,
}

/// A definition that may run where a contract, or a method that others replace, is called.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Implementation {
    /// What is called.
    pub contract: NodeKey,
    /// What may run in its place.
    pub implementation: NodeKey,
    /// What decides which one runs; none when the graph does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen_by: Option<String>,
    /// How sure it is that it may run there.
    pub confidence: Confidence,
    /// What says that it fulfils the contract.
    pub evidence: Vec<Evidence>,
}

/// A test that has to do with a definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelatedTest {
    /// The definition.
    pub of: NodeKey,
    /// The definition of the test, when the graph holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<NodeKey>,
    /// The name of the test in a report of coverage. With none, and no definition either, the report
    /// saw a run and does not say of which test.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether a report saw the test run the definition. Otherwise calls lead from the test to it,
    /// and the test is only recommended.
    pub observed: bool,
    /// The calls that lead from the test to the definition, or the report.
    pub evidence: Vec<Evidence>,
}

/// The shortest way of relations between two definitions of the question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathBetween {
    /// Where it starts.
    pub from: NodeKey,
    /// Where it ends.
    pub to: NodeKey,
    /// Whether there is one. A search that ended before it had seen everything is incomplete, which
    /// is not the same as finding none.
    pub found: Found,
    /// The steps, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
}

/// The text of a definition, or the word that there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fragment {
    /// The definition.
    pub address: Address,
    /// Its text from the start of its extent. It may end before the extent does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Where the text was taken from.
    pub origin: TextOrigin,
    /// How the working tree differs from a text of a commit or of the staging area; none when it has
    /// the same definition, and where there is no working tree to look at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<LocalDifference>,
}

/// The beginning of a definition's text, as much of it as an answer shows: its first lines without the
/// last line break, and of long lines what fits. No letter is cut.
pub fn beginning(text: &str) -> String {
    let lines: String = text.split_inclusive('\n').take(MOST_LINES).collect();
    let mut told = String::new();
    for letter in lines.trim_end_matches(['\n', '\r']).chars() {
        if told.len() + letter.len_utf8() > MOST_BYTES {
            break;
        }
        told.push(letter);
    }
    told
}

/// What the working tree has instead of a definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LocalDifference {
    /// A definition of the same qualified name and kind in the same file, with another text.
    Changed {
        /// Where its name stands.
        site: Site,
        /// All of it.
        extent: Span,
        /// Its text from the start of its extent. It may end before the extent does.
        text: String,
    },
    /// The file is there, and no such definition is in it.
    DefinitionMissing,
    /// The file is not there.
    FileMissing,
    /// It is not known: the file could not be read whole, or several definitions fit. A state this
    /// version does not know is read as this one.
    #[serde(other)]
    NotCompared,
}

/// Where a text was taken from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextOrigin {
    /// The files of the checkout.
    Checkout,
    /// The object of the revision in Git.
    Revision,
    /// The published snapshot.
    Archive,
    /// Nowhere: there is no text. An origin this version does not know is read as this one.
    #[serde(other)]
    None,
}
