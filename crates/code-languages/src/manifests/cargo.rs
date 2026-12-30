//! Packages of Cargo.
//!
//! Every manifest of the repository that has a package is read, whether or not a workspace lists it,
//! since its code stands in the repository all the same.

mod dependencies;
mod lock;
mod manifest;
mod roots;

use std::collections::BTreeMap;

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::Package;

use super::{ManifestFiles, ManifestReader, ManifestReport};
use dependencies::dependencies;
use lock::LockFiles;
use manifest::{Manifest, child, resolved};
use roots::roots;

const MANIFEST: &str = "Cargo.toml";
const LOCK: &str = "Cargo.lock";

/// Reads `Cargo.toml` and `Cargo.lock`.
pub(crate) struct CargoReader;

/// Everything that the files of a repository say to one package.
struct Repository<'f> {
    files: &'f ManifestFiles,
    manifests: BTreeMap<Directory, Manifest<'f>>,
    locks: LockFiles,
}

impl ManifestReader for CargoReader {
    fn ecosystem(&self) -> Ecosystem {
        Ecosystem::cargo()
    }

    fn reads(&self, file_name: &str) -> bool {
        matches!(file_name, MANIFEST | LOCK)
    }

    fn packages(&self, files: &ManifestFiles) -> ManifestReport {
        let mut gaps = Vec::new();
        let mut manifests = BTreeMap::new();
        for (path, bytes) in files.named(MANIFEST) {
            match Manifest::read(path, bytes) {
                Ok(manifest) => {
                    manifests.insert(path.directory(), manifest);
                }
                Err(gap) => gaps.push(gap),
            }
        }
        let repository = Repository {
            files,
            manifests,
            locks: LockFiles::read(files, &mut gaps),
        };
        let mut packages = Vec::new();
        for (directory, manifest) in &repository.manifests {
            repository.tell_missing_members(directory, manifest, &mut gaps);
            packages.extend(repository.package(directory, manifest, &mut gaps));
        }
        gaps.sort_by(|one, other| (&one.path, one.site).cmp(&(&other.path, other.site)));
        ManifestReport { packages, gaps }
    }
}

impl<'f> Repository<'f> {
    fn package(
        &self,
        directory: &Directory,
        manifest: &Manifest<'f>,
        gaps: &mut Vec<Gap>,
    ) -> Option<Package> {
        let own = manifest.root().table("package")?;
        let Some(name) = own.text("name") else {
            let at = own.get("name").map_or(own.span(), |name| name.span());
            let detail = "the package has no name";
            gaps.push(manifest.gap(GapReason::GrammarError, Some(at), detail));
            return None;
        };
        let workspace = self.workspace(directory, manifest);
        let version = match own.get("version") {
            Some(version) if version.is_inherited() => {
                let inherited = workspace
                    .and_then(|(_, above)| above.root().table("workspace"))
                    .and_then(|above| above.table("package"))
                    .and_then(|above| above.text("version"));
                if inherited.is_none() {
                    let at = Some(version.key_span());
                    gaps.push(manifest.gap(GapReason::VersionUnknown, at, "version"));
                }
                inherited
            }
            Some(_) | None => own.text("version"),
        };
        let locked = workspace.map_or(directory, |(above, _)| above);
        Some(Package {
            name: name.to_owned(),
            version: version.map(str::to_owned),
            ecosystem: Ecosystem::cargo(),
            directory: directory.clone(),
            manifest: manifest.path().clone(),
            roots: roots(self.files, directory, manifest, gaps),
            dependencies: dependencies(self, directory, manifest, workspace, locked, gaps),
        })
    }

    /// The workspace that a package is of, with its directory; none when it is of none.
    fn workspace(
        &self,
        directory: &Directory,
        manifest: &Manifest<'f>,
    ) -> Option<(&Directory, &Manifest<'f>)> {
        let named = manifest.root().table("package")?.text("workspace");
        if let Some(named) = named {
            return self.workspace_in(&resolved(directory, named)?);
        }
        self.workspace_in(directory).or_else(|| {
            above(directory)
                .filter_map(|above| self.workspace_in(&above))
                .find(|(above, own)| !leaves_out(above, own, directory))
        })
    }

    fn workspace_in(&self, directory: &Directory) -> Option<(&Directory, &Manifest<'f>)> {
        let found = self.manifests.get_key_value(directory);
        found.filter(|(_, own)| own.root().table("workspace").is_some())
    }

    /// States the members that a workspace names and that are not there. A pattern may find nothing.
    fn tell_missing_members(
        &self,
        directory: &Directory,
        manifest: &Manifest<'f>,
        gaps: &mut Vec<Gap>,
    ) {
        let Some(own) = manifest.root().table("workspace") else {
            return;
        };
        for (member, at) in own.texts("members") {
            if is_pattern(member) {
                continue;
            }
            let there = resolved(directory, member)
                .and_then(|own| child(&own, MANIFEST))
                .is_some_and(|path| self.files.has_file(&path));
            if !there {
                gaps.push(manifest.gap(GapReason::UnresolvedName, Some(at), member));
            }
        }
    }
}

/// Whether a workspace says that a package below it is none of its members.
fn leaves_out(workspace: &Directory, manifest: &Manifest<'_>, package: &Directory) -> bool {
    let Some(own) = manifest.root().table("workspace") else {
        return false;
    };
    let names = |list| {
        own.texts(list)
            .into_iter()
            .filter_map(|(text, _)| resolved(workspace, text))
            .any(|named| is_within(package, &named))
    };
    names("exclude") && !names("members")
}

fn is_pattern(member: &str) -> bool {
    member.contains(['*', '?', '['])
}

/// Whether a directory is another one or stands below it.
fn is_within(directory: &Directory, above: &Directory) -> bool {
    directory == above || directory.path().is_some_and(|path| above.holds(path))
}

/// The directories around one, the nearest first.
fn above(directory: &Directory) -> impl Iterator<Item = Directory> {
    std::iter::successors(directory.path().map(RelativePath::directory), |above| {
        above.path().map(RelativePath::directory)
    })
}
