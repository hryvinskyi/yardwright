//! What a program is asked about, as its author sees it: work to judge, or a project to look at.

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::Path;

use serde::de::DeserializeOwned;
use thiserror::Error;
use yw_extension::{CheckRequest, DiscoverRequest};

/// Why there is no judgement of the work, or no look at the project.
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

/// The files that a program is asked about.
#[derive(Debug)]
struct Listed<'a> {
    /// The folder that they are named from.
    tree: &'a Path,
    /// Their names, each ended by a byte of zero.
    names: Vec<u8>,
}

impl<'a> Listed<'a> {
    /// The files in the folder `tree` that the file `list` names.
    fn of(tree: &'a str, list: &str) -> Result<Self, Unjudged> {
        let names = fs::read(list).map_err(|error| {
            Unjudged::Broken(format!("The list of the files is unreadable: {error}."))
        })?;
        let tree = Path::new(tree);
        Ok(Self { tree, names })
    }

    fn files(&self) -> impl Iterator<Item = WorkFile<'_>> {
        let names = self.names.split(|byte| *byte == 0);
        names.filter(|name| !name.is_empty()).map(|name| WorkFile {
            tree: self.tree,
            name,
        })
    }
}

/// The project that a program looks at.
#[derive(Debug)]
pub struct Project<'a> {
    request: &'a DiscoverRequest<'a>,
    listed: Listed<'a>,
}

impl<'a> Project<'a> {
    /// The project that the `request` is about.
    ///
    /// # Errors
    /// [`Unjudged::Broken`] when the list of its files cannot be read.
    pub(crate) fn of(request: &'a DiscoverRequest<'a>) -> Result<Self, Unjudged> {
        let listed = Listed::of(&request.tree, &request.files)?;
        Ok(Self { request, listed })
    }

    /// All that was asked, word for word.
    pub const fn request(&self) -> &DiscoverRequest<'a> {
        self.request
    }

    /// Its files, new ones with them. One of them can be gone, and one can be a link:
    /// [`WorkFile::open`] answers [`Unjudged::Incomplete`] for both, and a program that can do
    /// without such a file passes over it then.
    pub fn files(&self) -> impl Iterator<Item = WorkFile<'_>> {
        self.listed.files()
    }
}

/// The work.
#[derive(Debug)]
pub struct Work<'a> {
    request: &'a CheckRequest<'a>,
    listed: Listed<'a>,
}

impl<'a> Work<'a> {
    /// The work that the `request` is about.
    ///
    /// # Errors
    /// [`Unjudged::Broken`] when the list of its files cannot be read.
    pub(crate) fn of(request: &'a CheckRequest<'a>) -> Result<Self, Unjudged> {
        let listed = Listed::of(&request.tree, &request.files)?;
        Ok(Self { request, listed })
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
        self.listed.files()
    }
}

/// A file of the work or of the project.
#[derive(Debug, Clone, Copy)]
pub struct WorkFile<'w> {
    tree: &'w Path,
    /// Its path from the top, as git has it.
    name: &'w [u8],
}

impl WorkFile<'_> {
    /// Whether its name ends with `ending`.
    pub fn ends_with(&self, ending: &str) -> bool {
        self.name.ends_with(ending.as_bytes())
    }

    /// Its path from the top, as an answer names it.
    ///
    /// # Errors
    /// [`Unjudged::Incomplete`] when the name is not UTF-8. No answer can name such a file.
    pub fn name(&self) -> Result<&str, Unjudged> {
        std::str::from_utf8(self.name).map_err(|_| {
            let name = String::from_utf8_lossy(self.name);
            Unjudged::Incomplete(format!("The name of the file '{name}' is not UTF-8."))
        })
    }

    /// The file, to be read from its beginning. A link is not followed, because it can lead out of
    /// the folder.
    ///
    /// # Errors
    /// [`Unjudged::Incomplete`] when it is not in the folder, as in a sparse checkout, when it is a
    /// link or lies behind one, or when its name is not UTF-8. [`Unjudged::Broken`] when it cannot
    /// be opened.
    pub fn open(&self) -> Result<File, Unjudged> {
        let name = self.name()?;
        let unopened = |error: io::Error| {
            if error.kind() == io::ErrorKind::NotFound {
                Unjudged::Incomplete(format!("The file '{name}' is not in the folder."))
            } else {
                Unjudged::Broken(format!("The file '{name}' is unreadable: {error}."))
            }
        };
        let mut path = self.tree.to_owned();
        for part in Path::new(name) {
            path.push(part);
            if fs::symlink_metadata(&path).map_err(unopened)?.is_symlink() {
                let why = format!("The file '{name}' is a link, or lies behind one.");
                return Err(Unjudged::Incomplete(why));
            }
        }
        File::open(path).map_err(unopened)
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
