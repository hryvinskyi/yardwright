//! How a name leads from one repository into another: by a package that the one is built from and the
//! other declares.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::answer::Node;
use yw_code_model::evidence::{Confidence, Evidence};
use yw_code_model::facts::{Condition, ModuleRef, NameGround, NamePath, Target, Visibility};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::reader::{
    DeclarationRow, GraphReader, OutsideTarget, ReferenceId, ReferenceRow, Resolution,
};
use yw_code_model::terms::{Origin, Term, TermKind};

use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::modules::share_modules;
use crate::offers::{Offered, Wish};
use crate::packages::{longest_beginning, name_of, own_packages};
use crate::places::relation;
use crate::proof::{conditions_of, confidence, each_once};
use crate::shadows::Side;
use crate::trail::Leads;
use crate::uses::{AT_ONCE, leaves_open};
use crate::view::{Joint, Met, Then, View, place_unknown};
use crate::views::Views;
use crate::wanted::Wanted;

/// Where a reference leads in other repositories.
#[derive(Default)]
pub(crate) struct Abroad {
    pub reached: Vec<Reached>,
    /// Why another repository that has the package may hold what is meant, though it was not found.
    pub lacking: Vec<Gap>,
}

/// A definition of another repository to which a reference leads.
pub(crate) struct Reached {
    pub member: usize,
    pub row: Arc<DeclarationRow>,
    pub confidence: Confidence,
    evidence: Evidence,
    /// Everything that leaves a doubt. Without one the way is proven.
    gaps: Vec<Gap>,
}

/// How a repository is built from a package.
struct Need<'p> {
    /// The entries of its manifests that name it.
    entries: Vec<&'p Dependency>,
    /// The versions that its lock file holds, and that builds saw.
    locked: Vec<String>,
}

impl<R: GraphReader + ?Sized> View<'_, R> {
    /// Whether another repository can name a definition at all.
    pub fn offers(&self, row: &DeclarationRow) -> bool {
        row.declaration.visibility == Visibility::Public
    }

    fn need(&self, reference: &ReferenceRow, outside: &OutsideTarget) -> Option<Need<'_>> {
        let own = own_packages(&self.packages, &reference.file.path);
        let own = own
            .into_iter()
            .filter(|package| package.ecosystem == outside.ecosystem);
        let entries = own.flat_map(|package| &package.dependencies);
        let entries: Vec<&Dependency> = entries
            .filter(|one| one.name == outside.package && one.local.is_none())
            .collect();
        // One package may be there twice under two names, each of another version.
        let path = outside.module.as_ref().and_then(path_of);
        let length = |one: &Dependency| longest_beginning(one, path.as_deref()?);
        let longest = entries.iter().filter_map(|one| length(one)).max();
        let entries: Vec<&Dependency> = entries
            .into_iter()
            .filter(|one| longest.is_none() || length(one) == longest)
            .collect();
        let locked = entries.iter().flat_map(|one| &one.locked);
        let locked: BTreeSet<&String> = locked.chain(&outside.versions).collect();
        (!entries.is_empty()).then(|| Need {
            entries,
            locked: locked.into_iter().cloned().collect(),
        })
    }
}

