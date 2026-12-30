//! Which files a change of a manifest reaches: those that import a package which is needed otherwise,
//! and those whose names or conditions the manifest gives another meaning.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::answer::{Address, Consumer, Link, LinkParts, Node};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, Relation};
use yw_code_model::facts::{Condition, DeclarationKind, FileModule, NamePath};
use yw_code_model::gaps::Gap;
use yw_code_model::names::RelativePath;
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::{GraphReader, SourceFile};

use crate::delta::Delta;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::lookups::go_on;
use crate::modules::Followed;
use crate::moved::path_of;
use crate::packages::own_packages;
use crate::telling::{Piece, Telling, Told};
use crate::trail::{Leads, Missing};
use crate::view::View;
use crate::wanted::Wanted;

/// Tells the files that a change of a manifest reaches.
pub(crate) fn tell<R: GraphReader + ?Sized>(
    (before, after): (&View<'_, R>, &View<'_, R>),
    delta: &Delta,
    telling: &mut Telling<'_>,
) -> Result<(), EngineError> {
    for (manifest, change) in &delta.dependencies {
        let (view, other) = if change.before.is_some() {
            (before, after)
        } else {
            (after, before)
        };
        let packages = view.packages.iter();
        for package in packages.filter(|package| package.ecosystem == change.ecosystem) {
            let needed = package.dependencies.iter();
            for needed in
                needed.filter(|one| one.name == change.package && one.manifest == *manifest)
            {
                let is_gone = change.after.is_none();
                importers((view, other), (package, needed), is_gone, telling)?;
            }
        }
    }
    for manifest in &delta.configuration {
        let packages = before.packages.iter();
        for old in packages.filter(|package| package.manifest == *manifest) {
            let is_it =
                |new: &&Package| new.ecosystem == old.ecosystem && new.directory == old.directory;
            if let Some(new) = after.packages.iter().find(is_it) {
                renamed((before, after), (old, new), telling)?;
            }
        }
    }
    telling.finish();
    Ok(())
}

/// Tells each import in a package that leads to another one that it is built from.
fn importers<R: GraphReader + ?Sized>(
    (view, other): (&View<'_, R>, &View<'_, R>),
    (package, needed): (&Package, &Dependency),
    is_gone: bool,
    telling: &mut Telling<'_>,
) -> Result<(), EngineError> {
    let first = needed.imported_as.iter().filter_map(|own| own.first());
    let mut beginnings: BTreeSet<&String> = first.collect();
    if beginnings.is_empty() {
        beginnings.insert(&needed.name);
    }
    let to = node_of(view, needed);
    for beginning in beginnings {
        go_on(view.engine.budget())?;
        let page = view.engine.reader().imports_from(beginning, usize::MAX)?;
        for row in page.rows {
            if !is_in(view, package, &row.file.path) {
                continue;
            }
            let at = Spot {
                file: Arc::clone(&row.file),
                site: row.import.site,
            };
            let question = view.engine.question();
            let leads = if row.import.everything {
                question.whole(&row.import, &at, &mut Followed::default())?
            } else {
                question.lead(&row.import.path, &at, Wanted::Anything)?
            };
            let is_outside = |one: &Missing| {
                one.outside.as_ref().is_some_and(|outside| {
                    outside.package == needed.name && outside.ecosystem == package.ecosystem
                })
            };
            let is_there = |path: &RelativePath| {
                let local = needed.local.as_ref();
                local.is_some_and(|local| local.holds(path))
            };
            let leads_there = leads.missing.iter().any(is_outside)
                || leads.found.iter().any(|lead| is_there(&lead.row.file.path))
                || files_meant(view, &row.import.path, &at)?
                    .iter()
                    .any(is_there);
            if !leads_there {
                continue;
            }
            let is_sure = leads.missing.iter().all(is_outside)
                && leads.found.iter().all(|lead| is_there(&lead.row.file.path));
            let gaps = leads.missing.into_iter().filter(|one| !is_outside(one));
            let broken = is_gone && leads_nowhere(other, &row.file, &row.import.path, at.site)?;
            tell_one(
                view,
                &at,
                Use {
                    to: &to,
                    broken,
                    is_sure,
                    evidence: Evidence::Manifest {
                        path: needed.manifest.clone(),
                        package: needed.name.clone(),
                        required: needed.requirement.clone(),
                        locked: needed.locked.clone(),
                        provided: version_of(view, package, needed),
                    },
                    gaps: gaps.map(|one| one.gap).collect(),
                },
                telling,
            )?;
        }
    }
    Ok(())
}

