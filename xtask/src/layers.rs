//! Which crates of the workspace each crate may be built from.
//!
//! `xtask/layers.toml` holds a row for every crate. The workspace is held to it both ways: a crate
//! built from one its row does not name fails, and so does a row that names one the crate is not
//! built from, so that the rows always say what the workspace is.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use serde::Deserialize;
use thiserror::Error;

/// The rows, relative to the repository's root.
pub const ROWS: &str = "xtask/layers.toml";

/// The crates of the workspace that each of its crates is built from.
pub type Layers = BTreeMap<String, BTreeSet<String>>;

/// Why the workspace could not be held to its rows.
#[derive(Debug, Error)]
pub enum LayersError {
    /// The rows could not be read.
    #[error("{ROWS}: {0}")]
    Rows(#[source] io::Error),
    /// The rows are not a crate and a list of crates each.
    #[error("{ROWS}: {0}")]
    Form(#[from] toml::de::Error),
    /// Cargo could not be asked.
    #[error("cargo metadata could not be run: {0}")]
    NotRun(#[source] io::Error),
    /// Cargo refused.
    #[error("cargo metadata: {0}")]
    Refused(String),
    /// Cargo answered something else than it documents.
    #[error("cargo metadata answered what this cannot read: {0}")]
    Unreadable(#[from] serde_json::Error),
}

/// One way in which the workspace and its rows differ.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Error)]
pub enum Difference {
    /// A crate has no row.
    #[error("{0} has no row")]
    NoRow(String),
    /// A row is for no crate of the workspace.
    #[error("the row of {0} is for no crate of the workspace")]
    NoCrate(String),
    /// A crate is built from one that its row does not name.
    #[error("{from} is built from {on}, which its row does not name")]
    NotNamed {
        /// The crate.
        from: String,
        /// What it is built from.
        on: String,
    },
    /// A row names a crate that its own is not built from.
    #[error("the row of {from} names {on}, which it is not built from")]
    NotBuiltFrom {
        /// The crate of the row.
        from: String,
        /// What the row names.
        on: String,
    },
}

/// How the workspace at `root` differs from its rows.
///
/// # Errors
/// [`LayersError`] when either cannot be read.
pub fn differences(root: &Path) -> Result<Vec<Difference>, LayersError> {
    let rows = fs::read_to_string(root.join(ROWS)).map_err(LayersError::Rows)?;
    Ok(compared(&toml::from_str(&rows)?, &built(&metadata(root)?)))
}

/// Every difference between the `rows` and what is `built`, crate by crate.
fn compared(rows: &Layers, built: &Layers) -> Vec<Difference> {
    let mut found = Vec::new();
    for (from, on) in built {
        let Some(named) = rows.get(from) else {
            found.push(Difference::NoRow(from.clone()));
            continue;
        };
        found.extend(on.difference(named).map(|on| Difference::NotNamed {
            from: from.clone(),
            on: on.clone(),
        }));
        found.extend(named.difference(on).map(|on| Difference::NotBuiltFrom {
            from: from.clone(),
            on: on.clone(),
        }));
    }
    let gone = rows.keys().filter(|row| !built.contains_key(*row));
    found.extend(gone.cloned().map(Difference::NoCrate));
    found
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    /// None for what the crate itself is built from.
    kind: Option<String>,
    /// Where it lies, for one of the workspace.
    path: Option<String>,
}

/// What `metadata` says each crate of the workspace is built from, its build script included and its
/// tests left out.
fn built(metadata: &Metadata) -> Layers {
    let of = |package: &Package| {
        let built_from = package.dependencies.iter().filter(|dependency| {
            dependency.path.is_some() && dependency.kind.as_deref() != Some("dev")
        });
        built_from
            .map(|dependency| dependency.name.clone())
            .collect()
    };
    let packages = metadata.packages.iter();
    packages
        .map(|package| (package.name.clone(), of(package)))
        .collect()
}

/// What cargo says of the workspace at `root`. It resolves nothing and reads no registry.
fn metadata(root: &Path) -> Result<Metadata, LayersError> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let answer = Command::new(cargo)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root)
        .output()
        .map_err(LayersError::NotRun)?;
    if !answer.status.success() {
        let said = String::from_utf8_lossy(&answer.stderr).trim().to_owned();
        return Err(LayersError::Refused(said));
    }
    Ok(serde_json::from_slice(&answer.stdout)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layers(rows: &str) -> Layers {
        toml::from_str(rows).unwrap()
    }

    #[test]
    fn a_crate_is_built_from_what_its_row_names_and_from_nothing_else() {
        let rows = layers("inner = []\nouter = [\"inner\"]\nstore = [\"inner\"]\n");
        assert_eq!(compared(&rows, &rows), []);

        let turned = layers("inner = [\"store\"]\nouter = []\nstore = [\"inner\"]\n");
        let pair = |from: &str, on: &str| (from.to_owned(), on.to_owned());
        let (from, on) = pair("inner", "store");
        let not_named = Difference::NotNamed { from, on };
        let (from, on) = pair("outer", "inner");
        let not_built_from = Difference::NotBuiltFrom { from, on };
        assert_eq!(compared(&rows, &turned), [not_named, not_built_from]);
    }

    #[test]
    fn every_crate_has_a_row_and_every_row_a_crate() {
        let found = compared(&layers("gone = []\n"), &layers("new = []\n"));
        let (new, gone) = ("new".to_owned(), "gone".to_owned());
        assert_eq!(found, [Difference::NoRow(new), Difference::NoCrate(gone)]);
    }

    #[test]
    fn what_only_tests_use_and_what_a_registry_holds_is_left_out() {
        let answer = r#"{"packages": [{"name": "outer", "dependencies": [
            {"name": "inner", "kind": null, "path": "/work/inner"},
            {"name": "generator", "kind": "build", "path": "/work/generator"},
            {"name": "fakes", "kind": "dev", "path": "/work/fakes"},
            {"name": "serde", "kind": null}
        ]}]}"#;
        let metadata: Metadata = serde_json::from_str(answer).unwrap();
        assert_eq!(
            built(&metadata),
            layers("outer = [\"generator\", \"inner\"]\n")
        );
    }
}
