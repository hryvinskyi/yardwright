//! Where a graph is kept between two questions.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use yw_code_store::{Purpose, Store, StoreError};

use crate::error::{Error, Result};

const FILE: &str = "graph.sqlite3";

/// The store of a checkout, which is opened when it is needed first.
#[derive(Debug)]
pub(crate) struct Cache {
    /// None for a store that ends with the process.
    directory: Option<PathBuf>,
    store: OnceLock<Store>,
}

impl Cache {
    pub(crate) fn new(directory: Option<&Path>) -> Self {
        Self {
            directory: directory.map(Path::to_owned),
            store: OnceLock::new(),
        }
    }

    /// The file; none for a store in memory.
    pub(crate) fn file(&self) -> Option<PathBuf> {
        self.directory.as_ref().map(|above| above.join(FILE))
    }

    /// The store. It is made when there is none yet.
    pub(crate) fn store(&self) -> Result<&Store> {
        if let Some(store) = self.store.get() {
            return Ok(store);
        }
        let store = match self.file() {
            Some(file) => Store::open(&file, Purpose::Machine),
            None => Store::in_memory(),
        }
        .map_err(|error| self.failed(error))?;
        // Of two threads that came at one time the store of the first is the one of both.
        Ok(self.store.get_or_init(|| store))
    }

    /// The store, if anything was kept already.
    pub(crate) fn kept(&self) -> Result<Option<&Store>> {
        let is_there = self.store.get().is_some() || self.file().is_some_and(|file| file.exists());
        if is_there {
            self.store().map(Some)
        } else {
            Ok(None)
        }
    }

    /// What a failure of the store means to the person who asked.
    pub(crate) fn failed(&self, error: StoreError) -> Error {
        match (error, &self.directory) {
            (StoreError::Moved, _) => Error::Moved,
            (StoreError::Damaged(_), Some(directory)) => Error::Damaged(directory.clone()),
            // The files are those of the checkout: what kept them from being read is told by itself.
            (StoreError::Source(cause), _) => match cause.downcast::<Error>() {
                Ok(own) => *own,
                Err(cause) => Error::Store(StoreError::Source(cause)),
            },
            (other, _) => Error::Store(other),
        }
    }
}
