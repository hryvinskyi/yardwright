//! A program that is plugged in, as it lies on the machine.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use yw_extension::{ExtensionId, ExtensionVersion, Manifest, ManifestError, Operation, Protocol};

use crate::outside::{Barred, FileRefused, OutsideFile};

/// The longest manifest that is read, in bytes.
const LONGEST: usize = 64 * 1024;

/// A program with its manifest, both outside the folders where the work is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    manifest: Manifest,
    program: OutsideFile,
    file: OutsideFile,
    protocol: Protocol,
}

/// What tells whether a program is still the one that it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    /// The program.
    pub id: ExtensionId,
    /// Its version, by its manifest.
    pub version: ExtensionVersion,
    /// The version of the calls that it is spoken to by.
    pub protocol: u32,
    /// The SHA-256 of the manifest.
    pub manifest: String,
    /// The SHA-256 of the program's file.
    pub program: String,
}

/// Why a program cannot be called.
#[derive(Debug, Error)]
pub enum NotInstalled {
    /// Its manifest is named by a path that another folder makes another one.
    #[error("the manifest has to be named by its full path")]
    NotAFullPath,
    /// Its manifest cannot be taken.
    #[error("the manifest cannot be used: {0}")]
    Manifest(#[source] FileRefused),
    /// Its manifest is longer than one is.
    #[error("the manifest is longer than {} KiB", LONGEST / 1024)]
    TooLong,
    /// Its manifest is not UTF-8.
    #[error("the manifest is not UTF-8")]
    NotText,
    /// Its manifest does not say what one says.
    #[error("the manifest cannot be used: {0}")]
    Said(#[from] ManifestError),
    /// The program cannot be taken.
    #[error("the program cannot be used: {0}")]
    Program(#[source] FileRefused),
    /// The program is a link. It would be started as the file that the link leads to, by the name and in the
    /// place of that one.
    #[error(
        "the program is a link; have 'program' name a file that is none, such as a script that starts \
         what the link leads to"
    )]
    Linked,
    /// It does not do what is asked of it.
    #[error("it does not do a '{0}': its manifest names what it does under operations")]
    DoesNot(Operation),
    /// It is spoken to in another way.
    #[error(
        "it understands the protocols {}, and only {} is spoken here",
        listed(understood),
        listed(&Protocol::SPOKEN.map(Protocol::number))
    )]
    OtherProtocol {
        /// What it understands.
        understood: Vec<u32>,
    },
}

fn listed(numbers: &[u32]) -> String {
    let numbers: Vec<String> = numbers.iter().map(u32::to_string).collect();
    numbers.join(", ")
}

impl Installed {
    /// The program of the manifest at `path`, which does each of the `operations`, when both files lie outside
    /// the `barred` folders. It is not started.
    ///
    /// # Errors
    /// [`NotInstalled`] with what is in the way. When it lacks several operations, the first of them is named.
    pub fn find(
        path: &Path,
        operations: &[Operation],
        barred: &Barred,
    ) -> Result<Self, NotInstalled> {
        if !path.is_absolute() {
            return Err(NotInstalled::NotAFullPath);
        }
        let (file, text) =
            OutsideFile::with_text(path, barred, LONGEST).map_err(NotInstalled::Manifest)?;
        if text.len() > LONGEST {
            return Err(NotInstalled::TooLong);
        }
        let text = String::from_utf8(text).map_err(|_| NotInstalled::NotText)?;
        let manifest = Manifest::parse(&text)?;
        let mut operations = operations.iter().copied();
        if let Some(lacking) = operations.find(|operation| !manifest.does(*operation)) {
            return Err(NotInstalled::DoesNot(lacking));
        }
        let other = || NotInstalled::OtherProtocol {
            understood: manifest.protocols().iter().copied().collect(),
        };
        let protocol = manifest.protocol().ok_or_else(other)?;
        let path = file.folder().join(manifest.program());
        let program = OutsideFile::program(&path, barred).map_err(NotInstalled::Program)?;
        if fs::symlink_metadata(&path).is_ok_and(|entry| entry.is_symlink()) {
            return Err(NotInstalled::Linked);
        }
        Ok(Self {
            manifest,
            program,
            file,
            protocol,
        })
    }

    /// What it says of itself.
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The version of the calls to speak to it by.
    pub const fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// What tells whether it is still this one.
    pub fn pin(&self) -> Pin {
        Pin {
            id: self.manifest.id().clone(),
            version: self.manifest.version().clone(),
            protocol: self.protocol.number(),
            manifest: self.file.sha256().to_owned(),
            program: self.program.sha256().to_owned(),
        }
    }

    /// Its file.
    pub(crate) const fn program(&self) -> &OutsideFile {
        &self.program
    }

    /// The folder of its manifest, in which it is started.
    pub(crate) fn folder(&self) -> &Path {
        self.file.folder()
    }
}

#[cfg(test)]
#[path = "installed_tests.rs"]
mod tests;
