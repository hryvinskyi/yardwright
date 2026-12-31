//! Which files a change of a manifest reaches: those that import a package which is needed otherwise,
//! and those whose names or conditions the manifest gives another meaning.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::{Address, Consumer, Link, LinkParts, Node};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, Relation};
use yw_code_model::facts::{
    Candidate, Condition, DeclarationKind, FileFacts, FileModule, Import, ModuleRef, NamePath,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::{GraphReader, ImportRow, SourceFile};

use crate::delta::Delta;
use crate::entering::whole_module;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::fates::{Lost, Names, Unread, may_hide_a_target, needed_by, segments};
use crate::lookups::go_on;
use crate::modules::Followed;
use crate::moved::path_of;
use crate::packages::own_packages;
use crate::proof::each_once;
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
    let unread = Unread::between((before, after), delta);
    let mut of_entries = OfEntries::new();
    for (manifest, change) in &delta.dependencies {
        let (view, other) = if change.before.is_some() {
            (before, after)
        } else {
            (after, before)
        };
        let packages = view.packages.iter();
        for package in packages.filter(|package| package.ecosystem == change.ecosystem) {
            let needed = package.dependencies.iter();
            let needed =
                needed.filter(|one| one.name == change.package && one.manifest == *manifest);
            let is_gone = change.after.is_none();
            for (beginning, needed) in by_beginning(needed) {
                let needed = (beginning.as_str(), needed.as_slice());
                let told = importers((view, other, &unread), (package, needed), is_gone, telling)?;
                if change.before.is_none() {
                    continue;
                }
                for (path, weight) in told {
                    let known = of_entries.entry((path, beginning.clone())).or_default();
                    *known = weight.max(*known);
                }
            }
        }
    }
    let mut restated = Vec::new();
    for old in before.packages.iter() {
        if !delta.configuration.contains(&old.manifest) {
            continue;
        }
        let is_it = |new: &&Package| is_at_one_place(new, old);
        let new = after.packages.iter().find(is_it);
        let manifest = new.map_or(&old.manifest, |new| &new.manifest);
        let lookups = &after.engine.question().lookups;
        let hidden = lookups.hiding_gaps(Some(manifest))?;
        // Without a manifest there is no package, and who needed it says so in its own.
        if new.is_some() || !hidden.is_empty() {
            restated.push(Restated { old, new, hidden });
        }
    }
    let mut told = BTreeSet::new();
    // What the own manifest of a file says of a name stands before what that of another package does.
    for by in [Named::Itself, Named::ByOthers] {
        for one in &restated {
            let packages = (one, by, restated.as_slice());
            let told = (&of_entries, &mut told);
            renamed((before, after, &unread), packages, told, telling)?;
        }
    }
    telling.finish();
    Ok(())
}

/// The files of the old state that the change of an entry of a manifest was told for, each with the
/// first part of the names that rest on the entry, and with how much was said of them.
type OfEntries = BTreeMap<(RelativePath, String), u8>;

/// The entries of a manifest for one package, by how the names begin with which code imports it. An
/// import begins with one of them, so that the entries behind it are all that it rests on.
fn by_beginning<'p>(
    needed: impl Iterator<Item = &'p Dependency>,
) -> BTreeMap<&'p String, Vec<&'p Dependency>> {
    let mut all: BTreeMap<&String, Vec<&Dependency>> = BTreeMap::new();
    for one in needed {
        let first = one.imported_as.iter().filter_map(|own| own.first());
        let mut beginnings: BTreeSet<&String> = first.collect();
        if beginnings.is_empty() {
            beginnings.insert(&one.name);
        }
        for beginning in beginnings {
            all.entry(beginning).or_default().push(one);
        }
    }
    all
}

/// Several entries for one package as one that says what all of them say; none for no entry.
fn joined(needed: &[&Dependency]) -> Option<Dependency> {
    let (first, rest) = needed.split_first()?;
    let mut requirements: Vec<&str> = Vec::new();
    let mut all = Dependency::clone(first);
    for one in needed {
        if let Some(requirement) = one.requirement.as_deref()
            && !requirements.contains(&requirement)
        {
            requirements.push(requirement);
        }
    }
    for one in rest {
        for version in &one.locked {
            if !all.locked.contains(version) {
                all.locked.push(version.clone());
            }
        }
    }
    all.requirement = (!requirements.is_empty()).then(|| requirements.join(", "));
    Some(all)
}

