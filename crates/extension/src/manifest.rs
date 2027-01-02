//! What a program or a module that is plugged in says of itself.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use toml::de::{DeTable, Deserializer, ValueDeserializer};

use crate::path::lies_below;
use crate::protocol::{Operation, Protocol};
use crate::settings::SettingsSchema;

/// What tells one program from another, whatever its version: words of lowercase letters, digits and
/// hyphens with dots between them, two at least, like `example.licences`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(extend(
        "pattern" = r"^[a-z0-9][a-z0-9-]*(\.[a-z0-9][a-z0-9-]*)+$",
        "maxLength" = 100
    ))
)]
pub struct ExtensionId(String);

/// The version of a program, as its author counts them: letters, digits, `.`, `-` and `+`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(extend("pattern" = "^[A-Za-z0-9.+-]{1,50}$"))
)]
pub struct ExtensionVersion(String);

/// Why a manifest is not one.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ManifestError {
    /// It does not say which rules it is written for.
    #[error(
        "contract is required: 'contract = {CONTRACT}' says which rules the file is written for"
    )]
    NoContract,
    /// It is written for rules that this side does not know.
    #[error("it is written for contract {0}, and only contract {CONTRACT} is known here")]
    Contract(i64),
    /// It is not the table it should be. The text says in which line, when it is one of them.
    #[error("{0}")]
    Form(String),
    /// Some of its keys do not go together.
    #[error("{0}")]
    Together(&'static str),
    /// One of its values is not what it has to be.
    #[error("'{key}' has to be {wanted}")]
    Value {
        /// The key.
        key: &'static str,
        /// What it has to be.
        wanted: &'static str,
    },
}

/// The rules by which manifests are written.
pub(crate) const CONTRACT: i64 = 1;

const ID: &str = "words of lowercase letters, digits and hyphens with dots between them, two words at \
                  least and 100 characters at most, like example.licences";
const VERSION: &str = "1 to 50 letters, digits, '.', '-' and '+'";
const FILE: &str = "a file in the folder of the manifest or below it, by its path from there";
const MEMORY: &str = "a whole number from 1 to 1024";
const ONE_FILE: &str = "it has to name what is run by one of the keys 'program' and 'module'";
const ONLY_A_MODULE: &str = "'limits' goes with 'module' only: a program uses as much of the machine as it wants, \
                             and nothing here holds it back";
const REACHES_NOTHING: &str = "a module can do a 'check' and a 'discover' and nothing else, since it reaches nothing \
                               outside; have a program do the rest";
const PLACE_IN_PART: &str = "'provide', 'execute' and 'release' go together: whoever makes a place ready also runs \
                             commands there and gives it up";

/// What only a program can do.
const OUTSIDE: [Operation; 5] = [
    Operation::Publish,
    Operation::Published,
    Operation::Provide,
    Operation::Execute,
    Operation::Release,
];

/// What a program that lends places does, all of it.
const PLACE: [Operation; 3] = [Operation::Provide, Operation::Execute, Operation::Release];

/// The memory of a module that says nothing of it, in MiB.
const USUAL_MEMORY: u32 = 256;

/// What a program or a module that is plugged in says of itself, in a file of its own.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(title = "Manifest of an extension")
)]
pub(crate) struct Described {
    /// What tells it from every other extension, whatever its version. An `id` that begins with the name of the
    /// program that calls it is kept for what is built in there.
    id: ExtensionId,
    /// Its version. Raise it with each change of what it does.
    version: ExtensionVersion,
    /// The versions of the calls that it understands, one at least.
    #[cfg_attr(feature = "schema", schemars(length(min = 1)))]
    protocols: BTreeSet<u32>,
    /// The program that is started for a call, by its path from the folder of the manifest. It goes without
    /// `module` and `limits`.
    program: Option<String>,
    /// The WebAssembly module for WASI preview 1 that is run for a call, by its path from the folder of the
    /// manifest. It goes without `program`, and with the operations `check` and `discover` only.
    module: Option<String>,
    /// What it is started with.
    #[serde(default)]
    arguments: Vec<String>,
    /// What it can be asked to do, one at least: `check`, `discover`, `publish` and `published`, or
    /// `provide`, `execute` and `release` together.
    #[cfg_attr(feature = "schema", schemars(length(min = 1)))]
    operations: BTreeSet<String>,
    /// The names of the variables of the environment that it is given. Each has to be there for a call. A
    /// program gets the usual ones beside them, and a module gets no others.
    #[serde(default)]
    #[cfg_attr(
        feature = "schema",
        schemars(inner(regex(pattern = "^[A-Za-z_][A-Za-z0-9_]*$")))
    )]
    variables: BTreeSet<String>,
    /// What a module is held to.
    limits: Option<Limits>,
    /// The settings that it takes, by their names.
    #[serde(default)]
    settings: SettingsSchema,
}

/// What a module is held to.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
struct Limits {
    /// The memory that it may have, in MiB. When it says nothing, 256.
    #[cfg_attr(feature = "schema", schemars(range(min = 1, max = 1024)))]
    memory_mib: Option<u32>,
}

/// What is run for a call. The file lies in the folder of the manifest or below it, and is named from there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runs {
    /// A program, which the system starts.
    Program(String),
    /// A WebAssembly module for WASI preview 1.
    Module {
        /// Its file.
        file: String,
        /// The memory it may have, in MiB.
        memory_mib: u32,
    },
}

/// What a program or a module says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    id: ExtensionId,
    version: ExtensionVersion,
    protocols: BTreeSet<u32>,
    runs: Runs,
    arguments: Vec<String>,
    operations: BTreeSet<String>,
    variables: BTreeSet<String>,
    settings: SettingsSchema,
}

