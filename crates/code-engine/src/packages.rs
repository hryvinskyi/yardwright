//! Which modules a name can mean by the source roots and the dependencies of its file's package.

use std::sync::Arc;

use yw_code_model::facts::{ChildModule, FileModule, ModuleRef};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Directory, Ecosystem, Language, RelativePath};
use yw_code_model::packages::{Dependency, Package, ReachedNames, SourceRoot};
use yw_code_model::reader::{GraphReader, OutsideTarget, SourceFile};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::segments;
use crate::trail::Missing;

/// The endings of files by which JavaScript and TypeScript may name a module.
const ENDINGS: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

/// The file by which they mean its directory.
const ENTRY: &str = "index";

/// The first file of a library of Rust where its manifest names no other one.
const LIBRARY: &str = "lib.rs";

/// The crates that take a file in, where it may be of several.
struct Crates {
    /// The files of the programs that stand alone, among them the file itself when it is one.
    programs: Vec<Arc<SourceFile>>,
    /// The directory of the source root around the file; none when the file is not of that crate.
    root: Option<Directory>,
}

/// Where a dependency leads.
pub(crate) enum Led {
    /// To one of these modules of the repository, the likeliest first.
    Here(Vec<FileModule>),
    /// To a package whose code is not here.
    Outside(Box<Missing>),
    /// No package names a dependency that begins so.
    Nowhere,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// The crates that take a file in. A program of which a manifest names the file, and one that stands
    /// in a directory where each file is a program, take in what they declare, and so does a source root
    /// with its first file, whatever that is called. A file that no program declares is of the source
    /// root around it, whether the root declares it or not.
    fn crates_of(&self, file: &Arc<SourceFile>) -> Result<Crates, EngineError> {
        let packages = self.lookups.packages()?;
        let roots = own_packages(&packages, &file.path).into_iter();
        let (named, directories): (Vec<_>, Vec<_>) = roots
            .flat_map(|package| &package.roots)
            .partition(|root| is_one_program(root));
        let around = directories
            .into_iter()
            .filter(|root| root.directory.holds(&file.path))
            .max_by_key(|root| depth(&root.directory));
        let mut programs = Vec::new();
        if named.iter().any(|root| is_first_of(file, root)) {
            programs.push(Arc::clone(file));
        }
        programs.extend(self.programs_beside(&named, around, file)?);
        let mut root = None;
        if let Some(around) = around {
            let beside = if around.each_file_alone {
                self.programs_in(&around.directory, file)?
            } else {
                self.libraries_in(&around.directory, file)?
            };
            for program in beside {
                if programs.iter().all(|known| known.id != program.id) {
                    programs.push(program);
                }
            }
            if !around.each_file_alone && (programs.is_empty() || self.is_of_root(around, file)?) {
                root = Some(around.directory.clone());
            }
            // One that nothing takes in may be the library itself.
            if programs.is_empty()
                && file.path.directory() == around.directory
                && file.module != below(&around.directory, &[])
                && self.may_have_another_library(&around.directory, file)?
                && !self.is_of_root(around, file)?
            {
                programs.push(Arc::clone(file));
            }
        }
        Ok(Crates { programs, root })
    }

    /// The modules that a path means when it is counted from the root of the crate of a file. When the
    /// file may be of several crates, the path means a module of each.
    pub fn under_own_root(
        &self,
        file: &Arc<SourceFile>,
        inside: &[String],
    ) -> Result<Vec<FileModule>, EngineError> {
        let crates = self.crates_of(file)?;
        let mut modules = Vec::new();
        for program in &crates.programs {
            add(&mut modules, self.in_program(program, inside)?);
        }
        if let Some(directory) = &crates.root {
            add(&mut modules, vec![below(directory, inside)]);
        }
        Ok(modules)
    }

