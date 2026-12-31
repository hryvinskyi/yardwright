//! What an analysis does not know, and what stopped an answer.

use serde::{Deserialize, Serialize};

use crate::names::{RelativePath, RepositoryId};
use crate::place::Site;

/// Why something is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GapReason {
    /// No adapter reads the language of the file.
    UnknownLanguage,
    /// The grammar could not read the file or a part of it.
    GrammarError,
    /// The file is larger than what is read.
    FileTooLarge,
    /// The file states more facts than are kept of one file.
    TooManyFacts,
    /// A type has more parts, or lies deeper, than is kept.
    TermTooLarge,
    /// It holds only under a condition of compilation.
    Conditional,
    /// It stands inside a macro call, whose expansion is not seen.
    MacroCall,
    /// The name is computed while the program runs.
    DynamicName,
    /// Something else registers or replaces it while the program runs.
    DynamicRegistration,
    /// The type of the value that a member is taken of is not known.
    UnknownReceiver,
    /// The name leads to no declaration that was found.
    UnresolvedName,
    /// The type that a member is taken of is known, and nothing in the repository gives it the
    /// member. What gives it is code that is not here.
    MemberNotHere,
    /// Something on the way to a declaration is inferred or assumed, and no text states it.
    NotStated,
    /// It leads into a package whose code is not in the repository.
    ExternalPackage,
    /// Several declarations fit and nothing tells them apart.
    SeveralTargets,
    /// Types refer to each other in a circle.
    TypeCycle,
    /// Two sources of evidence name different targets.
    ConflictingEvidence,
    /// No build has bound the names of this place.
    NoSemanticIndex,
    /// The program that would answer is not there or may not be started.
    AdapterMissing,
    /// The program answered with an error or with something that cannot be used.
    AdapterFailed,
    /// The program did not answer in time.
    AdapterSilent,
    /// No version is stated, or the stated ones differ.
    VersionUnknown,
    /// The evidence is of a base that local changes have moved away from.
    BaseMoved,
    /// There is no snapshot of the revision.
    NoSnapshot,
    /// The text cannot be shown here.
    TextUnavailable,
    /// A part of the graph is closed to the reader.
    Restricted,
    /// A document of an interface could not be read whole, so that it may describe operations which
    /// are not known. What else is not known of a document hides none.
    OperationsUnread,
    /// What an entry of a manifest says of the names of modules is not known.
    NamesUnread,
    /// A reason this version does not know: something is not known, whatever it is.
    #[serde(other)]
    Other,
}

impl GapReason {
    /// Whether the name leads out of the repository, as far as that is known.
    pub const fn leads_out(self) -> bool {
        match self {
            Self::ExternalPackage | Self::MemberNotHere => true,
            Self::UnknownLanguage
            | Self::GrammarError
            | Self::FileTooLarge
            | Self::TooManyFacts
            | Self::TermTooLarge
            | Self::Conditional
            | Self::MacroCall
            | Self::DynamicName
            | Self::DynamicRegistration
            | Self::UnknownReceiver
            | Self::UnresolvedName
            | Self::NotStated
            | Self::SeveralTargets
            | Self::TypeCycle
            | Self::ConflictingEvidence
            | Self::NoSemanticIndex
            | Self::AdapterMissing
            | Self::AdapterFailed
            | Self::AdapterSilent
            | Self::VersionUnknown
            | Self::BaseMoved
            | Self::NoSnapshot
            | Self::TextUnavailable
            | Self::Restricted
            | Self::OperationsUnread
            | Self::NamesUnread
            | Self::Other => false,
        }
    }

    /// The reason as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::UnknownLanguage => "no adapter reads this language",
            Self::GrammarError => "the text could not be read here",
            Self::FileTooLarge => "the file is too large to be read",
            Self::TooManyFacts => "the file holds more than is kept of one file",
            Self::TermTooLarge => "the type is too large to be followed",
            Self::Conditional => "it is there only under a condition",
            Self::MacroCall => "a macro hides what stands here",
            Self::DynamicName => "the name is computed at run time",
            Self::DynamicRegistration => "it is registered or replaced at run time",
            Self::UnknownReceiver => "the type of the receiver is not known",
            Self::UnresolvedName => "the name leads to nothing that was found",
            Self::MemberNotHere => "no code here gives this type the member",
            Self::NotStated => "a step of the way is inferred or assumed",
            Self::ExternalPackage => "it leads into another package",
            Self::SeveralTargets => "several declarations fit",
            Self::TypeCycle => "the types refer to each other in a circle",
            Self::ConflictingEvidence => "the evidence names different targets",
            Self::NoSemanticIndex => "no build has bound this place",
            Self::AdapterMissing => "the adapter is missing or not allowed",
            Self::AdapterFailed => "the adapter failed",
            Self::AdapterSilent => "the adapter did not answer in time",
            Self::VersionUnknown => "the versions are unknown or differ",
            Self::BaseMoved => "the code has moved away from the base of this evidence",
            Self::NoSnapshot => "there is no snapshot of the revision",
            Self::TextUnavailable => "the text is not available here",
            Self::Restricted => "a part of the graph is closed to you",
            Self::OperationsUnread => "the document may describe more operations than were read",
            Self::NamesUnread => "what is said of names here is not understood",
            Self::Other => "something is not known, for a reason this version has no words for",
        }
    }
}

/// One thing that is not known, and where.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Gap {
    /// Why it is not known.
    pub reason: GapReason,
    /// The repository, where an answer tells of several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepositoryId>,
    /// The file. The facts of a file name neither it nor the repository, since they do not say which
    /// file they are of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<RelativePath>,
    /// The place in the file; none when the gap is of the whole file or of no file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<Site>,
    /// What else can be said: an attribute, a version, the name that was looked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Gap {
    /// A gap with nothing but its reason.
    pub const fn new(reason: GapReason) -> Self {
        Self {
            reason,
            repository: None,
            path: None,
            site: None,
            detail: None,
        }
    }
}

/// The limit that ended an answer before all of it was looked at. It says nothing of the code: a
/// larger limit gives more of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// The distance from the start.
    Depth,
    /// The number of definitions.
    Nodes,
    /// The time.
    Time,
    /// The size of the answer.
    Size,
    /// A limit this version does not know.
    #[serde(other)]
    Other,
}

impl StopReason {
    /// The limit as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Depth => "the limit of depth",
            Self::Nodes => "the limit of definitions",
            Self::Time => "the limit of time",
            Self::Size => "the limit of size",
            Self::Other => "a limit this version has no words for",
        }
    }
}
