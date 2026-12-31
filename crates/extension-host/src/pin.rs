//! What tells whether a check or a program is still the one that it was.

use serde::{Deserialize, Serialize};
use yw_extension::{ExtensionId, ExtensionVersion};

/// What tells one that was found from every other. That of a program is written without its kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Written", into = "Written")]
pub struct Pin {
    /// What it is.
    pub id: ExtensionId,
    /// Its version, as it says itself.
    pub version: ExtensionVersion,
    /// The version of the calls that it is spoken to by.
    pub protocol: u32,
    /// What it is made of.
    pub made_of: MadeOf,
}

/// What it is that is run, each file by its SHA-256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MadeOf {
    /// A program and its manifest.
    Program {
        /// The manifest.
        manifest: String,
        /// The program.
        program: String,
    },
    /// A module and its manifest.
    Module {
        /// The manifest.
        manifest: String,
        /// The module.
        module: String,
    },
    /// A part of the program that runs it, which has no file of its own.
    BuiltIn,
}

#[derive(Serialize, Deserialize)]
struct Written {
    id: ExtensionId,
    version: ExtensionVersion,
    protocol: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    manifest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    program: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Module,
    BuiltIn,
}

impl From<Pin> for Written {
    fn from(pin: Pin) -> Self {
        let (kind, manifest, program) = match pin.made_of {
            MadeOf::Program { manifest, program } => (None, Some(manifest), Some(program)),
            MadeOf::Module { manifest, module } => {
                (Some(Kind::Module), Some(manifest), Some(module))
            }
            MadeOf::BuiltIn => (Some(Kind::BuiltIn), None, None),
        };
        Self {
            id: pin.id,
            version: pin.version,
            protocol: pin.protocol,
            kind,
            manifest,
            program,
        }
    }
}

impl TryFrom<Written> for Pin {
    type Error = &'static str;

    fn try_from(written: Written) -> Result<Self, Self::Error> {
        let made_of = match (written.kind, written.manifest, written.program) {
            (None, Some(manifest), Some(program)) => MadeOf::Program { manifest, program },
            (Some(Kind::Module), Some(manifest), Some(module)) => {
                MadeOf::Module { manifest, module }
            }
            (Some(Kind::BuiltIn), None, None) => MadeOf::BuiltIn,
            (None | Some(Kind::Module | Kind::BuiltIn), _, _) => {
                return Err("the files of an extension are not those of its kind");
            }
        };
        Ok(Self {
            id: written.id,
            version: written.version,
            protocol: written.protocol,
            made_of,
        })
    }
}

#[cfg(test)]
#[path = "pin_tests.rs"]
mod tests;
