//! The names of a project's files, and the folders they are in.

use std::collections::BTreeSet;

/// Folders with others' code, samples, and what a build made. A package there is none of the project's.
const PASSED_OVER: [&str; 8] = [
    "__fixtures__",
    "examples",
    "fixtures",
    "node_modules",
    "target",
    "testdata",
    "third_party",
    "vendor",
];

/// The names, each from the top of the project with `/` between its parts.
pub(crate) struct Tree {
    names: BTreeSet<String>,
}

impl Tree {
    pub(crate) fn new(names: impl IntoIterator<Item = String>) -> Self {
        Self {
            names: names.into_iter().collect(),
        }
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    /// Whether there is a file somewhere below the `folder`.
    pub(crate) fn has_folder(&self, folder: &str) -> bool {
        folder.is_empty() || self.below(folder).next().is_some()
    }

    /// The names of the files below the `folder`, at any depth.
    pub(crate) fn below(&self, folder: &str) -> impl Iterator<Item = &str> {
        let start = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        self.names
            .range(start.clone()..)
            .map(String::as_str)
            .take_while(move |name| name.starts_with(&start))
    }
}

/// The folder of the file `name`, empty at the top, and what the file is called there.
pub(crate) fn parted(name: &str) -> (&str, &str) {
    name.rsplit_once('/').unwrap_or(("", name))
}

/// `name` as a file or folder in `folder`.
pub(crate) fn within(folder: &str, name: &str) -> String {
    match (folder, name) {
        ("", name) => name.to_owned(),
        (folder, "") => folder.to_owned(),
        (folder, name) => format!("{folder}/{name}"),
    }
}

/// The folder that `path` leads to from `folder`; `None` when it leaves the project or is a full path.
pub(crate) fn led_to(folder: &str, path: &str) -> Option<String> {
    if path.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The folders around `name`, the nearest first and the top last.
pub(crate) fn around(name: &str) -> impl Iterator<Item = &str> {
    let mut left = Some(name);
    std::iter::from_fn(move || {
        let (folder, _) = parted(left?);
        left = (!folder.is_empty()).then_some(folder);
        Some(folder)
    })
}

pub(crate) fn depth(folder: &str) -> usize {
    folder.split('/').filter(|part| !part.is_empty()).count()
}

/// Whether what lies in `folder` is none of the project's own work.
pub(crate) fn is_passed_over(folder: &str) -> bool {
    folder
        .split('/')
        .any(|part| part.starts_with('.') || PASSED_OVER.contains(&part))
}
