//! What `tsconfig.json` and `jsconfig.json` say of the names of modules.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;

use yw_code_model::gaps::Gap;
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::{Reach, ReachedNames, SourceRoot};

use super::modules::{Modules, all_in, ending_of, segments};
use super::roots::EXPORTS;
use super::said::{Said, Unread, led};
use super::{Repository, Standing};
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

/// The names that an alias speaks of: what they begin with, which of those that do, and what they are
/// written with at their end.
type Aliased = (Vec<String>, ReachedNames, String);

/// Names that modules are imported by, and what they may stand for.
type Alias = (Aliased, Places);

/// The directories or modules that names may stand for, and whether these may be written with the ending
/// of a file as well. There are none when nothing stands where the alias points.
struct Places {
    directories: Vec<Directory>,
    takes_endings: bool,
}

/// What one configuration says of names.
#[derive(Default)]
struct Aliases {
    known: Vec<Alias>,
    unread: Vec<Unread>,
}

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
    paths: Option<Paths<'c>>,
    /// The directory from which names without a dot are counted.
    base: Option<Directory>,
    written: Option<Directory>,
    read: Option<Directory>,
}

/// The aliases, with the configuration that states them.
struct Paths<'c> {
    stated: &'c Json<'c>,
    config: &'c Manifest<'c>,
    /// What is said besides of an alias that is not understood: that the configuration of the package
    /// extends this one. None where the place of this one tells already that it holds for the package.
    beside: Option<Gap>,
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
        repository: &Repository<'_>,
        package: &Directory,
        gaps: &mut Vec<Gap>,
    ) -> Names {
        let modules = &repository.modules;
        let mut around = std::iter::once(package.clone()).chain(above(package));
        let own = around.find_map(|directory| nearest_in(self.files, &directory));
        let mut names = Names::default();
        let mut found: Vec<Alias> = Vec::new();
        // Where each name stands among those that were found.
        let mut known: HashMap<Aliased, usize> = HashMap::new();
        let mut unclear: HashSet<Aliased> = HashSet::new();
        let mut unread = Vec::new();
        let inside = self.inside.get(package).into_iter().flatten();
        for (place, config) in own.iter().chain(inside).enumerate() {
            let settled = self.settled(repository, config, gaps);
            if place == 0 && own.is_some() {
                names.built = settled.written.clone().map(|written| {
                    let read = settled.read.clone();
                    (written, read.unwrap_or_else(|| config.directory()))
                });
            }
            let own = aliases(modules, &settled, gaps);
            unread.extend(own.unread);
            for (aliased, places) in own.known {
                let other = known.get(&aliased).and_then(|place| found.get(*place));
                match other {
                    None => {
                        known.insert(aliased.clone(), found.len());
                        found.push((aliased, places));
                    }
                    // Which of the two holds for a file is not told by its package.
                    Some((_, other)) if other.directories != places.directories => {
                        unclear.insert(aliased);
                    }
                    Some(_) => {}
                }
            }
        }
        // The name that says more holds before the one that says less.
        found.sort_by_key(|((prefix, _, _), _)| Reverse(prefix.len()));
        let said = found.into_iter().map(|(aliased, places)| {
            let is_unclear = unclear.contains(&aliased);
            let (prefix, names, ending) = aliased;
            Said {
                prefix,
                names,
                ending,
                takes_endings: places.takes_endings,
                leads: if is_unclear {
                    Vec::new()
                } else {
                    places.directories
                },
            }
        });
        let led = led(modules, package, said.collect(), &unread);
        let roots = led.into_iter().map(|own| SourceRoot {
            directory: own.directory,
            prefix: own.prefix,
            each_file_alone: false,
            test: false,
            reach: Reach {
                names: own.names,
                own_only: true,
            },
        });
        names.roots = roots.collect();
        names
    }

    /// What a configuration says with those that it extends. Of several the last one holds.
    fn settled(
        &self,
        repository: &Repository<'_>,
        config: &RelativePath,
        gaps: &mut Vec<Gap>,
    ) -> Settled<'_> {
        let mut settled = Settled::default();
        let mut seen: HashSet<RelativePath> = HashSet::new();
        // Each with what the first one says of the entry that leads there.
        let mut waiting: Vec<(RelativePath, Option<Gap>)> = vec![(config.clone(), None)];
        while let Some((path, through)) = waiting.pop() {
            let Some(own) = self
                .configs
                .get(&path)
                .filter(|_| seen.insert(path.clone()))
            else {
                continue;
            };
            let directory = path.directory();
            // A gap in a directory around the first one holds for the same files.
            let beside = through.clone().filter(|_| !directory.holds(config));
            let options = own.root().get("compilerOptions");
            let option = |name| options.and_then(|options| options.get(name));
            let place = |name| resolved(&directory, option(name)?.text()?);
            settled.base = settled.base.or_else(|| place("baseUrl"));
            settled.written = settled.written.or_else(|| place("outDir"));
            settled.read = settled.read.or_else(|| place("rootDir"));
            settled.paths = settled.paths.or_else(|| {
                Some(Paths {
                    stated: option("paths")?,
                    config: own,
                    beside: beside.clone(),
                })
            });
            for (text, at) in super::listed(own.root().get("extends")) {
                let extended = if text.starts_with('.') {
                    self.extended(&directory, text)
                } else {
                    let (name, inside) = parted(text);
                    match repository.standing(&directory, name) {
                        Standing::Here(package) => self.offered(repository, &package, inside),
                        Standing::Unsure => None,
                        // Most of these say only how strictly the code is checked.
                        Standing::Outside => continue,
                    }
                };
                let gap = own.unread_names(text, at);
                // One that is broken is among the files and not among the configurations.
                if let Some(path) = extended.filter(|path| self.configs.contains_key(path)) {
                    waiting.push((path, through.clone().or(Some(gap))));
                } else {
                    gaps.push(gap);
                    gaps.extend(beside.clone());
                }
            }
        }
        settled
    }

    /// The configuration that a package offers under a path inside it, or as its own without one.
    fn offered(
        &self,
        repository: &Repository<'_>,
        package: &Directory,
        inside: &str,
    ) -> Option<RelativePath> {
        let root = repository.manifests.get(package)?.root();
        if let Some(exports) = root.get(EXPORTS) {
            let name = if inside.is_empty() {
                ".".to_owned()
            } else {
                format!("./{inside}")
            };
            return self.extended(package, exports.get(&name)?.text()?);
        }
        if inside.is_empty() {
            let own = root.get("tsconfig").and_then(Json::text);
            return self.extended(package, own.unwrap_or("tsconfig.json"));
        }
        self.extended(package, inside)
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

/// The name of a package at the beginning of a path, and what stands behind it.
fn parted(path: &str) -> (&str, &str) {
    let parts = if path.starts_with('@') { 2 } else { 1 };
    let behind = path.match_indices('/').nth(parts - 1);
    behind
        .and_then(|(at, _)| Some((path.get(..at)?, path.get(at + 1..)?)))
        .unwrap_or((path, ""))
}

/// The configuration that holds for the files of a directory by standing in it.
fn nearest_in(files: &ManifestFiles, directory: &Directory) -> Option<RelativePath> {
    let mut own = NEAREST.iter().filter_map(|name| child(directory, name));
    own.find(|path| files.has_file(path))
}

/// The names that a configuration gives to modules.
fn aliases(modules: &Modules<'_>, settled: &Settled<'_>, gaps: &mut Vec<Gap>) -> Aliases {
    let mut found = Aliases::default();
    let every = (Vec::new(), ReachedNames::Everything, String::new());
    if let Some(paths) = &settled.paths {
        let config = paths.config;
        let own = config.path().directory();
        let base = settled.base.as_ref().unwrap_or(&own);
        for entry in paths.stated.entries() {
            let (pattern, at) = (entry.key(), entry.key_span());
            let Some(aliased) = beginning(pattern) else {
                gaps.push(config.unread_names(pattern, at));
                gaps.extend(paths.beside.clone());
                found.unread.push(Unread::of(pattern, false));
                continue;
            };
            let is_whole = aliased.1 == ReachedNames::Itself;
            let targets = entry.value.texts();
            let takes_endings = if is_whole {
                !is_of_package(pattern)
            } else {
                targets.iter().any(|(target, _)| target.ends_with('*'))
            };
            let mut directories = Vec::new();
            for (target, at) in targets {
                match place_of(modules, base, target, is_whole) {
                    Some(own) => directories.push(own),
                    None => tell(gaps, config, target, at),
                }
            }
            // Two patterns may be two spellings of one name.
            let mut known = found.known.iter_mut();
            match known.find(|(other, _)| *other == aliased) {
                Some((_, others)) => {
                    others.directories.extend(directories);
                    others.takes_endings |= takes_endings;
                }
                None => {
                    let places = Places {
                        directories,
                        takes_endings,
                    };
                    found.known.push((aliased, places));
                }
            }
        }
    }
    // An alias of all names leaves none that are counted from the directory.
    if let Some(base) = &settled.base
        && !found.known.iter().any(|(aliased, _)| *aliased == every)
    {
        let places = Places {
            directories: vec![base.clone()],
            takes_endings: true,
        };
        found.known.push((every, places));
    }
    found
}

fn tell(gaps: &mut Vec<Gap>, config: &Manifest<'_>, target: &str, at: Range<usize>) {
    gaps.push(config.missing(target, at));
}

/// The names that a pattern describes. None when it takes a name apart in the middle of a part.
fn beginning(pattern: &str) -> Option<Aliased> {
    if let Some((_, behind)) = pattern.split_once('*') {
        let prefix = segments(all_in(pattern)?);
        let names = if prefix.is_empty() {
            ReachedNames::Everything
        } else {
            ReachedNames::Inside
        };
        return Some((prefix, names, behind.to_owned()));
    }
    let own = RelativePath::parse(pattern).ok()?;
    let prefix = if is_of_package(pattern) {
        segments(pattern)
    } else {
        module_of(&own)
    };
    let ending = ending_of(pattern, &prefix);
    Some((prefix, ReachedNames::Itself, ending))
}

/// Whether a name could be that of a package, which may end like that of a file and is known whole.
fn is_of_package(name: &str) -> bool {
    let parts = segments(name).len();
    parts == 1 || (parts == 2 && name.starts_with('@'))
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