    /// The modules that a path means which a file states by its own place, as Rust does for the modules
    /// above it and below it. By its place a module of a program that stands alone is one of the
    /// directory of the program, and what is above it is the file of the program.
    pub fn by_own_place(
        &self,
        file: &Arc<SourceFile>,
        path: &[String],
    ) -> Result<Vec<FileModule>, EngineError> {
        let stated = || vec![FileModule::Tree(path.to_vec())];
        if file.language != Language::rust() {
            return Ok(stated());
        }
        let crates = self.crates_of(file)?;
        let own = crates.programs.iter().find(|one| one.id == file.id);
        if let Some(inside) = path.strip_prefix(segments(&file.module)) {
            return match own {
                Some(program) => self.in_program(program, inside),
                None => Ok(stated()),
            };
        }
        let mut modules = Vec::new();
        for program in &crates.programs {
            let directory = below(&program.path.directory(), &[]);
            let Some(inside) = path.strip_prefix(segments(&directory)) else {
                continue;
            };
            if program.id != file.id {
                add(&mut modules, self.in_program(program, inside)?);
            } else if self.declares(program, inside)? {
                // It is a module of the file itself, whatever takes the file in.
                return Ok(stated());
            }
        }
        if modules.is_empty() || crates.root.is_some() {
            add(&mut modules, stated());
        }
        Ok(modules)
    }

    /// The programs of which a manifest names the file, and that take this other file in. One that
    /// stands above the directory of the nearest root has no modules there.
    fn programs_beside(
        &self,
        programs: &[&SourceRoot],
        around: Option<&SourceRoot>,
        file: &SourceFile,
    ) -> Result<Vec<Arc<SourceFile>>, EngineError> {
        let mut found = Vec::new();
        for root in programs {
            let Some(directory) = root.directory.path().map(RelativePath::directory) else {
                continue;
            };
            let is_above =
                around.is_some_and(|around| depth(&around.directory) > depth(&directory));
            let Some(way) = way_below(&directory, file).filter(|_| !is_above) else {
                continue;
            };
            for row in self.lookups.files_of(&below(&root.directory, &[]))?.iter() {
                if is_first_of(&row.file, root)
                    && row.file.language == file.language
                    && self.declares(&row.file, way)?
                {
                    found.push(Arc::clone(&row.file));
                }
            }
        }
        Ok(found)
    }

