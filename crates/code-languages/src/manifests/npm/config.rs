//! What `tsconfig.json` and `jsconfig.json` say of the names of modules.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

use yw_code_model::gaps::Gap;
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::{Reach, ReachedNames, SourceRoot};

use super::modules::{Modules, all_in};
use super::roots::segments;
use crate::manifests::ManifestFiles;
use crate::manifests::json::{Form, Json};
use crate::manifests::manifest::Manifest;
use crate::manifests::paths::{above, child, resolved};
use crate::typescript::module_of;

/// The files that say how the code around them is read, the first one first.
const NEAREST: [&str; 2] = ["tsconfig.json", "jsconfig.json"];

/// Whether a file of this name is a configuration, or one that others are made of.
pub(super) fn is_config(file_name: &str) -> bool {
    let is_named = |own: &str| {
        let own = own.trim_end_matches(".json");
        file_name.strip_prefix(own).is_some_and(|rest| {
            rest == ".json" || (rest.starts_with('.') && rest.ends_with(".json"))
        })
    };
    NEAREST.iter().any(|own| is_named(own))
}

/// The configurations of a repository.
pub(super) struct Configs<'f> {
    files: &'f ManifestFiles,
    configs: BTreeMap<RelativePath, Manifest<'f>>,
    /// The configurations that hold for a part of a package, by the directory of the package.
    inside: BTreeMap<Directory, Vec<RelativePath>>,
}

/// The names that an alias speaks of: what they begin with, and which of those that do.
type Aliased = (Vec<String>, ReachedNames);

/// Names that modules are imported by, and the directories or modules that they may stand for.
type Alias = (Aliased, Vec<Directory>);

/// What the configurations say to one package.
#[derive(Debug, Default)]
pub(super) struct Names {
    /// Where the names of modules lead that a configuration gives.
    pub(super) roots: Vec<SourceRoot>,
    /// The directory that a build writes, and the one that it reads.
    pub(super) built: Option<(Directory, Directory)>,
}

/// What a configuration says together with those that it is made of.
#[derive(Default)]
struct Settled<'c> {
    /// The aliases, with the configuration that states them.
    paths: Option<(&'c Json<'c>, &'c Manifest<'c>)>,
    /// The directory from which names without a dot are counted.
    base: Option<Directory>,
    written: Option<Directory>,
    read: Option<Directory>,
}

impl<'f> Configs<'f> {
    pub(super) fn read(
        files: &'f ManifestFiles,
        packages: &BTreeMap<Directory, Manifest<'f>>,
        gaps: &mut Vec<Gap>,
    ) -> Self {
        let mut configs = BTreeMap::new();
        for (path, bytes) in files.texts_of(is_config) {
            match Manifest::read(path, bytes, Form::Relaxed) {
                Ok(config) => {
                    configs.insert(path.clone(), config);
                }
                Err(gap) => gaps.push(gap),
            }
        }
        let mut inside: BTreeMap<Directory, Vec<RelativePath>> = BTreeMap::new();
        let holding: BTreeSet<Directory> = configs.keys().map(RelativePath::directory).collect();
        for directory in holding {
            let package = above(&directory).find(|above| packages.contains_key(above));
            let package = package.filter(|_| !packages.contains_key(&directory));
            if let (Some(package), Some(config)) = (package, nearest_in(files, &directory)) {
                inside.entry(package).or_default().push(config);
            }
        }
        Self {
            files,
            configs,
            inside,
        }
    }

    /// The names that modules have for the code of a package.
    pub(super) fn names(
        &self,
        modules: &Modules<'_>,
        package: &Directory,
        gaps: &mut Vec<Gap>,
    ) -> Names {
        let mut around = std::iter::once(package.clone()).chain(above(package));
        let own = around.find_map(|directory| nearest_in(self.files, &directory));
        let mut names = Names::default();
        let mut found: Vec<Alias> = Vec::new();
        // Where each name stands among those that were found.
        let mut known: HashMap<Aliased, usize> = HashMap::new();
        let mut unclear: HashSet<Aliased> = HashSet::new();
        let inside = self.inside.get(package).into_iter().flatten();
        for (place, config) in own.iter().chain(inside).enumerate() {
            let settled = self.settled(config, gaps);
            if place == 0 && own.is_some() {
                names.built = settled.written.clone().map(|written| {
                    let read = settled.read.clone();
                    (written, read.unwrap_or_else(|| config.directory()))
                });
            }
            for (aliased, directories) in aliases(modules, &settled, gaps) {
                let other = known.get(&aliased).and_then(|place| found.get(*place));
                match other {
                    None => {
                        known.insert(aliased.clone(), found.len());
                        found.push((aliased, directories));
                    }
                    // Which of the two holds for a file is not told by its package.
                    Some((_, other)) if *other != directories => {
                        unclear.insert(aliased);
                    }
                    Some(_) => {}
                }
            }
        }
        // The name that says more holds before the one that says less.
        found.sort_by_key(|((prefix, _), _)| Reverse(prefix.len()));
        for (aliased, directories) in found {
            let is_unclear = unclear.contains(&aliased);
            let (prefix, reached) = aliased;
            let root = |directory, names| SourceRoot {
                directory,
                prefix: prefix.clone(),
                each_file_alone: false,
                test: false,
                reach: Reach {
                    names,
                    own_only: true,
                },
            };
            if !is_unclear {
                let own = directories.into_iter();
                names.roots.extend(own.map(|own| root(own, reached)));
            } else if !prefix.is_empty() {
                // An alias of fewer parts does not speak of these names.
                names
                    .roots
                    .push(root(package.clone(), ReachedNames::Nothing));
            }
        }
        names
    }