/// Tells each file of a package in which a name means another module by its new manifest, or in
/// which something stands under a part that is switched on otherwise.
fn renamed<R: GraphReader + ?Sized>(
    (before, after): (&View<'_, R>, &View<'_, R>),
    (old, new): (&Package, &Package),
    telling: &mut Telling<'_>,
) -> Result<(), EngineError> {
    let features = switched_otherwise(old, new);
    let to = node_of_itself(before, old);
    for row in before.engine.question().lookups.files()? {
        if !is_in(before, old, &row.file.path) {
            continue;
        }
        go_on(before.engine.budget())?;
        let Some(now) = after.engine.question().lookups.file(&row.file.path)? else {
            continue;
        };
        let Some(facts) = before.engine.question().lookups.facts(&row.file)? else {
            continue;
        };
        let is_switched = |conditions: &[Condition]| {
            let mut texts = conditions.iter().map(Condition::as_str);
            texts.any(|text| features.iter().any(|feature| text.contains(feature)))
        };
        let imports = facts.imports.iter();
        let used = facts.references.iter();
        let switched = is_switched(&row.file.conditions)
            .then(start)
            .or_else(|| {
                let own = facts.declarations.iter();
                let own = own.map(|one| (&one.conditions, one.site));
                let own = own.chain(imports.clone().map(|one| (&one.conditions, one.site)));
                let mut all = own.chain(used.clone().map(|one| (&one.conditions, one.site)));
                all.find(|(conditions, _)| is_switched(conditions))
                    .map(|(_, site)| site)
            })
            .or_else(|| {
                let mut children = facts.children.iter();
                let is_one = children.any(|child| is_switched(&child.conditions));
                is_one.then(start)
            });
        let mut reached = switched.map(|site| (site, None));
        if reached.is_none() {
            let paths = imports.map(|one| (&one.path, one.site));
            let paths = paths.chain(used.filter_map(|one| Some((path_of(one)?, one.site))));
            for (path, site) in paths {
                let spot = |file: &Arc<SourceFile>| Spot {
                    file: Arc::clone(file),
                    site,
                };
                let meant = (
                    modules_meant(before, path, &spot(&row.file))?,
                    modules_meant(after, path, &spot(&now.file))?,
                );
                if meant.0 != meant.1 {
                    reached = Some((site, Some(path)));
                    break;
                }
            }
        }
        let Some((site, path)) = reached else {
            continue;
        };
        let broken = match path {
            Some(path) => {
                !leads_nowhere(before, &row.file, path, site)?
                    && leads_nowhere(after, &row.file, path, site)?
            }
            None => false,
        };
        let at = Spot {
            file: Arc::clone(&row.file),
            site,
        };
        tell_one(
            before,
            &at,
            Use {
                to: &to,
                broken,
                is_sure: true,
                evidence: Evidence::Manifest {
                    path: old.manifest.clone(),
                    package: old.name.clone(),
                    required: None,
                    locked: Vec::new(),
                    provided: old.version.clone(),
                },
                gaps: Vec::new(),
            },
            telling,
        )?;
    }
    Ok(())
}

/// A place that rests on what a manifest says.
struct Use<'n> {
    to: &'n Node,
    broken: bool,
    is_sure: bool,
    evidence: Evidence,
    gaps: Vec<Gap>,
}

fn tell_one<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    at: &Spot,
    one: Use<'_>,
    telling: &mut Telling<'_>,
) -> Result<(), EngineError> {
    let from = view.top_of(&at.file)?;
    let link = Link::new(LinkParts {
        from: from.key.clone(),
        to: one.to.key.clone(),
        relation: Relation::DependsOn,
        confidence: if one.is_sure {
            Confidence::Proven
        } else {
            Confidence::Possible
        },
        at: at.site,
        path: at.file.path.clone(),
        evidence: vec![one.evidence],
        distance: 1,
    });
    telling.tell(Piece {
        what: Told::Link(Box::new(Consumer {
            side: view.side,
            broken: one.broken,
            link,
        })),
        nodes: vec![from, one.to.clone()],
        gaps: view.all_signed(one.gaps),
    })
}

fn is_in<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    package: &Package,
    path: &RelativePath,
) -> bool {
    let own = own_packages(&view.packages, path);
    own.into_iter().any(|own| own == package)
}

/// The modules that a name may be looked for in.
fn modules_meant<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    path: &NamePath,
    at: &Spot,
) -> Result<Vec<FileModule>, EngineError> {
    let mut modules = Vec::new();
    for candidate in &path.candidates {
        modules.extend(
            view.engine
                .question()
                .modules_meant(&candidate.module, at)?,
        );
    }
    Ok(modules)
}