/// Tells each import in a package that leads to another one that it is built from: those that begin
/// with a name that entries of its manifest give to the other one. Gives the files with how much was
/// said of each import.
fn importers<R: GraphReader + ?Sized>(
    (view, other, unread): (&View<'_, R>, &View<'_, R>, &Unread<'_, '_, R>),
    (package, (beginning, entries)): (&Package, (&str, &[&Dependency])),
    is_gone: bool,
    telling: &mut Telling<'_>,
) -> Result<Vec<(RelativePath, u8)>, EngineError> {
    let mut told = Vec::new();
    let Some(needed) = joined(entries) else {
        return Ok(told);
    };
    let to = node_of(view, &needed);
    let provided = entries
        .iter()
        .find_map(|one| version_of(view, package, one));
    // A manifest that was not read whole may name the package all the same.
    let lookups = &other.engine.question().lookups;
    let hidden = lookups.hiding_gaps(Some(&needed.manifest))?;
    go_on(view.engine.budget())?;
    let page = view.engine.reader().imports_from(beginning, usize::MAX)?;
    let named_at = |row: &ImportRow| (row.file.id, row.import.site, row.import.name.clone());
    let whole = page.rows.iter().filter(|row| row.import.everything);
    let whole: BTreeSet<_> = whole.map(named_at).collect();
    for row in page.rows {
        // One name can stand for a whole module and for the one thing that the module consists of.
        let is_told_as_whole = !row.import.everything && whole.contains(&named_at(&row));
        if is_told_as_whole || !is_in(view, package, &row.file.path) {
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
            let mut local = entries.iter().filter_map(|one| one.local.as_ref());
            local.any(|local| local.holds(path))
        };
        let leads_there = leads.missing.iter().any(is_outside)
            || leads.found.iter().any(|lead| is_there(&lead.row.file.path))
            || files_meant(view, (&row.import.path, row.import.everything), &at)?
                .iter()
                .any(is_there);
        if !leads_there {
            continue;
        }
        let is_sure = leads.missing.iter().all(is_outside)
            && leads.found.iter().all(|lead| is_there(&lead.row.file.path));
        let gaps = leads.missing.into_iter().filter(|one| !is_outside(one));
        let end = if is_gone {
            match lookups.file(&row.file.path)? {
                Some(now) => {
                    let named = (&row.import.path, row.import.everything);
                    let end = end_of(other, &row.file, named, at.site)?;
                    let new = Spot {
                        file: Arc::clone(&now.file),
                        site: at.site,
                    };
                    let spots = (at.clone(), new);
                    unless_unread(end, (view, unread, &hidden), named, spots)?
                }
                None => End::Somewhere,
            }
        } else {
            End::Somewhere
        };
        told.push((row.file.path.clone(), end.weight()));
        tell_one(
            view,
            &at,
            Use {
                to: &to,
                broken: end.is_nowhere(),
                is_sure,
                evidence: Evidence::Manifest {
                    path: needed.manifest.clone(),
                    package: needed.name.clone(),
                    required: needed.requirement.clone(),
                    locked: needed.locked.clone(),
                    provided: provided.clone(),
                },
                gaps: gaps.map(|one| one.gap).chain(end.gaps()).collect(),
            },
            telling,
        )?;
    }
    Ok(told)
}

/// A package whose manifest changed.
struct Restated<'p> {
    old: &'p Package,
    /// The same one in the new state; none when its manifest cannot be read there.
    new: Option<&'p Package>,
    /// Why the new manifest may say more than is known of it.
    hidden: Vec<Gap>,
}

impl Restated<'_> {
    /// Whether it is this package that gives a name in a file of another one, whose manifest changed too,
    /// its new meaning. The other one has then the same entry for it, or one that takes this package under
    /// its new name.
    fn leads_elsewhere(&self, path: &NamePath, (was, is): (&[&Package], &[&Package])) -> bool {
        let has_another_name = self.new.is_some_and(|new| new.name != self.old.name);
        // Where a package itself says what a name means, its entries for others say nothing of it.
        let is_own = has_a_root_for(was, path) || has_a_root_for(is, path);
        let follows = has_another_name && is.iter().any(|user| leads_from(user, self.old));
        !is_own && leads_into(was, path, self.old) && (follows || leads_into(is, path, self.old))
    }
}