    /// What a configuration says with those that it extends. Of several the last one holds.
    fn settled(&self, config: &RelativePath, gaps: &mut Vec<Gap>) -> Settled<'_> {
        let mut settled = Settled::default();
        let mut seen: HashSet<RelativePath> = HashSet::new();
        let mut waiting = vec![config.clone()];
        while let Some(path) = waiting.pop() {
            let Some(own) = self
                .configs
                .get(&path)
                .filter(|_| seen.insert(path.clone()))
            else {
                continue;
            };
            let directory = path.directory();
            let options = own.root().get("compilerOptions");
            let option = |name| options.and_then(|options| options.get(name));
            let place = |name| resolved(&directory, option(name)?.text()?);
            settled.base = settled.base.or_else(|| place("baseUrl"));
            settled.written = settled.written.or_else(|| place("outDir"));
            settled.read = settled.read.or_else(|| place("rootDir"));
            settled.paths = settled.paths.or_else(|| Some((option("paths")?, own)));
            for (text, at) in super::listed(own.root().get("extends")) {
                // The others are packages.
                if !text.starts_with('.') {
                    continue;
                }
                match self.extended(&directory, text) {
                    Some(path) => waiting.push(path),
                    None => gaps.push(own.unread_names(text, at)),
                }
            }
        }
        settled
    }

    /// The configuration that another one names, with or without the ending of its file.
    fn extended(&self, directory: &Directory, text: &str) -> Option<RelativePath> {
        let whole = format!("{text}.json");
        let mut paths = [text, &whole]
            .into_iter()
            .filter_map(|text| child(directory, text));
        paths.find(|path| is_config(path.file_name()) && self.files.has_file(path))
    }
}

/// The configuration that holds for the files of a directory by standing in it.
fn nearest_in(files: &ManifestFiles, directory: &Directory) -> Option<RelativePath> {
    let mut own = NEAREST.iter().filter_map(|name| child(directory, name));
    own.find(|path| files.has_file(path))
}

/// The names that a configuration gives to modules.
fn aliases(modules: &Modules<'_>, settled: &Settled<'_>, gaps: &mut Vec<Gap>) -> Vec<Alias> {
    let mut found: Vec<Alias> = Vec::new();
    if let Some((paths, config)) = settled.paths {
        let own = config.path().directory();
        let base = settled.base.as_ref().unwrap_or(&own);
        for entry in paths.entries() {
            let (pattern, at) = (entry.key(), entry.key_span());
            let Some(aliased) = beginning(pattern) else {
                gaps.push(config.unread_names(pattern, at));
                continue;
            };
            let is_whole = aliased.1 == ReachedNames::Itself;
            let mut directories = Vec::new();
            for (target, at) in entry.value.texts() {
                match place_of(modules, base, target, is_whole) {
                    Some(own) => directories.push(own),
                    None => tell(gaps, config, target, at),
                }
            }
            if directories.is_empty() {
                continue;
            }
            // Two patterns may be two spellings of one name.
            match found.iter_mut().find(|(other, _)| *other == aliased) {
                Some((_, others)) => others.extend(directories),
                None => found.push((aliased, directories)),
            }
        }
    }
    if let Some(base) = &settled.base {
        found.push(((Vec::new(), ReachedNames::Everything), vec![base.clone()]));
    }
    found
}

fn tell(gaps: &mut Vec<Gap>, config: &Manifest<'_>, target: &str, at: Range<usize>) {
    gaps.push(config.missing(target, at));
}

/// The names that a pattern describes. None when it takes a name apart in the middle of a part.
fn beginning(pattern: &str) -> Option<Aliased> {
    if pattern.contains('*') {
        return all_in(pattern).map(|above| (segments(above), ReachedNames::Inside));
    }
    let own = RelativePath::parse(pattern).ok()?;
    let parts = own.parts().count();
    // The name of a package may end like that of a file.
    let is_package = parts == 1 || (parts == 2 && pattern.starts_with('@'));
    let prefix = if is_package {
        segments(pattern)
    } else {
        module_of(&own)
    };
    Some((prefix, ReachedNames::Itself))
}

/// The module or the directory that a target of an alias stands for.
fn place_of(
    modules: &Modules<'_>,
    base: &Directory,
    target: &str,
    is_whole: bool,
) -> Option<Directory> {
    if !is_whole {
        return modules.directory_of_all(base, target);
    }
    modules
        .module(base, target)
        .or_else(|| modules.directory(base, target))
}