impl<R: GraphReader + ?Sized> Views<'_, R> {
    /// Where a reference of one repository leads in the others. Nothing but a package leads there:
    /// an equal name says nothing.
    pub fn abroad(
        &self,
        user: usize,
        reference: &ReferenceRow,
        resolution: &Resolution,
    ) -> Result<Abroad, EngineError> {
        let mut abroad = Abroad::default();
        let user = self.member(user);
        for outside in &resolution.outside {
            let holders: Vec<(&View<'_, R>, &Package)> = self
                .all()
                .filter(|view| view.member != user.member)
                .flat_map(|view| view.packages.iter().map(move |package| (view, package)))
                .filter(|(_, package)| {
                    package.name == outside.package && package.ecosystem == outside.ecosystem
                })
                .collect();
            if holders.is_empty() {
                continue;
            }
            let leads = user.engine.question().leads_of(reference)?;
            let stated = stated_as(&leads, outside);
            let meant = stated.unwrap_or(outside);
            let Some(need) = user.need(reference, meant) else {
                continue;
            };
            let mut doubts = doubts_of_the_use(reference, resolution, &leads, stated);
            if holders.len() > 1 {
                let names: BTreeSet<&str> = holders
                    .iter()
                    .map(|(view, _)| view.repository().as_str())
                    .collect();
                let names: Vec<&str> = names.into_iter().collect();
                let detail = format!("{} is in {}", outside.package, names.join(", "));
                let at = Spot::of_reference(reference);
                doubts.push(at.gap(GapReason::SeveralTargets, Some(detail)));
            }
            let path = meant.module.as_ref().and_then(path_of);
            let wish = Wish {
                name: &meant.name,
                module: meant.module.as_ref(),
                // What stands behind the name by which the package is taken in.
                rest: rest_of(path.as_deref().unwrap_or_default(), &need.entries),
                path: path.unwrap_or_default(),
                wanted: Wanted::by(reference.reference.role, &reference.reference.target),
                role: reference.reference.role,
                of: side_of(&reference.reference.target),
                language: &reference.file.language,
            };
            for (view, package) in holders {
                let Some(evidence) = need.evidence(package) else {
                    continue;
                };
                let Offered { found, lacking } = view.offered(package, &wish)?;
                abroad.lacking.extend(view.all_signed(lacking));
                let versions = versions_differ((user, &need), (view, package), reference);
                for (row, own) in found {
                    let mut gaps = doubts.clone();
                    gaps.extend(versions.clone());
                    let mut gaps = user.all_signed(gaps);
                    gaps.extend(view.all_signed(own));
                    let gaps = each_once(gaps);
                    abroad.reached.push(Reached {
                        member: view.member,
                        row,
                        confidence: confidence(gaps.is_empty()),
                        evidence: evidence.clone(),
                        gaps,
                    });
                }
            }
        }
        Ok(abroad)
    }

    /// Everything in one repository that uses a definition of another one, in the order of the
    /// places.
    pub fn each_use_from(
        &self,
        user: &View<'_, R>,
        (view, row): (&View<'_, R>, &Arc<DeclarationRow>),
        then: Then<'_>,
    ) -> Result<(), EngineError> {
        if !view.offers(row) {
            return Ok(());
        }
        let names = view.engine.names_in_use(row)?;
        for reference in user.places_named(names, row)? {
            let resolution = user.engine.target_of(reference.id())?;
            let abroad = self.abroad(user.member, &reference, &resolution)?;
            let is_it = |one: &Reached| one.member == view.member && one.row.id() == row.id();
            let lacking = abroad.lacking.into_iter();
            let open: Vec<Gap> = lacking.filter(|gap| !gap.reason.leads_out()).collect();
            let met = if let Some(reached) = abroad.reached.into_iter().find(is_it) {
                let from = user.user_at(&reference)?;
                let joint = self.joint(reached, user, from, (&reference, true));
                Met::Joint(Box::new(joint))
            } else if leaves_open(&resolution) {
                let gap = place_unknown(&reference, &resolution.gaps);
                Met::Unknown(gap.map(|gap| user.signed(gap)).into_iter().collect())
            } else if open.is_empty() {
                Met::Nothing
            } else {
                Met::Unknown(open)
            };
            then(met)?;
        }
        Ok(())
    }

    /// The link of a use to what it reaches in another repository. It is seen from the use, or from
    /// what is used when `comes_from_other`.
    pub fn joint(
        &self,
        reached: Reached,
        user: &View<'_, R>,
        (from, source): (Node, Option<Arc<DeclarationRow>>),
        (reference, comes_from_other): (&ReferenceRow, bool),
    ) -> Joint {
        let row = reached.row;
        let (other, member) = if comes_from_other {
            (source, user.member)
        } else {
            (Some(Arc::clone(&row)), reached.member)
        };
        Joint {
            from,
            to: self.member(reached.member).node(&row),
            relation: relation(reference.reference.role, &row, reached.confidence),
            confidence: reached.confidence,
            at: reference.reference.site,
            path: reference.file.path.clone(),
            evidence: vec![reached.evidence],
            comes_from_other,
            other,
            member,
            gaps: reached.gaps,
            reference: Some(reference.clone()),
        }
    }
}

impl<R: GraphReader + ?Sized> View<'_, R> {
    /// The references that are written with one of these names, or with another one that imports
    /// here give to it, and that can mean the definition by their kind.
    fn places_named(
        &self,
        names: BTreeSet<String>,
        row: &DeclarationRow,
    ) -> Result<Vec<ReferenceRow>, EngineError> {
        let mut waiting: Vec<String> = names.iter().cloned().collect();
        let mut names = names;
        let mut places: BTreeMap<ReferenceId, ReferenceRow> = BTreeMap::new();
        while let Some(name) = waiting.pop() {
            let question = self.engine.question();
            let mut after = None;
            loop {
                let page = question.lookups.references_named(&name, after, AT_ONCE)?;
                after = page.rows.last().map(ReferenceRow::id);
                let is_last = !page.more || after.is_none();
                let fitting = page.rows.into_iter().filter(|one| {
                    let wanted = Wanted::by(one.reference.role, &one.reference.target);
                    share_modules(&one.file.language, &row.file.language) && wanted.may_mean(row)
                });
                places.extend(fitting.map(|one| (one.id(), one)));
                if is_last {
                    break;
                }
            }
            // A member has no other name than its own.
            if row.declaration.container.is_some() {
                continue;
            }
            for alias in question.lookups.aliases(&name)?.iter() {
                let import = &alias.import;
                if let Some(other) = import.name.as_ref().filter(|_| !import.everything)
                    && names.insert(other.clone())
                {
                    waiting.push(other.clone());
                }
            }
        }
        let mut places: Vec<ReferenceRow> = places.into_values().collect();
        places.sort_by(|one, other| {
            let position = |row: &ReferenceRow| row.reference.site.span.start;
            (&one.file.path, position(one)).cmp(&(&other.file.path, position(other)))
        });
        Ok(places)
    }
}

