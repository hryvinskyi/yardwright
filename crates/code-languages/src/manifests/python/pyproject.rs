//! What a `pyproject.toml` says, in the tables of the standard, of Poetry and of uv.

use std::collections::BTreeMap;
use std::ops::Range;

use yw_code_model::gaps::Gap;
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;

use super::names::normalized;
use super::requirements::named;
use crate::manifests::toml::{Entry, Manifest, Table};

/// A dependency as one manifest states it.
pub(super) struct Declared {
    pub(super) name: String,
    pub(super) requirement: Option<String>,
    /// The path of it, as Poetry writes one.
    pub(super) path: Option<String>,
    pub(super) development: bool,
    pub(super) site: Option<Site>,
    pub(super) manifest: RelativePath,
}

/// Where uv takes a dependency from, when that is in the repository.
pub(super) enum Source {
    /// The member of the workspace that has its name.
    Workspace,
    Path(String),
}

/// What a `pyproject.toml` says of a package.
pub(super) struct Project {
    /// None for a file that only configures tools, and for code that is no distribution.
    pub(super) name: Option<String>,
    pub(super) version: Option<String>,
    pub(super) dependencies: Vec<Declared>,
    /// By the names under which an index keeps them.
    pub(super) sources: BTreeMap<String, Source>,
}

/// The dependencies of one manifest while they are collected.
struct Reading<'f> {
    manifest: &'f Manifest<'f>,
    /// Each with where it starts, by which they are put in the order of the text.
    found: Vec<(usize, Declared)>,
}

/// The entries of a table that is there.
fn entries<'m>(from: Option<Table<'m>>) -> impl Iterator<Item = Entry<'m>> {
    from.into_iter().flat_map(|table| table.entries())
}

impl Reading<'_> {
    fn declare(
        &mut self,
        name: &str,
        requirement: Option<String>,
        path: Option<String>,
        development: bool,
        at: Range<usize>,
    ) {
        let own = Declared {
            name: name.to_owned(),
            requirement,
            path,
            development,
            site: self.manifest.site(at.clone()),
            manifest: self.manifest.path().clone(),
        };
        self.found.push((at.start, own));
    }

    /// A list of requirements as the standard writes them.
    fn list(&mut self, list: Option<Entry<'_>>, development: bool) {
        // What includes another group is a table, whose own list is read where it stands.
        let all = list.map(|list| list.texts()).unwrap_or_default();
        for (written, at) in all {
            if let Some((name, requirement)) = named(written) {
                self.declare(name, requirement, None, development, at);
            }
        }
    }

    /// A table of Poetry, which names a dependency by its key.
    fn poetry(&mut self, from: Option<Table<'_>>, development: bool) {
        for entry in entries(from) {
            let name = entry.key();
            // The language itself is no distribution.
            if name == "python" {
                continue;
            }
            let detailed = entry.table();
            let requirement = match &detailed {
                Some(detailed) => detailed.text("version"),
                None => entry.text(),
            };
            let path = detailed.and_then(|detailed| detailed.text("path"));
            let requirement = requirement.map(str::to_owned);
            let path = path.map(str::to_owned);
            self.declare(name, requirement, path, development, entry.key_span());
        }
    }
}

impl Project {
    pub(super) fn read(path: &RelativePath, bytes: &[u8]) -> Result<Self, Gap> {
        let manifest = Manifest::read(path, bytes)?;
        let root = manifest.root();
        let project = root.table("project");
        let tool = root.table("tool");
        let poetry = tool.as_ref().and_then(|tool| tool.table("poetry"));
        let mut reading = Reading {
            manifest: &manifest,
            found: Vec::new(),
        };

        if let Some(project) = &project {
            reading.list(project.get("dependencies"), false);
            for entry in entries(project.table("optional-dependencies")) {
                reading.list(Some(entry), false);
            }
        }
        for entry in entries(root.table("dependency-groups")) {
            reading.list(Some(entry), true);
        }
        if let Some(poetry) = &poetry {
            reading.poetry(poetry.table("dependencies"), false);
            reading.poetry(poetry.table("dev-dependencies"), true);
            for group in entries(poetry.table("group")) {
                let group = group.table();
                reading.poetry(group.and_then(|group| group.table("dependencies")), true);
            }
        }

        let both = [project, poetry];
        let stated = |key| both.iter().flatten().find_map(|own| own.text(key));
        let mut found = reading.found;
        found.sort_by_key(|(at, _)| *at);
        Ok(Self {
            name: stated("name").map(str::to_owned),
            version: stated("version").map(str::to_owned),
            dependencies: found.into_iter().map(|(_, one)| one).collect(),
            sources: sources(tool),
        })
    }
}

/// The dependencies that `[tool.uv.sources]` says to take from the repository.
fn sources(tool: Option<Table<'_>>) -> BTreeMap<String, Source> {
    let uv = tool.and_then(|tool| tool.table("uv"));
    let mut found = BTreeMap::new();
    for entry in entries(uv.and_then(|uv| uv.table("sources"))) {
        let Some(own) = entry.table() else {
            continue;
        };
        let is_member = own
            .get("workspace")
            .and_then(|workspace| workspace.boolean());
        let source = if is_member == Some(true) {
            Source::Workspace
        } else if let Some(path) = own.text("path") {
            Source::Path(path.to_owned())
        } else {
            continue;
        };
        found.insert(normalized(entry.key()), source);
    }
    found
}