    /// Whether the first file of a source root takes another file in.
    fn is_of_root(&self, root: &SourceRoot, file: &SourceFile) -> Result<bool, EngineError> {
        let Some(way) = way_below(&root.directory, file) else {
            return Ok(false);
        };
        let first = below(&root.directory, &[]);
        for row in self.lookups.files_of(&first)?.iter() {
            if self.declares(&row.file, way)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether a source root has no file whose name says that it is the library.
    fn may_have_another_library(
        &self,
        directory: &Directory,
        file: &SourceFile,
    ) -> Result<bool, EngineError> {
        let firsts = self.lookups.files_of(&below(directory, &[]))?;
        let mut names = firsts.iter().map(|row| row.file.path.file_name());
        Ok(file.language == Language::rust() && names.all(|name| name != LIBRARY))
    }

    /// The files that may be the library of a source root, where none has the name that says so, and
    /// that take a file in. By its place such a file is a module, so that what it declares is told
    /// below it. Where a file does stand there, the one above it is a module indeed.
    fn libraries_in(
        &self,
        directory: &Directory,
        file: &SourceFile,
    ) -> Result<Vec<Arc<SourceFile>>, EngineError> {
        let Some(way) = way_below(directory, file).filter(|way| !way.is_empty()) else {
            return Ok(Vec::new());
        };
        if !self.may_have_another_library(directory, file)? {
            return Ok(Vec::new());
        }
        let mut libraries = Vec::new();
        for beside in self.lookups.files_in(directory)?.iter() {
            let library = &beside.file;
            if library.id == file.id || library.language != file.language {
                continue;
            }
            let mut takes_it_in = false;
            let mut is_module = false;
            for many in 1..=way.len() {
                let module = joined(&library.module, way.get(..many).unwrap_or_default());
                is_module |= !self.lookups.files_of(&module)?.is_empty();
                let children = beside.children.as_ref();
                takes_it_in |= children.is_none_or(|children| children.contains(&module));
            }
            if beside.children.is_none() {
                // It may declare the file as soon as something is known of it.
                self.lookups.skeleton(library)?;
            }
            if takes_it_in && !is_module {
                libraries.push(Arc::clone(library));
            }
        }
        Ok(libraries)
    }

    /// The programs of a directory where each file is one that take a file in: the file itself when it
    /// stands there, and those that declare it or a module above it.
    fn programs_in(
        &self,
        directory: &Directory,
        file: &Arc<SourceFile>,
    ) -> Result<Vec<Arc<SourceFile>>, EngineError> {
        let mut programs = Vec::new();
        if file.path.directory() == *directory {
            programs.push(Arc::clone(file));
        }
        let Some(way) = way_below(directory, file) else {
            return Ok(programs);
        };
        let ways = (1..=way.len()).filter_map(|many| way.get(..many));
        let on_it: Vec<_> = ways.map(|way| below(directory, way)).collect();
        // The answer is another one as soon as another file declares one of these, which touches the
        // module.
        for module in &on_it {
            self.lookups.files_of(module)?;
        }
        for beside in self.lookups.files_in(directory)?.iter() {
            let program = &beside.file;
            if program.id == file.id || program.language != file.language {
                continue;
            }
            let takes_it_in = if let Some(children) = &beside.children {
                on_it.iter().any(|module| children.contains(module))
            } else {
                // It may declare the file as soon as something is known of it.
                self.lookups.skeleton(program)?;
                true
            };
            if takes_it_in {
                programs.push(Arc::clone(program));
            }
        }
        Ok(programs)
    }

    /// The modules that a path means in a program that stands alone: one inside its file, and one
    /// that it declares and another file beside it holds.
    fn in_program(
        &self,
        program: &SourceFile,
        inside: &[String],
    ) -> Result<Vec<FileModule>, EngineError> {
        let mut modules = vec![joined(&program.module, inside)];
        if self.declares(program, inside)? {
            modules.push(below(&program.path.directory(), inside));
        }
        Ok(modules)
    }

    /// Whether a module is the file of a program that stands alone and takes another file in. That one
    /// is then a module below it, although it stands beside it by its path.
    pub fn is_program_above(
        &self,
        module: &FileModule,
        file: &Arc<SourceFile>,
    ) -> Result<bool, EngineError> {
        let above = segments(module).split_last().map(|(_, above)| above);
        if !above.is_some_and(|above| segments(&file.module).starts_with(above)) {
            return Ok(false);
        }
        let programs = self.crates_of(file)?.programs;
        let mut others = programs.iter().filter(|program| program.id != file.id);
        Ok(others.any(|program| program.module == *module))
    }

    /// Whether a file declares a module on this way, which is counted from the directory of the file.
    /// Of a file whose declarations are not known it is not said that it does not.
    fn declares(&self, file: &SourceFile, way: &[String]) -> Result<bool, EngineError> {
        if way.is_empty() {
            return Ok(false);
        }
        let Some(skeleton) = self.lookups.skeleton(file)? else {
            return Ok(true);
        };
        let beside = below(&file.path.directory(), &[]);
        // By its name alone a file may be no program, and its modules are then told below it.
        let above = [segments(&beside), segments(&file.module)];
        let is_on_it = |child: &ChildModule| match &child.module {
            ModuleRef::Tree(path) => above.iter().any(|above| {
                let inside = path.strip_prefix(*above);
                inside.is_some_and(|inside| !inside.is_empty() && way.starts_with(inside))
            }),
            ModuleRef::Named(_)
            | ModuleRef::Root(_)
            | ModuleRef::Absolute(_)
            | ModuleRef::Package { .. } => false,
        };
        Ok(skeleton.children.iter().any(is_on_it))
    }

    /// The modules that a path means when it is counted from a source root of the file's package.
    pub fn under_roots(
        &self,
        file: &SourceFile,
        path: &[String],
    ) -> Result<Vec<FileModule>, EngineError> {
        let packages = self.lookups.packages()?;
        let mut modules = Vec::new();
        for package in own_packages(&packages, &file.path) {
            let roots = package.roots.iter().filter(|root| !root.each_file_alone);
            // What the package offers to others does not hide what its own files name so.
            let (own, offered): (Vec<_>, Vec<_>) = roots.partition(|root| root.reach.own_only);
            // Where an alias speaks of a name, the directory that other names are counted from does
            // not.
            let spoken = nearest(&own, path);
            modules.extend(spoken.unwrap_or_else(|| without_prefix(&own, path).collect()));
            let mut others = nearest(&offered, path).unwrap_or_default();
            others.extend(without_prefix(&offered, path));
            modules.extend(with_directories(package, others));
        }
        Ok(modules)
    }

    /// The dependency that a path begins with. A path without a segment is the name itself.
    pub fn in_dependency(
        &self,
        at: &Spot,
        stated: &ModuleRef,
        path: &[String],
        name: &str,
    ) -> Result<Led, EngineError> {
        let packages = self.lookups.packages()?;
        let whole = [name.to_owned()];
        let begins = if path.is_empty() { &whole } else { path };
        let named = own_packages(&packages, &at.file.path)
            .into_iter()
            .flat_map(|package| package.dependencies.iter().map(move |one| (package, one)))
            .filter_map(|(package, one)| {
                longest_beginning(one, begins).map(|length| (length, package, one))
            })
            .max_by_key(|(length, _, _)| *length);
        let Some((length, package, dependency)) = named else {
            return Ok(Led::Nowhere);
        };
        let Some(local) = &dependency.local else {
            let missing = outside(at, stated, name, package, dependency);
            return Ok(Led::Outside(Box::new(missing)));
        };
        let rest = path.get(length..).unwrap_or_default();
        let modules = packages
            .iter()
            .filter(|one| one.directory == *local && one.ecosystem == package.ecosystem)
            .flat_map(|one| modules_in(one, path, rest))
            .collect();
        Ok(Led::Here(modules))
    }

    /// Whether a manifest is here of the package that a place is in.
    pub fn has_manifest(&self, at: &Spot) -> Result<bool, EngineError> {
        Ok(package_of(&self.lookups.packages()?, &at.file.path).is_some())
    }

    /// Whether a file stands where only tests are.
    pub fn is_for_tests(&self, path: &RelativePath) -> Result<bool, EngineError> {
        Ok(stands_among_tests(&self.lookups.packages()?, path))
    }
}

/// Whether a file stands where only tests are.
pub fn stands_among_tests(packages: &[Package], path: &RelativePath) -> bool {
    own_packages(packages, path)
        .into_iter()
        .flat_map(|package| &package.roots)
        .filter(|root| root.directory.holds(path))
        .max_by_key(|root| depth(&root.directory))
        .is_some_and(|root| root.test)
}

/// The packages a file is of: in each ecosystem the innermost one that holds it.
pub(crate) fn own_packages<'p>(packages: &'p [Package], file: &RelativePath) -> Vec<&'p Package> {
    let holding = || packages.iter().filter(|one| one.directory.holds(file));
    holding()
        .filter(|one| {
            holding().all(|other| {
                other.ecosystem != one.ecosystem || depth(&other.directory) <= depth(&one.directory)
            })
        })
        .collect()
}