impl Need<'_> {
    fn evidence(&self, package: &Package) -> Option<Evidence> {
        let entry = self.entries.first()?;
        Some(Evidence::Manifest {
            path: entry.manifest.clone(),
            package: package.name.clone(),
            required: entry.requirement.clone(),
            locked: self.locked.clone(),
            provided: package.version.clone(),
        })
    }
}

/// What the text says of the same declaration of a package. A build knows only its last name, and
/// not in which module it is.
fn stated_as<'l>(leads: &'l Leads, outside: &OutsideTarget) -> Option<&'l OutsideTarget> {
    let mut stated = leads.missing.iter().filter_map(|one| one.outside.as_ref());
    stated.find(|one| {
        let is_last_name = || one.name.rsplit("::").next() == Some(outside.name.as_str());
        one.ecosystem == outside.ecosystem
            && one.package == outside.package
            && (one.name == outside.name || (outside.module.is_none() && is_last_name()))
    })
}

/// The segments of a path by which code names a module of another package.
fn path_of(module: &ModuleRef) -> Option<Vec<String>> {
    match module {
        ModuleRef::Absolute(path) | ModuleRef::Named(path) => Some(path.clone()),
        ModuleRef::Package { name, path } => {
            Some([name].into_iter().chain(path).cloned().collect())
        }
        ModuleRef::Tree(_) | ModuleRef::Root(_) => None,
    }
}

/// What stands in a path behind the name by which the package is taken in.
fn rest_of(path: &[String], need: &[&Dependency]) -> Vec<String> {
    let lengths = need.iter().filter_map(|one| longest_beginning(one, path));
    let rest = lengths.max().and_then(|length| path.get(length..));
    rest.unwrap_or_default().to_vec()
}

/// What a member is taken of; none when the reference names no member.
fn side_of(target: &Target) -> Option<Side> {
    match target {
        Target::Member { receiver, .. } => Some(match receiver.kind {
            TermKind::Class(_) => Side::Class,
            TermKind::Unknown(_)
            | TermKind::Null
            | TermKind::Builtin(_)
            | TermKind::Named { .. }
            | TermKind::Parameter { .. }
            | TermKind::This
            | TermKind::Parent
            | TermKind::Function { .. }
            | TermKind::ResultOf(_)
            | TermKind::ValueOf(_)
            | TermKind::Member { .. }
            | TermKind::Element(_)
            | TermKind::Place { .. }
            | TermKind::Awaited(_)
            | TermKind::Union(_)
            | TermKind::Without { .. }
            | TermKind::Only { .. }
            | TermKind::AsContract { .. } => Side::Object,
        }),
        Target::Path(_) | Target::Dynamic => None,
    }
}