/// Whose files are looked through for names to which a manifest gives a meaning.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    /// Those of the package itself.
    Itself,
    /// Those of the packages of the repository that are built from it.
    ByOthers,
}

/// Tells each file in which a name means another module by the new manifest of a package, and those
/// of the package in which something stands under a part that is switched on otherwise. A name of which
/// the change of an entry says as much is left out, and so are the places that were told already.
fn renamed<R: GraphReader + ?Sized>(
    (before, after, unread): (&View<'_, R>, &View<'_, R>, &Unread<'_, '_, R>),
    (package, by, restated): (&Restated<'_>, Named, &[Restated<'_>]),
    (of_entries, told): (&OfEntries, &mut BTreeSet<(RelativePath, Site)>),
    telling: &mut Telling<'_>,
) -> Result<(), EngineError> {
    let Restated { old, new, hidden } = package;
    let lookups = &after.engine.question().lookups;
    let is_user = |one: &Package| leads_from(one, old);
    if by == Named::ByOthers && !before.packages.iter().any(is_user) {
        return Ok(());
    }
    let features = match (new, by) {
        (Some(new), Named::Itself) => switched_otherwise(old, new),
        (None, _) | (_, Named::ByOthers) => BTreeSet::new(),
    };
    let to = node_of_itself(before, old);
    for row in before.engine.question().lookups.files()? {
        let own = own_packages(&before.packages, &row.file.path);
        let is_own = own.contains(old);
        let is_looked_at = match by {
            Named::Itself => is_own,
            Named::ByOthers => !is_own && own.iter().any(|one| is_user(one)),
        };
        if !is_looked_at {
            continue;
        }
        go_on(before.engine.budget())?;
        let Some(now) = lookups.file(&row.file.path)? else {
            continue;
        };
        let Some(facts) = before.engine.question().lookups.facts(&row.file)? else {
            continue;
        };
        let own_now = own_packages(&after.packages, &row.file.path);
        let mut reached =
            switched_in(&row.file, &facts, &features).map(|site| (site, End::Somewhere));
        let named_at = |one: &Import| (one.site, one.name.clone());
        let whole = facts.imports.iter().filter(|one| one.everything);
        let whole: BTreeSet<_> = whole.map(named_at).collect();
        let imports = facts.imports.iter();
        // Where one name stands for the whole module too, the module need not have the one thing.
        let imports = imports.filter(|one| one.everything || !whole.contains(&named_at(one)));
        let imports = imports.map(|one| (&one.path, one.site, one.everything));
        let used = facts.references.iter();
        let used = used.filter_map(|one| Some((path_of(one)?, one.site, false)));
        for (path, site, is_whole) in imports.chain(used) {
            let is_of_it = match by {
                Named::Itself => !restated.iter().any(|other| {
                    !is_at_one_place(other.old, old)
                        && other.leads_elsewhere(path, (&own, &own_now))
                }),
                Named::ByOthers => leads_into(&own, path, old),
            };
            if !is_of_it {
                continue;
            }
            let spot = |file: &Arc<SourceFile>| Spot {
                file: Arc::clone(file),
                site,
            };
            let (at, at_now) = (spot(&row.file), spot(&now.file));
            let meant = modules_meant(before, (path, is_whole), &at)?;
            if meant == modules_meant(after, (path, is_whole), &at_now)? {
                continue;
            }
            let end = end_after((before, after), (&row.file, (path, is_whole), site))?;
            let named = (path, is_whole);
            let end = unless_unread(end, (before, unread, hidden), named, (at, at_now))?;
            let mut said = path.beginnings().filter_map(|beginning| {
                of_entries.get(&(row.file.path.clone(), beginning.to_owned()))
            });
            if said.any(|known| *known >= end.weight()) {
                continue;
            }
            // One place is told of a file, and one that leads nowhere says the most.
            if reached
                .as_ref()
                .is_none_or(|(_, known)| end.weight() > known.weight())
            {
                reached = Some((site, end));
            }
            if matches!(reached, Some((_, End::Nowhere))) {
                break;
            }
        }
        let Some((site, end)) = reached else {
            continue;
        };
        if !told.insert((row.file.path.clone(), site)) {
            continue;
        }
        let at = Spot {
            file: Arc::clone(&row.file),
            site,
        };
        tell_one(
            before,
            &at,
            Use {
                to: &to,
                broken: end.is_nowhere(),
                is_sure: true,
                evidence: Evidence::Manifest {
                    path: old.manifest.clone(),
                    package: old.name.clone(),
                    required: None,
                    locked: Vec::new(),
                    provided: old.version.clone(),
                },
                gaps: end.gaps(),
            },
            telling,
        )?;
    }
    Ok(())
}

