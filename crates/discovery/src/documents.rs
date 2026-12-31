//! Folders of documents.

use std::collections::BTreeMap;

use crate::tree::{Tree, around, depth, is_passed_over, parted};

/// The ends of the names of documents.
pub(crate) const DOCUMENTS: [&str; 6] = ["adoc", "asciidoc", "markdown", "md", "mdx", "rst"];

/// The ends of the names of files that stand beside documents without being code.
const BESIDE: [&str; 11] = [
    "gif", "ico", "jpeg", "jpg", "pdf", "png", "svg", "txt", "webp", "yaml", "yml",
];

/// What folders for documents are called, whatever else is in them.
const FOLDERS: [&str; 8] = [
    "doc",
    "docs",
    "documentation",
    "handbook",
    "kb",
    "knowledge",
    "knowledge-base",
    "wiki",
];

/// How many documents a folder of another name has at least.
const FEWEST: usize = 3;

/// What `file` ends with, in small letters.
pub(crate) fn extension(file: &str) -> Option<String> {
    let (stem, end) = file.rsplit_once('.')?;
    let is_one = !stem.is_empty() && (1..=10).contains(&end.len());
    (is_one && end.chars().all(|c| c.is_ascii_alphanumeric())).then(|| end.to_ascii_lowercase())
}

#[derive(Default)]
struct Inside {
    documents: usize,
    others: usize,
}

/// The folders of documents, none of them in another, each with how many it has. The top is one when the
/// project `is_documents` and nothing else.
pub(crate) fn folders(
    tree: &Tree,
    has_packages: bool,
    is_elsewhere: impl Fn(&str) -> bool,
) -> Vec<(String, usize)> {
    let mut inside: BTreeMap<&str, Inside> = BTreeMap::new();
    for name in tree.names() {
        let (folder, file) = parted(name);
        if is_passed_over(folder) {
            continue;
        }
        let Some(end) = extension(file) else {
            continue;
        };
        for folder in around(name) {
            let inside = inside.entry(folder).or_default();
            if DOCUMENTS.contains(&end.as_str()) {
                inside.documents += 1;
            } else if !BESIDE.contains(&end.as_str()) {
                inside.others += 1;
            }
        }
    }
    let mut folders: Vec<_> = inside.into_iter().collect();
    folders.sort_by_key(|(folder, _)| depth(folder));
    let mut found: Vec<(String, usize)> = Vec::new();
    for (folder, inside) in folders {
        let is_one = if folder.is_empty() {
            !has_packages && inside.others == 0 && inside.documents > 0
        } else if FOLDERS.contains(&parted(folder).1) {
            inside.documents > 0
        } else {
            inside.others == 0 && inside.documents >= FEWEST
        };
        let is_in_another = || {
            let mut above = around(folder);
            above.any(|above| found.iter().any(|(found, _)| found == above))
        };
        if is_one && !is_in_another() && !is_elsewhere(folder) {
            found.push((folder.to_owned(), inside.documents));
        }
    }
    found
}