fn files_meant<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    path: &NamePath,
    at: &Spot,
) -> Result<Vec<RelativePath>, EngineError> {
    let mut files = Vec::new();
    for module in modules_meant(view, path, at)? {
        let found = view.engine.question().files_with(&module, at)?;
        files.extend(found.into_iter().map(|file| file.path.clone()));
    }
    Ok(files)
}

/// Whether a name in a file leads to nothing that is known in a state, and stands there all the
/// same.
fn leads_nowhere<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    file: &SourceFile,
    path: &NamePath,
    site: Site,
) -> Result<bool, EngineError> {
    let question = view.engine.question();
    let Some(row) = question.lookups.file(&file.path)? else {
        return Ok(false);
    };
    let Some(facts) = question.lookups.facts(&row.file)? else {
        return Ok(false);
    };
    let imports = facts.imports.iter().map(|one| (&one.path, one.site));
    let used = facts.references.iter();
    let used = used.filter_map(|one| Some((path_of(one)?, one.site)));
    // The place may have moved in the file, and then the one that is written the same is it.
    let mut same: Vec<_> = imports
        .chain(used)
        .filter(|(one, _)| *one == path)
        .collect();
    same.sort_by_key(|(_, own)| (*own != site, *own));
    let Some((path, site)) = same.first() else {
        return Ok(false);
    };
    let at = Spot {
        file: Arc::clone(&row.file),
        site: *site,
    };
    let Leads { found, missing, .. } = question.lead(path, &at, Wanted::Anything)?;
    Ok(found.is_empty()
        && missing.iter().all(|one| one.outside.is_none())
        && files_meant(view, path, &at)?.is_empty())
}

/// How conditions name the parts of a package that are switched on by other means than before, or
/// that switch on something else.
fn switched_otherwise(old: &Package, new: &Package) -> BTreeSet<String> {
    let names: BTreeSet<&String> = old.features.keys().chain(new.features.keys()).collect();
    let mut switched = BTreeSet::new();
    for name in names {
        let (before, after) = (old.features.get(name), new.features.get(name));
        if before == after {
            continue;
        }
        switched.insert(name);
        let on = |all: Option<&'_ Vec<String>>| -> BTreeSet<String> {
            all.into_iter().flatten().cloned().collect()
        };
        let (before, after) = (on(before), on(after));
        let other = before.symmetric_difference(&after);
        let known = other.filter_map(|one| {
            let known = old.features.get_key_value(one);
            known.or_else(|| new.features.get_key_value(one))
        });
        switched.extend(known.map(|(name, _)| name));
    }
    switched
        .into_iter()
        .map(|name| {
            Condition::of(&format!("feature = \"{name}\""))
                .as_str()
                .to_owned()
        })
        .collect()
}

/// The version that a package of the repository states which another one is built from.
fn version_of<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    package: &Package,
    needed: &Dependency,
) -> Option<String> {
    let local = needed.local.as_ref()?;
    let is_it = |one: &&Package| one.directory == *local && one.ecosystem == package.ecosystem;
    view.packages.iter().find(is_it)?.version.clone()
}

fn start() -> Site {
    Site {
        span: Span::default(),
        place: Place { line: 1, column: 1 },
    }
}

/// A package as the manifest names it that needs it.
fn node_of<R: GraphReader + ?Sized>(view: &View<'_, R>, needed: &Dependency) -> Node {
    let stated = format!("{:?} {:?}", needed.requirement, needed.locked);
    let site = needed.site.unwrap_or_else(start);
    node_at(view, (&needed.manifest, site), &needed.name, &stated)
}

/// A package as its own manifest names it.
fn node_of_itself<R: GraphReader + ?Sized>(view: &View<'_, R>, package: &Package) -> Node {
    let mut node = node_at(view, (&package.manifest, start()), &package.name, "");
    node.package = Some(package.name.clone());
    node
}

/// The graph holds no text of a manifest. So its digest is the one of no text, and nothing is taken
/// for what stands there.
fn node_at<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    (manifest, site): (&RelativePath, Site),
    name: &str,
    stated: &str,
) -> Node {
    let address = Address {
        repository: view.repository().clone(),
        path: manifest.clone(),
        module: FileModule::Tree(Vec::new()),
        qualified: name.to_owned(),
        site,
        extent: site.span,
        digest: Digest::of(&[]),
    };
    Node {
        key: address.key(),
        address,
        kind: DeclarationKind::Module,
        test: false,
        conditions: Vec::new(),
        signature: Digest::of(stated.as_bytes()),
        body: Digest::of(&[]),
        package: None,
    }
}
