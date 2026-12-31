//! Where the text of a file is, and the way to it.

use std::path::Path;

use yw_code_languages::{TELLING_BYTES, is_data};
use yw_code_model::names::RelativePath;

use crate::error::Result;
use crate::git::{Disk, Objects};

/// Where the text of a file is, so that another text is never taken for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Text {
    /// The name of an object.
    Object(String),
    /// The stamp of a file on the disk.
    Stamp(String),
}

impl Text {
    /// The text by which the store knows it again.
    pub(crate) fn told(&self) -> &str {
        match self {
            Self::Object(told) | Self::Stamp(told) => told,
        }
    }
}

/// The texts of a checkout, for as many threads as ask at one time.
pub(crate) struct Texts<'r> {
    pub(crate) disk: Disk<'r>,
    pub(crate) objects: Objects,
}

impl<'r> Texts<'r> {
    pub(crate) fn new(root: &'r Path) -> Self {
        Self {
            disk: Disk::new(root),
            objects: Objects::new(root),
        }
    }

    pub(crate) fn read(&self, path: &RelativePath, text: &Text) -> Result<Vec<u8>> {
        match text {
            Text::Object(object) => self.objects.read(object),
            Text::Stamp(stamp) => self.disk.read(path, stamp),
        }
    }

    /// Whether a file is data by its beginning, however large it is.
    pub(crate) fn is_data(&self, path: &RelativePath, text: &Text) -> Result<bool> {
        let beginning = match text {
            Text::Object(object) => self.objects.beginning(object, TELLING_BYTES),
            Text::Stamp(_) => self.disk.beginning(path, TELLING_BYTES),
        };
        Ok(is_data(&beginning?))
    }
}
