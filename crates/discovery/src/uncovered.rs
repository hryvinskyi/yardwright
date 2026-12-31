//! The files that no component is made of.

use std::collections::BTreeMap;

use crate::documents::{DOCUMENTS, extension};
use crate::found::Uncovered;
use crate::packages::Packages;
use crate::told::Taken;
use crate::tree::{Tree, around, is_passed_over, parted};

/// The ends of the names of files that are no code: data, settings, manifests, pictures and the like.
const NO_CODE: [&str; 58] = [
    "avif",
    "bin",
    "cfg",
    "conf",
    "crt",
    "csv",
    "dat",
    "diff",
    "dist",
    "eot",
    "example",
    "gif",
    "gz",
    "ico",
    "ini",
    "jpeg",
    "jpg",
    "json",
    "json5",
    "jsonc",
    "jsonl",
    "lock",
    "log",
    "map",
    "mo",
    "mod",
    "mp3",
    "mp4",
    "neon",
    "ogg",
    "otf",
    "patch",
    "pdf",
    "pem",
    "plist",
    "png",
    "po",
    "pot",
    "properties",
    "pub",
    "sha256",
    "snap",
    "sum",
    "svg",
    "toml",
    "tsv",
    "ttf",
    "txt",
    "wav",
    "webm",
    "webp",
    "woff",
    "woff2",
    "work",
    "xml",
    "yaml",
    "yml",
    "zip",
];

pub(crate) fn uncovered(tree: &Tree, packages: &Packages, told: &Taken<'_>) -> Vec<Uncovered> {
    let mut kinds: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for root in &packages.roots {
        kinds.entry(&root.folder).or_default().push(root.kind);
    }
    let covers = |folder: &str, file: &str, end: &str| {
        let mut kinds = kinds.get(folder).into_iter().flatten();
        kinds.any(|kind| packages.kinds[*kind].covers().contains(&end)) || told.covers(folder, file)
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for name in tree.names() {
        let (folder, file) = parted(name);
        let Some(end) = extension(file).filter(|_| !is_passed_over(folder)) else {
            continue;
        };
        let is_code = !NO_CODE.contains(&end.as_str()) && !DOCUMENTS.contains(&end.as_str());
        if is_code && !around(name).any(|folder| covers(folder, file, &end)) {
            *counts.entry(end).or_default() += 1;
        }
    }
    let counted = counts.into_iter();
    let mut uncovered: Vec<_> = counted
        .map(|(extension, files)| Uncovered { extension, files })
        .collect();
    uncovered.sort_by_key(|uncovered| std::cmp::Reverse(uncovered.files));
    uncovered
}
