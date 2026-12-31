//! What a relation between two definitions rests on.

use serde::{Deserialize, Serialize};

use crate::answer::Address;
use crate::digest::Digest;
use crate::facts::NameGround;
use crate::names::{AdapterId, BuildId, RelativePath, RepositoryId};
use crate::place::Site;
use crate::snapshot::Revision;
use crate::terms::Origin;

/// How one definition stands to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    /// It holds the other as a part of it.
    Defines,
    /// It names the other without calling it.
    References,
    /// It fulfils what the other promises.
    Implements,
    /// It calls the other, and that is proven.
    Calls,
    /// It calls something, and that may be the other.
    MayCall,
    /// It is built from the other.
    DependsOn,
    /// The other is a test that ran it.
    TestedBy,
    /// A relation this version does not know.
    #[serde(other)]
    Other,
}

impl Relation {
    /// The relation as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Defines => "defines",
            Self::References => "references",
            Self::Implements => "implements",
            Self::Calls => "calls",
            Self::MayCall => "may call",
            Self::DependsOn => "depends on",
            Self::TestedBy => "is tested by",
            Self::Other => "is related to",
        }
    }
}

/// How sure a relation is, the surest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Every step to it is stated by the code or by a build.
    Proven,
    /// Something ran and was seen. It holds for that run.
    Observed,
    /// It fits, and nothing proves it. A confidence this version does not know is read as this one.
    #[serde(other)]
    Possible,
}

impl Confidence {
    /// The confidence as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Proven => "proven",
            Self::Observed => "observed",
            Self::Possible => "possible",
        }
    }
}

/// How a test ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestResult {
    /// It passed.
    Passed,
    /// It failed.
    Failed,
    /// The report does not say, or says something this version does not know.
    #[serde(other)]
    Unknown,
}

impl TestResult {
    /// The result as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Unknown => "result unknown",
        }
    }
}

/// A document that describes an interface, by where it stands.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InterfaceDocument {
    /// The repository.
    pub repository: RepositoryId,
    /// The document.
    pub document: RelativePath,
    /// The version the document gives itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Whether a mark is not set, so that it is left out of the JSON.
pub(crate) const fn is_false(mark: &bool) -> bool {
    !*mark
}

/// What a relation rests on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Evidence {
    /// The code states it, step by step.
    Declared {
        /// The steps, from the use to what it leads to.
        steps: Vec<Step>,
    },
    /// The index of a build bound the name.
    Build {
        /// The build.
        build: BuildId,
        /// The program that made the index.
        indexer: String,
        /// The version of that program.
        version: String,
        /// The revision it was built from.
        revision: Revision,
    },
    /// A program outside answered so.
    Adapter {
        /// The program.
        id: AdapterId,
        /// Its version.
        version: String,
        /// The revision it answered for.
        revision: Revision,
        /// Whether it saw local files that lie on that revision, and not the revision itself.
        #[serde(default, skip_serializing_if = "is_false")]
        local: bool,
    },
    /// The manifest of a package names the other package.
    Manifest {
        /// The manifest.
        path: RelativePath,
        /// The package it names.
        package: String,
        /// The versions it admits.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        required: Option<String>,
        /// The versions the lock file holds.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        locked: Vec<String>,
        /// The version that the other package states in the snapshot it was found in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provided: Option<String>,
    },
    /// Two documents describe one operation, one for each side. They say what should be there and
    /// not what is called.
    Interface {
        /// The document of the side that offers it.
        provided: InterfaceDocument,
        /// The document of the side that uses it.
        used: InterfaceDocument,
    },
    /// A report of coverage saw a test run it.
    Coverage {
        /// The digest of the report.
        report: Digest,
        /// The test; none when the report does not tell its tests apart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        test: Option<String>,
        /// How the test ended.
        result: TestResult,
        /// The revision the test ran on.
        revision: Revision,
    },
    /// The names are equal, and nothing else is known.
    Name,
    /// Evidence of a kind this version does not know. It proves nothing to this version.
    #[serde(other)]
    Other,
}

/// What one step of a chain of evidence is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// The file itself declares the name.
    SameFile,
    /// The file imports the name.
    Import,
    /// Another file of the module declares the name.
    SameModule,
    /// The file imports everything of a module that has the name.
    Glob,
    /// The language brings the name into every file.
    Ambient,
    /// A module passes on a name that it imports.
    Reexport,
    /// The name leads into a package that the manifest names.
    Dependency,
    /// The type of a value is stated here.
    Type,
    /// A call gives what the function returns.
    Result,
    /// A member is taken of a type.
    Member,
    /// The member comes from a type that the first one stands under.
    Supertype,
    /// The member comes from an implementation of the type.
    Implementation,
    /// A value is taken out of a collection.
    Element,
    /// A value is waited for.
    Awaited,
    /// A check leaves a part of the type.
    Narrowed,
    /// A parameter of a generic type stands for this.
    Argument,
    /// A parameter of a generic type is known only by what it stands under.
    Bound,
    /// A step this version does not know.
    #[serde(other)]
    Other,
}

impl StepKind {
    /// The step as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::SameFile => "declared in the same file",
            Self::Import => "imported",
            Self::SameModule => "declared in the same module",
            Self::Glob => "imported with everything of its module",
            Self::Ambient => "brought in by the language",
            Self::Reexport => "passed on by a module",
            Self::Dependency => "from a dependency",
            Self::Type => "has this type",
            Self::Result => "returned by a call",
            Self::Member => "a member of the type",
            Self::Supertype => "inherited",
            Self::Implementation => "from an implementation",
            Self::Element => "taken out of a collection",
            Self::Awaited => "waited for",
            Self::Narrowed => "narrowed by a check",
            Self::Argument => "given as a type argument",
            Self::Bound => "known by its bound",
            Self::Other => "a step this version has no words for",
        }
    }
}

impl From<NameGround> for StepKind {
    fn from(ground: NameGround) -> Self {
        match ground {
            NameGround::SameFile => Self::SameFile,
            NameGround::Import => Self::Import,
            NameGround::SameModule => Self::SameModule,
            NameGround::Glob => Self::Glob,
            NameGround::Ambient => Self::Ambient,
        }
    }
}

/// One step of a chain of evidence, at the place that states it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Step {
    /// The place.
    pub site: Site,
    /// The file of the place, in the repository of the use that the chain begins at.
    pub path: RelativePath,
    /// What the step is.
    pub what: StepKind,
    /// The declaration the step leads to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<Address>,
    /// How firmly the step is known.
    pub origin: Origin,
}