/// Everything on the side of the use that leaves a doubt whether it means the declaration of the
/// package. None is left only where the reference itself names it: of a way through other files
/// nothing is kept once it leads out.
fn doubts_of_the_use(
    reference: &ReferenceRow,
    resolution: &Resolution,
    leads: &Leads,
    stated: Option<&OutsideTarget>,
) -> Vec<Gap> {
    let at = Spot::of_reference(reference);
    let gaps = resolution.gaps.iter();
    let mut doubts: Vec<Gap> = gaps
        .filter(|gap| gap.reason != GapReason::ExternalPackage)
        .cloned()
        .collect();
    let is_only = resolution.targets.is_empty()
        && resolution.outside.len() == 1
        && leads.leads_nowhere()
        && leads.missing.len() == 1;
    let named = stated.map(|stated| names_it(reference, stated));
    let reason = match named {
        Some(Named::Surely) if is_only => None,
        Some(Named::Under(conditions)) if is_only => {
            let conditions: Vec<&str> = conditions.iter().map(Condition::as_str).collect();
            Some((GapReason::Conditional, conditions.join(", ")))
        }
        Some(Named::Surely | Named::Under(_) | Named::NotItself) | None => {
            let outside = stated.or_else(|| resolution.outside.first());
            Some((
                GapReason::NotStated,
                outside.map(name_of).unwrap_or_default(),
            ))
        }
    };
    if doubts.is_empty()
        && let Some((reason, detail)) = reason
    {
        doubts.push(at.gap(reason, Some(detail)));
    }
    doubts
}

/// Whether a reference names a declaration of a package by itself.
enum Named {
    Surely,
    /// Only where these hold, which its place does not stand under.
    Under(Vec<Condition>),
    NotItself,
}

fn names_it(reference: &ReferenceRow, outside: &OutsideTarget) -> Named {
    let by_path = |path: &NamePath, name: &str| {
        let [only] = path.candidates.as_slice() else {
            return Named::NotItself;
        };
        let is_it = only.ground == NameGround::Import
            && Some(&only.module) == outside.module.as_ref()
            && only.name == name;
        if !is_it {
            return Named::NotItself;
        }
        let own = conditions_of(reference);
        let beyond = only.conditions.iter().filter(|one| !own.contains(one));
        let beyond: Vec<Condition> = beyond.cloned().collect();
        if beyond.is_empty() {
            Named::Surely
        } else {
            Named::Under(beyond)
        }
    };
    match &reference.reference.target {
        Target::Path(path) => by_path(path, &outside.name),
        Target::Member { receiver, name } => {
            let holder = outside.name.strip_suffix(name.as_str());
            let holder = holder.and_then(|rest| rest.strip_suffix("::"));
            match (stated_type(receiver), holder) {
                (Some(path), Some(holder)) => by_path(path, holder),
                (Some(_) | None, _) => Named::NotItself,
            }
        }
        Target::Dynamic => Named::NotItself,
    }
}

/// The name of the type that a receiver is stated to have, or to be.
fn stated_type(receiver: &Term) -> Option<&NamePath> {
    if receiver.origin != Origin::Declared {
        return None;
    }
    if let TermKind::Class(of) = &receiver.kind {
        return stated_type(of);
    }
    if let TermKind::Named { path, .. } = &receiver.kind {
        return Some(path);
    }
    None
}

/// Says that the version a repository is built from is not known to be the one that the other holds.
fn versions_differ<R: GraphReader + ?Sized>(
    (user, need): (&View<'_, R>, &Need<'_>),
    (view, package): (&View<'_, R>, &Package),
    reference: &ReferenceRow,
) -> Option<Gap> {
    if let ([locked], Some(provided)) = (need.locked.as_slice(), &package.version)
        && locked == provided
    {
        return None;
    }
    let locked = if need.locked.is_empty() {
        "no version".to_owned()
    } else {
        need.locked.join(", ")
    };
    let provided = package.version.as_deref().unwrap_or("no version");
    let detail = format!(
        "{} locks {locked} of {}, and {} states {provided}",
        user.repository(),
        package.name,
        view.repository(),
    );
    Some(Spot::of_reference(reference).gap(GapReason::VersionUnknown, Some(detail)))
}
