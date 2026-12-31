//! A checkout that a test makes up, and what reads it.

mod checkout;
mod publisher;
mod statements;

pub use checkout::{Checkout, Reading};
pub use publisher::{Archive, Endless, Machine, branch, main_branch, publisher, shelf};
pub use statements::facts_of;

use yw_code_model::names::{RelativePath, RepositoryId};
use yw_code_model::reader::{GraphReader, SymbolId};
use yw_code_model::snapshot::{Revision, Shelf};
use yw_code_store::{Purpose, Store, ViewKey, ViewName};

pub fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

pub fn revision(digit: char) -> Revision {
    Revision::parse(&digit.to_string().repeat(40)).unwrap()
}

/// A view of `widgets` in a project.
pub fn view(project: &str, name: ViewName) -> ViewKey {
    ViewKey {
        shelf: Shelf {
            project: project.to_owned(),
            repository: RepositoryId::parse("widgets").unwrap(),
        },
        name,
    }
}

pub fn working() -> ViewKey {
    view("local", ViewName::Working)
}

/// A store in a directory that goes with the test.
pub struct Kept {
    pub directory: tempfile::TempDir,
    pub store: Store,
}

impl Kept {
    pub fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(&directory.path().join("graph.sqlite3"), Purpose::Machine).unwrap();
        Self { directory, store }
    }

    pub fn file(&self) -> std::path::PathBuf {
        self.directory.path().join("graph.sqlite3")
    }

    /// The same file as another process would open it.
    pub fn again(&self) -> Store {
        Store::open(&self.file(), Purpose::Machine).unwrap()
    }

    /// The database behind the store.
    pub fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.file()).unwrap()
    }
}

/// Where the declarations of a name stand, as `path#qualified name`.
pub fn places(reader: &(impl GraphReader + ?Sized), name: &str) -> Vec<String> {
    let page = reader.declarations_named(name, 100).unwrap();
    page.rows
        .iter()
        .map(|row| format!("{}#{}", row.file.path, row.qualified))
        .collect()
}

/// The one declaration of a name.
pub fn only(reader: &impl GraphReader, name: &str) -> SymbolId {
    let page = reader.declarations_named(name, 2).unwrap();
    assert_eq!(page.rows.len(), 1, "one declaration of {name}");
    page.rows[0].id()
}
