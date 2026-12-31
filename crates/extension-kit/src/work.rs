//! The work that a program judges, as its author sees it.

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::Path;

use serde::de::DeserializeOwned;
use thiserror::Error;
use yw_extension::CheckRequest;

/// Why there is no judgement of the work.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Unjudged {
    /// What there is does not suffice for one, and why.
    #[error("{0}")]
    Incomplete(String),
    /// The program itself failed, and why.
    #[error("{0}")]
    Broken(String),
}

impl From<io::Error> for Unjudged {
    fn from(error: io::Error) -> Self {
        Self::Broken(format!("The program could not read or write: {error}."))
    }
}

/// The work.
#[derive(Debug)]
pub struct Work<'a> {
    request: &'a CheckRequest<'a>,
    /// The names of its files, each ended by a byte of zero.
    names: Vec<u8>,
}

impl<'a> Work<'a> {
    /// The work that the `request` is about.
    ///
    /// # Errors
    /// [`Unjudged::Broken`] when the list of its files cannot be read.
    pub(crate) fn of(request: &'a CheckRequest<'a>) -> Result<Self, Unjudged> {
        let names = fs::read(Path::new(request.files.as_ref())).map_err(|error| {
            Unjudged::Broken(format!(
                "The list of the work's files is unreadable: {error}."
            ))
        })?;
        Ok(Self { request, names })
    }

    /// All that was asked, word for word.
    pub const fn request(&self) -> &CheckRequest<'a> {
        self.request
    }

    /// What the check is set to, read into a type of the author.
    ///
    /// # Errors
    /// [`Unjudged::Broken`] when the settings do not fit into it.
    pub fn settings<T: DeserializeOwned>(&self) -> Result<T, Unjudged> {
        serde_json::to_value(&self.request.settings)
            .and_then(serde_json::from_value)
            .map_err(|error| {
                Unjudged::Broken(format!("The program cannot use its settings: {error}."))
            })
    }

    /// Its files. The folder holds others too, such as installed libraries, and they are not the
    /// work.
    pub fn files(&self) -> impl Iterator<Item = WorkFile<'_>> {
        let names = self.names.split(|byte| *byte == 0);
        names.filter(|name| !name.is_empty()).map(|name| WorkFile {
            tree: Path::new(self.request.tree.as_ref()),
            name,
        })
    }
}

/// A file of the work.
#[derive(Debug, Clone, Copy)]
pub struct WorkFile<'w> {
    tree: &'w Path,
    /// Its path from the top of the work, as git has it.
    name: &'w [u8],
}

impl WorkFile<'_> {
    /// Whether its name ends with `ending`.
    pub fn ends_with(&self, ending: &str) -> bool {
        self.name.ends_with(ending.as_bytes())
    }

    /// Its path from the top of the work, as a finding names it.
    ///
    /// # Errors
    /// [`Unjudged::Incomplete`] when the name is not UTF-8. No answer can name such a file.
    pub fn name(&self) -> Result<&str, Unjudged> {
        std::str::from_utf8(self.name).map_err(|_| {
            let name = String::from_utf8_lossy(self.name);
            Unjudged::Incomplete(format!("The name of the file '{name}' is not UTF-8."))
        })
    }

    /// The file, to be read from its beginning.
    ///
    /// # Errors
    /// [`Unjudged::Incomplete`] when it is not in the folder, as in a sparse checkout, or its name
    /// is not UTF-8. [`Unjudged::Broken`] when it cannot be opened.
    pub fn open(&self) -> Result<File, Unjudged> {
        let name = self.name()?;
        File::open(self.tree.join(name)).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Unjudged::Incomplete(format!("The file '{name}' is not in the folder."))
            } else {
                Unjudged::Broken(format!("The file '{name}' is unreadable: {error}."))
            }
        })
    }

    /// All that is in it.
    ///
    /// # Errors
    /// As for [`WorkFile::open`].
    pub fn read(&self) -> Result<Vec<u8>, Unjudged> {
        let mut content = Vec::new();
        self.open()?.read_to_end(&mut content)?;
        Ok(content)
    }
}
