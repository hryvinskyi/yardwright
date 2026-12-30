//! Where the code of a package stands.

use std::collections::BTreeSet;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::{Reach, SourceRoot};

use crate::manifests::ManifestFiles;
use crate::manifests::paths::{child, resolved};
use crate::manifests::toml::Manifest;

/// The directories whose files are each a program of its own, and whether they are tests.
const PROGRAMS: [(&str, bool); 4] = [
    ("src/bin", false),
    ("tests", true),
    ("examples", false),
    ("benches", true),
];

/// The lists of programs that a manifest may have, and whether they are tests.
const LISTS: [(&str, bool); 4] = [
    ("bin", false),
    ("test", true),
    ("example", false),
    ("bench", true),
];

/// The name by which code names the library of a package; none when the package has no name.
pub(super) fn code_name(manifest: &Manifest<'_>) -> Option<String> {
    let root = manifest.root();
    let library = root.table("lib").and_then(|own| own.text("name"));
    let name = library.or_else(|| root.table("package")?.text("name"))?;
    Some(name.replace('-', "_"))
}

/// The roots of the package in a directory. A program that begins in a file by whose name nothing
/// says so leaves a gap, since its modules are then looked for in the wrong place.
pub(super) fn roots(
    files: &ManifestFiles,
    directory: &Directory,
    manifest: &Manifest<'_>,
    gaps: &mut Vec<Gap>,
) -> Vec<SourceRoot> {
    let mut roots = Roots(Vec::new());
    let prefix: Vec<String> = code_name(manifest).into_iter().collect();
    let has = |path: &str| child(directory, path).is_some_and(|path| files.has_file(&path));
    let table = manifest.root();

    let library = table.table("lib").and_then(|own| own.get("path"));
    let mut named: Vec<_> = library
        .into_iter()
        .map(|entry| (entry, prefix.clone(), false))
        .collect();
    if library.is_none() && (has("src/lib.rs") || has("src/main.rs")) {
        roots.add(resolved(directory, "src"), prefix, false, false);
    }
    for (list, test) in LISTS {
        let programs = table.tables(list);
        let paths = programs.iter().filter_map(|own| own.get("path"));
        named.extend(paths.map(|entry| (entry, Vec::new(), test)));
    }
    for (entry, prefix, test) in named {
        let Some(written) = entry.text() else {
            continue;
        };
        let path = child(directory, written).filter(|path| files.has_file(path));
        let is_known = path.as_ref().is_some_and(|path| is_entry(directory, path));
        if !is_known {
            let at = Some(entry.span());
            gaps.push(manifest.gap(GapReason::UnresolvedName, at, written));
        }
        let above = path.map(|path| path.directory());
        if above
            .as_ref()
            .is_some_and(|above| !is_of_programs(directory, above))
        {
            roots.add(above, prefix, false, test);
        }
    }
    if library.is_some() && has("src/main.rs") {
        roots.add(resolved(directory, "src"), Vec::new(), false, false);
    }
    for (name, test) in PROGRAMS {
        let Some(own) = resolved(directory, name) else {
            continue;
        };
        let mut inside = BTreeSet::new();
        let mut is_there = false;
        for file in files.below(&own) {
            let above = file.directory();
            if above == own {
                is_there |= file.file_name().ends_with(".rs");
            } else if file.file_name() == "main.rs" && is_directly_in(&above, &own) {
                inside.insert(above);
            }
        }
        if is_there {
            roots.add(Some(own), Vec::new(), true, test);
        }
        for own in inside {
            roots.add(Some(own), Vec::new(), false, test);
        }
    }
    roots.0
}

struct Roots(Vec<SourceRoot>);

impl Roots {
    /// Adds a root, unless its directory is one already.
    fn add(
        &mut self,
        directory: Option<Directory>,
        prefix: Vec<String>,
        each_file_alone: bool,
        test: bool,
    ) {
        if let Some(directory) = directory
            && !self.0.iter().any(|root| root.directory == directory)
        {
            self.0.push(SourceRoot {
                directory,
                prefix,
                each_file_alone,
                test,
                reach: Reach::default(),
            });
        }
    }
}

/// Whether a file is told to be the first of a program or a library by where it stands.
fn is_entry(package: &Directory, path: &RelativePath) -> bool {
    matches!(path.file_name(), "lib.rs" | "main.rs") || is_of_programs(package, &path.directory())
}

fn is_of_programs(package: &Directory, directory: &Directory) -> bool {
    PROGRAMS
        .iter()
        .any(|(name, _)| resolved(package, name).as_ref() == Some(directory))
}

fn is_directly_in(directory: &Directory, above: &Directory) -> bool {
    directory.path().map(RelativePath::directory).as_ref() == Some(above)
}
