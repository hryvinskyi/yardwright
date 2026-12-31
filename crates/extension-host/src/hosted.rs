//! A call that another program has to make possible: it runs a module, or has the check built in.

use std::fs::File;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use yw_extension::{ExtensionId, ExtensionVersion};

use crate::outside::{beginning, sha256_of};

/// The longest module that is run, in bytes.
pub(crate) const LONGEST_MODULE: usize = 64 * 1024 * 1024;

/// What a host ends with when it does not know the call that it was started for, as another version of it may
/// not. It ends with this for nothing else.
pub const UNKNOWN_CALL: u8 = 70;

/// The program that does it, started once for each call. After its `command` it gets one word more, which
/// says what the call is: see [`Hosted::parse`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    /// Its file.
    pub program: PathBuf,
    /// The name that it is started by.
    pub name: &'static str,
    /// Its command for such a call.
    pub command: &'static str,
}

/// What it is told of the call. The request is on its standard input, as it is for any program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Hosted {
    /// To run a module.
    Module(HostedModule),
    /// To be a check that is built in.
    BuiltIn {
        /// Which one.
        id: ExtensionId,
        /// The version of it that was found.
        version: ExtensionVersion,
        /// How many seconds there are for it. When nobody ended it by then, it ends itself.
        seconds: u64,
    },
}

/// A module, and what it is given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostedModule {
    /// Its file.
    pub file: PathBuf,
    /// The SHA-256 of the file when it was found.
    pub sha256: String,
    /// What it is started with.
    pub arguments: Vec<String>,
    /// The folders that it may read, and it may do nothing else with them.
    pub reads: Vec<PathBuf>,
    /// The names of the variables that it gets of those that the host has.
    pub variables: Vec<String>,
    /// The memory that it may have, in MiB.
    pub memory_mib: u32,
    /// The second since the beginning of 1970 at which its calendar stands still. With none, it has the
    /// calendar of the machine.
    pub now: Option<u64>,
    /// How many seconds there are for it. When nobody ended it by then, it ends itself.
    pub seconds: u64,
}

/// Why a module is not run.
#[derive(Debug, Error)]
pub enum NotTheModule {
    /// Its file cannot be read.
    #[error("the module could not be read: {0}")]
    Unread(#[from] io::Error),
    /// Its file was changed.
    #[error("the module is not the one any more that was found")]
    Changed,
}

impl Hosted {
    /// The call that is said in this `word`.
    ///
    /// # Errors
    /// The word was not written by this version of the program.
    pub fn parse(word: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(word)
    }

    /// It as one word.
    pub(crate) fn word(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// How many seconds there are for it.
    pub const fn seconds(&self) -> u64 {
        match self {
            Self::Module(module) => module.seconds,
            Self::BuiltIn { seconds, .. } => *seconds,
        }
    }
}

impl HostedModule {
    /// What is in its file.
    ///
    /// # Errors
    /// [`NotTheModule`] when it is not what was found there.
    pub fn read(&self) -> Result<Vec<u8>, NotTheModule> {
        let module = beginning(File::open(&self.file)?, LONGEST_MODULE)?;
        if sha256_of(&module) == self.sha256 {
            Ok(module)
        } else {
            Err(NotTheModule::Changed)
        }
    }
}