/// Whether two packages of one ecosystem have the same directory, as one does in both states.
fn is_at_one_place(one: &Package, other: &Package) -> bool {
    one.ecosystem == other.ecosystem && one.directory == other.directory
}

/// Whether a package takes another one from its directory in the repository.
fn leads_from(user: &Package, package: &Package) -> bool {
    let mut needed = user.dependencies.iter();
    user.ecosystem == package.ecosystem
        && needed.any(|one| one.local.as_ref() == Some(&package.directory))
}

/// Whether a manifest of some packages says itself in which directory a name of their files is looked for.
fn has_a_root_for(own: &[&Package], path: &NamePath) -> bool {
    let mut roots = own.iter().flat_map(|package| &package.roots);
    roots.any(|root| {
        let mut candidates = path.candidates.iter();
        let begins = |candidate: &Candidate| {
            segments(&candidate.module, &candidate.name).starts_with(&root.prefix)
        };
        !root.prefix.is_empty() && candidates.any(begins)
    })
}

/// Whether a name in a file of some packages begins with the one by which they take another one.
fn leads_into(own: &[&Package], path: &NamePath, package: &Package) -> bool {
    path.candidates.iter().any(|candidate| {
        let needed = match candidate.module {
            ModuleRef::Absolute(_) | ModuleRef::Named(_) | ModuleRef::Package { .. } => {
                needed_by(own, &segments(&candidate.module, &candidate.name))
            }
            ModuleRef::Tree(_) | ModuleRef::Root(_) => None,
        };
        needed.is_some_and(|(of, one)| {
            of.ecosystem == package.ecosystem && one.local.as_ref() == Some(&package.directory)
        })
    })
}

/// The first place of a file that stands under one of these parts of its package.
fn switched_in(file: &SourceFile, facts: &FileFacts, features: &BTreeSet<String>) -> Option<Site> {
    let is_switched = |conditions: &[Condition]| {
        let mut texts = conditions.iter().map(Condition::as_str);
        texts.any(|text| features.iter().any(|feature| text.contains(feature)))
    };
    if is_switched(&file.conditions) {
        return Some(start());
    }
    let own = facts.declarations.iter();
    let own = own.map(|one| (&one.conditions, one.site));
    let own = own.chain(facts.imports.iter().map(|one| (&one.conditions, one.site)));
    let mut all = own.chain(
        facts
            .references
            .iter()
            .map(|one| (&one.conditions, one.site)),
    );
    if let Some((_, site)) = all.find(|(conditions, _)| is_switched(conditions)) {
        return Some(site);
    }
    let mut children = facts.children.iter();
    let is_one = children.any(|child| is_switched(&child.conditions));
    is_one.then(start)
}

/// Where a name in a file of the old state leads in the new one, when it led somewhere. One that takes
/// in a whole module needs nothing but the module.
fn end_after<R: GraphReader + ?Sized>(
    (before, after): (&View<'_, R>, &View<'_, R>),
    (file, named, site): (&SourceFile, (&NamePath, bool), Site),
) -> Result<End, EngineError> {
    let was = end_of(before, file, named, site)?;
    if matches!(was, End::Nowhere | End::Open(_)) {
        return Ok(End::Somewhere);
    }
    let is = end_of(after, file, named, site)?;
    Ok(match (was, is) {
        // The module is there, and what the name led to is not in it.
        (End::Named, End::Module(open)) if !named.1 => End::nowhere_unless(open),
        (_, is) => is,
    })
}