/// The innermost package that holds a file.
pub fn package_of<'p>(packages: &'p [Package], file: &RelativePath) -> Option<&'p Package> {
    own_packages(packages, file)
        .into_iter()
        .rev()
        .max_by_key(|package| depth(&package.directory))
}

/// Adds the modules that are not among these yet.
fn add(modules: &mut Vec<FileModule>, others: Vec<FileModule>) {
    for module in others {
        if !modules.contains(&module) {
            modules.push(module);
        }
    }
}

/// Whether a root is one file that is a program of its own, whatever stands beside it. Its directory
/// is then the module of the file.
fn is_one_program(root: &SourceRoot) -> bool {
    root.each_file_alone && root.reach.names == ReachedNames::Itself
}

/// Whether a file is the one of such a root.
fn is_first_of(file: &SourceFile, root: &SourceRoot) -> bool {
    let above = root.directory.path().map(RelativePath::directory);
    above.is_some_and(|above| file.path.directory() == above)
        && file.module == below(&root.directory, &[])
}

/// The module of a file as it is counted from a directory; none when it stands elsewhere.
fn way_below<'f>(directory: &Directory, file: &'f SourceFile) -> Option<&'f [String]> {
    let above = below(directory, &[]);
    segments(&file.module).strip_prefix(segments(&above))
}

