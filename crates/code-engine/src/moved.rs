//! Whether what a build said of one state of the code still holds in another one.
//!
//! What a name leads to rests on more than its own file: a third one says which type the receiver
//! has, and need not name either end. So a change counts for every place that may be built from it,
//! and only a change that nothing outside a function can see counts for none.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use yw_code_model::digest::Digest;
use yw_code_model::facts::{
    Condition, Declaration, DeclarationKind, FileFacts, Import, ModuleRef, NamePath, Reference,
    ReferenceRole, SupertypeRole, Target, Visibility,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::{FileRow, GraphReader, SourceFile};
use yw_code_model::terms::TermKind;

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::explore::Unlimited;
use crate::lookups::Lookups;
use crate::modules::share_modules;
use crate::over_base::Unheld;
use crate::packages::own_packages;

/// The changes between two states that can lead a name elsewhere.
pub(crate) struct Shift {
    /// Whether they are of the whole repository.
    is_everywhere: bool,
    /// The files that say something else to others. The language of one that nobody read is not
    /// known.
    files: Vec<(RelativePath, Option<Language>)>,
    packages: Arc<[Package]>,
    /// The packages that each one is built from, itself among them.
    parts: RefCell<BTreeMap<usize, Arc<BTreeSet<usize>>>>,
}

impl Shift {
    /// Compares two states.
    pub fn between<R: GraphReader + ?Sized>(
        base: &R,
        now: &R,
        unheld: &Unheld,
    ) -> Result<Self, EngineError> {
        let (base, now) = (
            Lookups::new(base, &Unlimited, Rc::default()),
            Lookups::new(now, &Unlimited, Rc::default()),
        );
        let packages = now.packages()?;
        let is_everywhere = unheld.manifests || unplaced(&base.packages()?) != unplaced(&packages);
        let mut files: Vec<_> = unheld
            .files
            .iter()
            .map(|path| (path.clone(), None))
            .collect();
        if !is_everywhere {
            files.extend(counting(&base, &now)?);
        }
        Ok(Self {
            is_everywhere,
            files,
            packages,
            parts: RefCell::default(),
        })
    }

    /// Whether nothing that counts lies in what a file is built from.
    pub fn leaves<R: GraphReader + ?Sized>(
        &self,
        (base, now): (&R, &R),
        file: &SourceFile,
    ) -> Result<bool, EngineError> {
        if self.is_everywhere {
            return Ok(false);
        }
        let near = self.files.iter().filter(|(_, language)| {
            language.as_ref().is_none_or(|other| {
                *other == Language::text() || share_modules(&file.language, other)
            })
        });
        let near: Vec<BTreeSet<usize>> = near.map(|(path, _)| self.packages_of(path)).collect();
        if near.is_empty() {
            return Ok(true);
        }
        let own = self.packages_of(&file.path);
        // Without packages nothing tells one part of a repository from another.
        if own.is_empty() || near.iter().any(BTreeSet::is_empty) {
            return Ok(false);
        }
        let meets = |parts: &BTreeSet<usize>| near.iter().any(|one| !one.is_disjoint(parts));
        for package in own {
            // The manifests are read first, since the code of all of them takes longer.
            if meets(&self.stated_parts(package)) || meets(&*self.parts(base, now, package)?) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn packages_of(&self, path: &RelativePath) -> BTreeSet<usize> {
        let own = own_packages(&self.packages, path);
        let is_own = |one: &Package| own.iter().any(|own| std::ptr::eq(*own, one));
        let all = self.packages.iter().enumerate();
        all.filter(|(_, one)| is_own(one))
            .map(|(at, _)| at)
            .collect()
    }

    /// The packages of the repository that a manifest names.
    fn named_by(&self, package: usize) -> BTreeSet<usize> {
        let Some(of) = self.packages.get(package) else {
            return BTreeSet::new();
        };
        let all = self.packages.iter().enumerate();
        all.filter(|(_, one)| {
            one.ecosystem == of.ecosystem
                && of
                    .dependencies
                    .iter()
                    .any(|needed| needed.local.as_ref() == Some(&one.directory))
        })
        .map(|(at, _)| at)
        .collect()
    }

    fn stated_parts(&self, package: usize) -> BTreeSet<usize> {
        let mut parts = BTreeSet::new();
        let mut waiting = vec![package];
        while let Some(package) = waiting.pop() {
            if parts.insert(package) {
                waiting.extend(self.named_by(package));
            }
        }
        parts
    }

    /// Everything that a package is built from, by the manifests and by what the code imports.
    fn parts<R: GraphReader + ?Sized>(
        &self,
        base: &R,
        now: &R,
        package: usize,
    ) -> Result<Arc<BTreeSet<usize>>, EngineError> {
        if let Some(known) = self.parts.borrow().get(&package) {
            return Ok(Arc::clone(known));
        }
        let states = [
            Evaluation::new(base, &Unlimited, Rc::default()),
            Evaluation::new(now, &Unlimited, Rc::default()),
        ];
        let files = [states[0].lookups.files()?, states[1].lookups.files()?];
        let mut parts = BTreeSet::new();
        let mut waiting = vec![package];
        while let Some(package) = waiting.pop() {
            if !parts.insert(package) {
                continue;
            }
            waiting.extend(self.named_by(package));
            for (state, files) in states.iter().zip(&files) {
                let mut own = files.iter();
                own.try_for_each(|row| {
                    if self.packages_of(&row.file.path).contains(&package) {
                        waiting.extend(self.led_to(state, &row.file)?);
                    }
                    Ok::<_, EngineError>(())
                })?;
            }
        }
        let parts = Arc::new(parts);
        self.parts.borrow_mut().insert(package, Arc::clone(&parts));
        Ok(parts)
    }

    /// The packages that the names in a file lead to.
    fn led_to<R: GraphReader + ?Sized>(
        &self,
        state: &Evaluation<'_, R>,
        file: &Arc<SourceFile>,
    ) -> Result<BTreeSet<usize>, EngineError> {
        let mut led = BTreeSet::new();
        let Some(facts) = state.lookups.facts(file)? else {
            return Ok(led);
        };
        let at = Spot {
            file: Arc::clone(file),
            site: Site {
                span: Span::default(),
                place: Place { line: 1, column: 1 },
            },
        };
        let paths = || {
            let used = facts.references.iter().filter_map(path_of);
            facts.imports.iter().map(|import| &import.path).chain(used)
        };
        // An import may name a package that no manifest does, where all of them stand side by side.
        let begins: BTreeSet<&str> = paths().flat_map(NamePath::beginnings).collect();
        let all = self.packages.iter().enumerate();
        let named = all.filter(|(_, one)| begins.contains(one.name.as_str()));
        led.extend(named.map(|(at, _)| at));

        let candidates = paths().flat_map(|path| &path.candidates);
        let mut meant: BTreeSet<&ModuleRef> = candidates.map(|one| &one.module).collect();
        meant.extend(facts.children.iter().map(|child| &child.module));
        for module in meant {
            for module in state.modules_meant(module, &at)? {
                for file in state.files_with(&module, &at)? {
                    led.extend(self.packages_of(&file.path));
                }
            }
        }
        Ok(led)
    }
}

pub(crate) const fn path_of(reference: &Reference) -> Option<&NamePath> {
    match &reference.target {
        Target::Path(path) => Some(path),
        Target::Member { .. } | Target::Dynamic => None,
    }
}

/// Packages without the places at which the manifests name others.
fn unplaced(packages: &[Package]) -> Vec<Package> {
    let unplaced = |package: &Package| Package {
        dependencies: package
            .dependencies
            .iter()
            .map(|one| Dependency {
                site: None,
                ..one.clone()
            })
            .collect(),
        ..package.clone()
    };
    packages.iter().map(unplaced).collect()
}

/// The files that are new, gone or say something else to others.
fn counting<R: GraphReader + ?Sized>(
    base: &Lookups<'_, R>,
    now: &Lookups<'_, R>,
) -> Result<Vec<(RelativePath, Option<Language>)>, EngineError> {
    let told = |file: &SourceFile| (file.path.clone(), Some(file.language.clone()));
    let before = base.files()?.into_iter();
    let mut before: BTreeMap<RelativePath, FileRow> =
        before.map(|row| (row.file.path.clone(), row)).collect();
    let mut counting = Vec::new();
    for row in now.files()? {
        let Some(old) = before.remove(&row.file.path) else {
            counting.push(told(&row.file));
            continue;
        };
        if old.file.content == row.file.content && old.facts == row.facts {
            continue;
        }
        let says_the_same = match (base.facts(&old.file)?, now.facts(&row.file)?) {
            (Some(old), Some(new)) => says_the_same(&old, &new),
            _ => false,
        };
        if !says_the_same {
            counting.push(told(&row.file));
        }
    }
    counting.extend(before.into_values().map(|row| told(&row.file)));
    Ok(counting)
}

/// Whether two texts of a file say the same to every other file.
fn says_the_same(old: &FileFacts, new: &FileFacts) -> bool {
    is_read_through(old)
        && is_read_through(new)
        && old.language == new.language
        && old.module == new.module
        && old.children == new.children
        && imports(old) == imports(new)
        && declared(old) == declared(new)
        && run_at_once(old) == run_at_once(new)
}

/// Whether all that a file declares is known. A macro outside every function may declare anything,
/// and of a file in no known language only the words are.
fn is_read_through(facts: &FileFacts) -> bool {
    let is_open = facts.gaps.iter().any(|gap| match gap.reason {
        GapReason::GrammarError
        | GapReason::UnknownLanguage
        | GapReason::FileTooLarge
        | GapReason::TooManyFacts
        | GapReason::DynamicRegistration => true,
        GapReason::TermTooLarge
        | GapReason::MacroCall
        | GapReason::DynamicName
        | GapReason::UnknownReceiver
        | GapReason::UnresolvedName
        | GapReason::MemberNotHere
        | GapReason::NotStated
        | GapReason::Conditional
        | GapReason::ExternalPackage
        | GapReason::SeveralTargets
        | GapReason::TypeCycle
        | GapReason::ConflictingEvidence
        | GapReason::NoSemanticIndex
        | GapReason::AdapterMissing
        | GapReason::AdapterFailed
        | GapReason::AdapterSilent
        | GapReason::VersionUnknown
        | GapReason::BaseMoved
        | GapReason::NoSnapshot
        | GapReason::TextUnavailable
        | GapReason::Restricted
        | GapReason::OperationsUnread
        | GapReason::NamesUnread
        | GapReason::Other => false,
    });
    let declares_by_macro = || {
        let mut macros = facts.references.iter();
        macros.any(|one| one.role == ReferenceRole::Macro && is_run_at_once(facts, one))
    };
    facts.language != Language::text() && !is_open && !declares_by_macro()
}

/// Whether something stands outside everything that is read as one value or run as one function.
fn is_run_at_once(facts: &FileFacts, reference: &Reference) -> bool {
    let holder = reference.source.and_then(|id| facts.declaration(id));
    holder.is_none_or(|holder| !has_a_value(holder.kind))
}

/// Whether a declaration of this kind is a value or gives one. The others are the sum of what they
/// hold, and that is declared by itself.
const fn has_a_value(kind: DeclarationKind) -> bool {
    match kind {
        DeclarationKind::Function
        | DeclarationKind::Method
        | DeclarationKind::Field
        | DeclarationKind::Constant
        | DeclarationKind::Variant
        | DeclarationKind::Alias
        | DeclarationKind::Other => true,
        DeclarationKind::Type
        | DeclarationKind::Interface
        | DeclarationKind::Trait
        | DeclarationKind::Enum
        | DeclarationKind::Module
        | DeclarationKind::Implementation => false,
    }
}

/// An import without its place.
type Imported<'f> = (Option<&'f str>, bool, &'f NamePath, bool, &'f [Condition]);

fn imports(facts: &FileFacts) -> Vec<Imported<'_>> {
    let mut told = Vec::new();
    for import in &facts.imports {
        let Import {
            name,
            exported,
            path,
            everything,
            conditions,
            site: _,
        } = import;
        told.push((
            name.as_deref(),
            *exported,
            path,
            *everything,
            conditions.as_slice(),
        ));
    }
    told
}

/// The names that a file uses outside every function.
fn run_at_once(facts: &FileFacts) -> Vec<(ReferenceRole, &str, Option<&NamePath>)> {
    let used = facts.references.iter();
    used.filter(|one| is_run_at_once(facts, one))
        .map(|one| (one.role, one.name.as_str(), path_of(one)))
        .collect()
}

/// What others can see of a declaration. The signature holds the types, those that were found and
/// those that a comment states too.
#[derive(PartialEq, Eq)]
struct Seen<'f> {
    qualified: Option<String>,
    kind: DeclarationKind,
    visibility: Visibility,
    generics: &'f [String],
    /// Whether it is a test, may be replaced, stands for something else later, or is of the type.
    marks: [bool; 4],
    conditions: &'f [Condition],
    signature: Digest,
    /// What it holds, where only that says of which type it is.
    body: Option<Digest>,
    supertypes: Vec<(SupertypeRole, &'f NamePath)>,
    target: Option<&'f NamePath>,
    contract: Option<&'f NamePath>,
}

fn declared(facts: &FileFacts) -> Vec<Seen<'_>> {
    let mut seen = Vec::new();
    for one in &facts.declarations {
        let above = one.supertypes.iter();
        seen.push(Seen {
            qualified: facts.qualified(one.id),
            kind: one.kind,
            visibility: one.visibility,
            generics: &one.generics,
            marks: [one.test, one.replaceable, one.rebound, one.on_type],
            conditions: &one.conditions,
            signature: one.signature,
            body: is_told_by_its_body(one).then_some(one.body),
            supertypes: above.map(|above| (above.role, &above.path)).collect(),
            target: one.target.as_ref(),
            contract: one.contract.as_ref(),
        });
    }
    seen
}

fn is_told_by_its_body(declaration: &Declaration) -> bool {
    let mut waiting = vec![&declaration.result];
    let mut is_known = true;
    while let Some(term) = waiting.pop() {
        is_known &= !matches!(term.kind, TermKind::Unknown(_));
        waiting.extend(term.parts());
    }
    has_a_value(declaration.kind) && !is_known
}