/// An end where a name leads nowhere, unless something was not read that stands on its way, or that may
/// hold now what it led to in the repository. `hidden` is why the manifest that changed was not read
/// whole.
fn unless_unread<R: GraphReader + ?Sized>(
    end: End,
    (before, unread, hidden): (&View<'_, R>, &Unread<'_, '_, R>, &[Gap]),
    (path, is_whole): (&NamePath, bool),
    (old, new): (Spot, Spot),
) -> Result<End, EngineError> {
    if !end.is_nowhere() {
        return Ok(end);
    }
    let mut gaps = hidden.to_vec();
    if !files_meant(before, (path, is_whole), &old)?.is_empty() {
        gaps.extend(unread.changed.may_hold(&Lost::by_path(path, &old.file))?);
    }
    let names = (Names::of_path(old, path), Names::of_path(new, path));
    gaps.extend(unread.on_the_way(&names.0, &names.1)?);
    Ok(End::nowhere_unless(each_once(gaps)))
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

/// The modules that a name may be looked for in, or those that it means itself when it stands for a
/// whole one.
fn modules_meant<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    (path, is_whole): (&NamePath, bool),
    at: &Spot,
) -> Result<Vec<FileModule>, EngineError> {
    let question = view.engine.question();
    let mut modules = Vec::new();
    for candidate in &path.candidates {
        modules.extend(if is_whole {
            question.modules_meant(&whole_module(candidate), at)?
        } else {
            question.modules_meant(&candidate.module, at)?
        });
    }
    Ok(modules)
}

fn files_meant<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    path: (&NamePath, bool),
    at: &Spot,
) -> Result<Vec<RelativePath>, EngineError> {
    let mut files = Vec::new();
    for module in modules_meant(view, path, at)? {
        let found = view.engine.question().files_with(&module, at)?;
        files.extend(found.into_iter().map(|file| file.path.clone()));
    }
    Ok(files)
}

/// Where a name in a file leads in a state.
enum End {
    /// Out of the repository, or the name does not stand there any more.
    Somewhere,
    /// To a definition, or to a module that has the name.
    Named,
    /// To files, and nothing in them has the name, unless for one of these reasons.
    Module(Vec<Gap>),
    Nowhere,
    /// To nothing that is known, and for these reasons there may be something all the same.
    Open(Vec<Gap>),
}

impl End {
    const fn is_nowhere(&self) -> bool {
        match self {
            Self::Nowhere => true,
            Self::Somewhere | Self::Named | Self::Module(_) | Self::Open(_) => false,
        }
    }

    /// How much it says of the place, the most when the name leads nowhere.
    const fn weight(&self) -> u8 {
        match self {
            Self::Somewhere | Self::Named | Self::Module(_) => 0,
            Self::Open(_) => 1,
            Self::Nowhere => 2,
        }
    }

    fn nowhere_unless(open: Vec<Gap>) -> Self {
        if open.is_empty() {
            Self::Nowhere
        } else {
            Self::Open(open)
        }
    }

    fn gaps(self) -> Vec<Gap> {
        match self {
            Self::Open(gaps) => gaps,
            Self::Somewhere | Self::Named | Self::Module(_) | Self::Nowhere => Vec::new(),
        }
    }
}

fn end_of<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    file: &SourceFile,
    (path, is_whole): (&NamePath, bool),
    site: Site,
) -> Result<End, EngineError> {
    let question = view.engine.question();
    let Some(row) = question.lookups.file(&file.path)? else {
        return Ok(End::Somewhere);
    };
    let Some(facts) = question.lookups.facts(&row.file)? else {
        return Ok(End::Somewhere);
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
        return Ok(End::Somewhere);
    };
    let at = Spot {
        file: Arc::clone(&row.file),
        site: *site,
    };
    let Leads {
        found,
        missing,
        modules,
    } = question.lead(path, &at, Wanted::Anything)?;
    if !found.is_empty() || !modules.is_empty() {
        return Ok(End::Named);
    }
    if missing.iter().any(|one| one.outside.is_some()) {
        return Ok(End::Somewhere);
    }
    // A package that no manifest names is none that the name can lead into.
    let is_open =
        |gap: &Gap| gap.reason != GapReason::ExternalPackage && may_hide_a_target(gap.reason);
    let gaps = missing.into_iter().map(|one| one.gap);
    let open: Vec<Gap> = gaps.filter(is_open).collect();
    Ok(if files_meant(view, (path, is_whole), &at)?.is_empty() {
        End::nowhere_unless(open)
    } else {
        End::Module(open)
    })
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
