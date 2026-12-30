//! Which modules a name can mean by the source roots and the dependencies of its file's package.

use yw_code_model::facts::{FileModule, ModuleRef};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::{Dependency, Package, SourceRoot};
use yw_code_model::reader::{GraphReader, OutsideTarget, SourceFile};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::trail::Missing;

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
    /// The module that a path from the source root of a file means. Where each file of the root is a
    /// program of its own, only the file itself and the modules it declares are in it.
    pub fn under_own_root(
        &self,
        file: &SourceFile,
        inside: &[String],
    ) -> Result<Vec<FileModule>, EngineError> {
        let packages = self.lookups.packages()?;
        let root = own_packages(&packages, &file.path)
            .into_iter()
            .flat_map(|package| &package.roots)
            .filter(|root| root.directory.holds(&file.path))
            .max_by_key(|root| depth(&root.directory));
        let Some(root) = root else {
            return Ok(Vec::new());
        };
        let counted = below(&root.directory, inside);
        if !root.each_file_alone {
            return Ok(vec![counted]);
        }
        if file.path.directory() != root.directory {
            return Ok(Vec::new());
        }
        let mut modules = vec![joined(&file.module, inside)];
        if let Some(first) = inside.first() {
            let child = below(&root.directory, std::slice::from_ref(first));
            let skeleton = self.lookups.skeleton(file)?;
            let declares_it = skeleton.is_some_and(|skeleton| {
                skeleton.children.iter().any(|one| {
                    matches!((&one.module, &child), (ModuleRef::Tree(one), FileModule::Tree(child)) if one == child)
                })
            });
            if declares_it {
                modules.push(counted);
            }
        }
        Ok(modules)
    }

    /// The modules that a path means when it is counted from a source root of the file's package.
    pub fn under_roots(
        &self,
        file: &SourceFile,
        path: &[String],
    ) -> Result<Vec<FileModule>, EngineError> {
        let packages = self.lookups.packages()?;
        Ok(own_packages(&packages, &file.path)
            .into_iter()
            .flat_map(|package| &package.roots)
            .filter(|root| !root.each_file_alone)
            .filter_map(|root| {
                let inside = path.strip_prefix(root.prefix.as_slice())?;
                Some(below(&root.directory, inside))
            })
            .collect())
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
pub(crate) fn stands_among_tests(packages: &[Package], path: &RelativePath) -> bool {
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
pub(crate) fn package_of<'p>(packages: &'p [Package], file: &RelativePath) -> Option<&'p Package> {
    own_packages(packages, file)
        .into_iter()
        .rev()
        .max_by_key(|package| depth(&package.directory))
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

/// The modules of a package that a path may mean which other packages name it by.
pub(crate) fn modules_in<'p>(
    package: &'p Package,
    path: &'p [String],
    rest: &'p [String],
) -> impl Iterator<Item = FileModule> + 'p {
    let roots = package.roots.iter();
    let roots = roots.filter(|root| !root.each_file_alone && !root.test);
    roots.flat_map(move |root| modules_of(root, path, rest))
}

/// The modules below a source root of a dependency that a path may mean: `rest` is the path behind
/// the name of the dependency, which a manifest may have given.
fn modules_of(root: &SourceRoot, path: &[String], rest: &[String]) -> Vec<FileModule> {
    match path.strip_prefix(root.prefix.as_slice()) {
        Some(inside) if !root.prefix.is_empty() => vec![below(&root.directory, inside)],
        Some(whole) => vec![below(&root.directory, whole), below(&root.directory, rest)],
        None => vec![below(&root.directory, rest)],
    }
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