fn depth(directory: &Directory) -> usize {
    directory.path().map_or(0, |path| path.parts().count())
}

fn below(directory: &Directory, inside: &[String]) -> FileModule {
    let above = directory.path().into_iter().flat_map(RelativePath::parts);
    FileModule::Tree(
        above
            .map(str::to_owned)
            .chain(inside.iter().cloned())
            .collect(),
    )
}

/// A module inside another one.
pub(crate) fn joined(module: &FileModule, inside: &[String]) -> FileModule {
    let mut joined = module.clone();
    match &mut joined {
        FileModule::Tree(segments) | FileModule::Named(segments) => {
            segments.extend(inside.iter().cloned());
        }
    }
    joined
}

/// How many segments of a path are the beginning by which code names a dependency.
pub(crate) fn longest_beginning(dependency: &Dependency, path: &[String]) -> Option<usize> {
    if dependency.imported_as.is_empty() {
        return (path.first() == Some(&dependency.name)).then_some(1);
    }
    dependency
        .imported_as
        .iter()
        .filter(|beginning| path.starts_with(beginning))
        .map(Vec::len)
        .max()
}

/// The modules of a package that a path may mean which other packages name it by: `rest` is the path
/// behind the name of the dependency, which a manifest may have given.
pub(crate) fn modules_in(package: &Package, path: &[String], rest: &[String]) -> Vec<FileModule> {
    let roots: Vec<&SourceRoot> = package
        .roots
        .iter()
        .filter(|root| !root.each_file_alone && !root.test && !root.reach.own_only)
        .collect();
    let mut modules = nearest(&roots, path)
        .or_else(|| nearest(&roots, &by_own_name(package, rest)))
        .unwrap_or_else(|| under_any_name(&roots, rest));
    modules.extend(without_prefix(&roots, path));
    modules.extend(without_prefix(&roots, rest));
    with_directories(package, modules)
}

/// The modules that a path means by the roots with the longest prefix that speak of it; none when no
/// root does. A root that only the package itself uses may speak of a file under the name without its
/// ending: where it says that nothing is there, nothing is, and where it leads somewhere, that stands
/// beside what the path as it is written means.
fn nearest(roots: &[&SourceRoot], path: &[String]) -> Option<Vec<FileModule>> {
    let written = spoken_of(roots, path);
    let own = roots.iter().copied();
    let own: Vec<_> = own.filter(|root| root.reach.own_only).collect();
    let others = without_ending(path).and_then(|bare| spoken_of(&own, &bare));
    match (written, others) {
        (_, Some(others)) if others.is_empty() => Some(others),
        (Some(mut modules), Some(others)) if !modules.is_empty() => {
            add(&mut modules, others);
            Some(modules)
        }
        (written, _) => written,
    }
}

/// The same for the path just as it is given. Of roots with one prefix, that of the name alone says the
/// most.
fn spoken_of(roots: &[&SourceRoot], path: &[String]) -> Option<Vec<FileModule>> {
    let told = |root: &SourceRoot| {
        let inside = path.strip_prefix(root.prefix.as_slice())?;
        let weight = match (root.reach.names, inside.is_empty()) {
            (ReachedNames::Itself, true) => 2,
            (ReachedNames::Everything, _) | (ReachedNames::Inside, false) => 1,
            (ReachedNames::Nothing, _) => 0,
            (ReachedNames::Itself, false) | (ReachedNames::Inside, true) => return None,
        };
        (!root.prefix.is_empty()).then_some((root.prefix.len(), weight))
    };
    let most = roots.iter().filter_map(|root| told(root)).max()?;
    let nearest = roots.iter().filter(|root| told(root) == Some(most));
    let open = nearest.filter(|root| root.reach.names != ReachedNames::Nothing);
    let modules = open.flat_map(|root| {
        let inside = path.strip_prefix(root.prefix.as_slice());
        inside.map(|inside| meant(root, inside)).unwrap_or_default()
    });
    Some(modules.collect())
}