impl Manifest {
    /// The manifest with this `text`.
    ///
    /// # Errors
    /// [`ManifestError`] naming the first rule broken. That a file is written for other rules comes before
    /// everything else that is wrong with it.
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let mut file = DeTable::parse(text).map_err(|error| placed(text, None, &error))?;
        let whole = file.span();
        let contract = file
            .get_mut()
            .remove("contract")
            .and_then(|contract| i64::deserialize(ValueDeserializer::from(contract)).ok())
            .ok_or(ManifestError::NoContract)?;
        if contract != CONTRACT {
            return Err(ManifestError::Contract(contract));
        }
        let table = Described::deserialize(Deserializer::from(file))
            .map_err(|error| placed(text, Some(whole), &error))?;
        let holds = |holds: bool, key, wanted| {
            holds
                .then_some(())
                .ok_or(ManifestError::Value { key, wanted })
        };
        holds(
            !table.protocols.is_empty(),
            "protocols",
            "one version of the calls at least",
        )?;
        holds(
            !table.operations.is_empty(),
            "operations",
            "one operation at least",
        )?;
        let of_place = PLACE
            .iter()
            .filter(|one| table.operations.contains(one.name()));
        if !matches!(of_place.count(), 0 | 3) {
            return Err(ManifestError::Together(PLACE_IN_PART));
        }
        let runs = match (table.program, table.module, table.limits) {
            (Some(program), None, None) => {
                holds(lies_below(&program), "program", FILE)?;
                Runs::Program(program)
            }
            (None, Some(file), limits) => {
                holds(lies_below(&file), "module", FILE)?;
                let memory_mib = limits.and_then(|limits| limits.memory_mib);
                let memory_mib = memory_mib.unwrap_or(USUAL_MEMORY);
                holds((1..=1024).contains(&memory_mib), "memory_mib", MEMORY)?;
                let mut outside = OUTSIDE.iter();
                if outside.any(|operation| table.operations.contains(operation.name())) {
                    return Err(ManifestError::Together(REACHES_NOTHING));
                }
                Runs::Module { file, memory_mib }
            }
            (Some(_), None, Some(_)) => return Err(ManifestError::Together(ONLY_A_MODULE)),
            (Some(_), Some(_), _) | (None, None, _) => {
                return Err(ManifestError::Together(ONE_FILE));
            }
        };
        holds(
            table.variables.iter().all(|name| is_variable(name)),
            "variables",
            "names of letters, digits and '_', none of them beginning with a digit",
        )?;
        Ok(Self {
            id: table.id,
            version: table.version,
            protocols: table.protocols,
            runs,
            arguments: table.arguments,
            operations: table.operations,
            variables: table.variables,
            settings: table.settings,
        })
    }

    /// What tells it from others.
    pub const fn id(&self) -> &ExtensionId {
        &self.id
    }

    /// Its version.
    pub const fn version(&self) -> &ExtensionVersion {
        &self.version
    }

    /// The versions of the calls that it understands.
    pub const fn protocols(&self) -> &BTreeSet<u32> {
        &self.protocols
    }

    /// The version of the calls to speak with it; `None` when it understands none of this side's.
    pub fn protocol(&self) -> Option<Protocol> {
        Protocol::shared_with(&self.protocols)
    }

    /// What is run for a call.
    pub const fn runs(&self) -> &Runs {
        &self.runs
    }

    /// What it is started with.
    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }

    /// The names of all that it can do. One that this side does not know can be among them.
    pub const fn operations(&self) -> &BTreeSet<String> {
        &self.operations
    }

    /// Whether it can do this.
    pub fn does(&self, operation: Operation) -> bool {
        self.operations.contains(operation.name())
    }

    /// The names of the variables that it asks for.
    pub const fn variables(&self) -> &BTreeSet<String> {
        &self.variables
    }

    /// The settings that it takes.
    pub const fn settings(&self) -> &SettingsSchema {
        &self.settings
    }
}

/// The `error` in a manifest with this `text`, with the line that it is about. One about the `whole` of it,
/// such as a key that is missing, is in no line.
fn placed(text: &str, whole: Option<Range<usize>>, error: &toml::de::Error) -> ManifestError {
    let why = error.message();
    let span = error.span().filter(|span| Some(span) != whole.as_ref());
    ManifestError::Form(span.map_or_else(
        || why.to_owned(),
        |span| {
            let before = text.bytes().take(span.start);
            let line = before.filter(|byte| *byte == b'\n').count() + 1;
            format!("line {line}: {why}")
        },
    ))
}

/// Whether `name` can be the name of a variable of the environment in every shell.
fn is_variable(name: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(word)
}

impl ExtensionId {
    /// Its text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl ExtensionVersion {
    /// Its text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ExtensionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Display for ExtensionVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<ExtensionId> for String {
    fn from(id: ExtensionId) -> Self {
        id.0
    }
}

impl From<ExtensionVersion> for String {
    fn from(version: ExtensionVersion) -> Self {
        version.0
    }
}

impl TryFrom<String> for ExtensionId {
    type Error = ManifestError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let letter = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        let word = |word: &str| {
            word.starts_with(letter) && word.chars().all(|c: char| letter(c) || c == '-')
        };
        if text.len() <= 100 && text.contains('.') && text.split('.').all(word) {
            Ok(Self(text))
        } else {
            Err(ManifestError::Value {
                key: "id",
                wanted: ID,
            })
        }
    }
}

impl TryFrom<String> for ExtensionVersion {
    type Error = ManifestError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let known = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+');
        if (1..=50).contains(&text.len()) && text.chars().all(known) {
            Ok(Self(text))
        } else {
            Err(ManifestError::Value {
                key: "version",
                wanted: VERSION,
            })
        }
    }
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