/// The modules that a path below a root may mean. What only the package itself reaches by a root is
/// no other package, so that the path names a file: its ending says nothing, and an entry stands for
/// its directory. The name of a package may end just so, which is why the path still has both.
fn meant(root: &SourceRoot, inside: &[String]) -> Vec<FileModule> {
    let mut modules = vec![below(&root.directory, inside)];
    if !root.reach.own_only {
        return modules;
    }
    let bare = without_ending(inside);
    match bare.as_deref().unwrap_or(inside).split_last() {
        Some((last, above)) if last == ENTRY => modules.push(below(&root.directory, above)),
        Some(_) | None => modules.extend(bare.map(|bare| below(&root.directory, &bare))),
    }
    modules
}

/// The path of a file without the ending by which JavaScript and TypeScript may name it; none when it
/// has none.
fn without_ending(path: &[String]) -> Option<Vec<String>> {
    let (last, above) = path.split_last()?;
    let (stem, ending) = last.rsplit_once('.')?;
    let has_one = !stem.is_empty() && ENDINGS.contains(&ending);
    has_one.then(|| above.iter().cloned().chain([stem.to_owned()]).collect())
}

/// The modules of a package together with the directories that some of them name by their entry: in
/// JavaScript and TypeScript the file `index` of a directory is the module of the directory.
fn with_directories(package: &Package, modules: Vec<FileModule>) -> Vec<FileModule> {
    if package.ecosystem != Ecosystem::npm() {
        return modules;
    }
    let mut all = Vec::new();
    for module in modules {
        let directory = match &module {
            FileModule::Tree(path) => path.split_last().filter(|(last, _)| *last == ENTRY),
            FileModule::Named(_) => None,
        };
        let directory = directory.map(|(_, above)| FileModule::Tree(above.to_vec()));
        add(&mut all, vec![module]);
        add(&mut all, directory.into_iter().collect());
    }
    all
}

/// The modules that a path means below the roots without a prefix, beside whatever others say.
fn without_prefix<'r>(
    roots: &'r [&SourceRoot],
    path: &'r [String],
) -> impl Iterator<Item = FileModule> + 'r {
    let open = roots.iter().filter(|root| match root.reach.names {
        ReachedNames::Everything | ReachedNames::Inside => root.prefix.is_empty(),
        ReachedNames::Itself | ReachedNames::Nothing => false,
    });
    open.flat_map(move |root| meant(root, path))
}

/// A path as it is written where the package has its own name.
fn by_own_name(package: &Package, rest: &[String]) -> Vec<String> {
    let name = package.name.split('/').map(str::to_owned);
    name.chain(rest.iter().cloned()).collect()
}

/// The modules below the roots of a package whose code has another name there than any prefix says.
fn under_any_name(roots: &[&SourceRoot], rest: &[String]) -> Vec<FileModule> {
    let open = roots.iter().filter(|root| match root.reach.names {
        ReachedNames::Everything => !root.prefix.is_empty(),
        ReachedNames::Itself | ReachedNames::Inside | ReachedNames::Nothing => false,
    });
    open.map(|root| below(&root.directory, rest)).collect()
}

fn outside(
    at: &Spot,
    stated: &ModuleRef,
    name: &str,
    package: &Package,
    dependency: &Dependency,
) -> Missing {
    let detail = with_versions(&dependency.name, &dependency.locked);
    Missing {
        gap: at.gap(GapReason::ExternalPackage, Some(detail)),
        outside: Some(OutsideTarget {
            ecosystem: package.ecosystem.clone(),
            package: dependency.name.clone(),
            module: Some(stated.clone()),
            name: name.to_owned(),
            versions: dependency.locked.clone(),
        }),
        is_bound: false,
    }
}

/// A package with its versions, as a person reads it.
fn with_versions(package: &str, versions: &[String]) -> String {
    if versions.is_empty() {
        package.to_owned()
    } else {
        format!("{package} {}", versions.join(", "))
    }
}

/// A declaration outside, as a person reads it.
pub(crate) fn name_of(outside: &OutsideTarget) -> String {
    let package = with_versions(&outside.package, &outside.versions);
    format!("{} of {package}", outside.name)
}
