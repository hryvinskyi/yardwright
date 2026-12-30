//! What stands between a use and what it leads to, and was not read or not understood.
//!
//! A use leads nowhere for sure only when every file and every manifest was read through which its
//! name could still lead. So the names are followed that the use goes by: those by which it came to
//! its target in the old state, and those by which it is led on in the new one. At each of them the
//! new state is asked for the manifests that give the name its meaning, and for a file that is the
//! module which it means and was not read.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::facts::{
    Declaration, FileFacts, FileModule, LocalId, ModuleRef, NamePath, Target,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Directory, Language, RelativePath};
use yw_code_model::packages::{Dependency, Package, SourceRoot};
use yw_code_model::reader::{GapScope, GraphReader, ReferenceRow, SourceFile};
use yw_code_model::terms::{Call, Callee, Term, TermKind};

use super::may_hide_a_target;
use crate::entering::whole_module;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::lookups::go_on;
use crate::modules::{ITSELF, offers_by_code, share_modules};
use crate::packages::{joined, longest_beginning, modules_in, own_packages};
use crate::view::View;

/// The stems that a file has which is the module of its directory.
const ENTRIES: [&str; 5] = ["index", "mod", "lib", "main", "__init__"];

/// How the files are called that give names to modules and declare no package.
const GIVES_ALIASES: [&str; 2] = ["tsconfig", "jsconfig"];

/// The names by which a place leads to something.
pub(crate) struct Names {
    at: Spot,
    paths: Vec<NamePath>,
    /// The members that are taken on the way.
    members: BTreeSet<String>,
    /// The definition in whose own type a member is looked for.
    own: Option<LocalId>,
}

impl Names {
    pub fn of_path(at: Spot, path: &NamePath) -> Self {
        Self {
            at,
            paths: vec![path.clone()],
            members: BTreeSet::new(),
            own: None,
        }
    }

    pub fn of_reference(row: &ReferenceRow) -> Self {
        let mut names = Self {
            at: Spot::of_reference(row),
            paths: Vec::new(),
            members: BTreeSet::new(),
            own: None,
        };
        match &row.reference.target {
            Target::Path(path) => names.paths.push(path.clone()),
            Target::Member { receiver, name } => {
                let stated = Stated::by(receiver);
                names.paths.extend(stated.paths.into_iter().cloned());
                names.members.extend(stated.members.into_iter().cloned());
                names.members.insert(name.clone());
                names.own = row.reference.source.filter(|_| stated.is_own);
            }
            Target::Dynamic => {}
        }
        names
    }
}

/// The names that a type is stated by.
#[derive(Default)]
struct Stated<'t> {
    paths: Vec<&'t NamePath>,
    members: Vec<&'t String>,
    /// Whether it is made of the type that the place stands in.
    is_own: bool,
}

impl<'t> Stated<'t> {
    fn by(term: &'t Term) -> Self {
        let mut stated = Self::default();
        let mut waiting = vec![term];
        while let Some(term) = waiting.pop() {
            match &term.kind {
                TermKind::Named { path, .. }
                | TermKind::ValueOf(path)
                | TermKind::ResultOf(Call {
                    callee: Callee::Path(path),
                    ..
                }) => stated.paths.push(path),
                TermKind::Member { name, .. }
                | TermKind::ResultOf(Call {
                    callee: Callee::Member { name, .. },
                    ..
                }) => stated.members.push(name),
                TermKind::Parameter { bounds, .. } => stated.paths.extend(bounds),
                TermKind::This | TermKind::Parent => stated.is_own = true,
                TermKind::Unknown(_)
                | TermKind::Null
                | TermKind::Builtin(_)
                | TermKind::Class(_)
                | TermKind::Function { .. }
                | TermKind::Element(_)
                | TermKind::Place { .. }
                | TermKind::Awaited(_)
                | TermKind::Union(_)
                | TermKind::Without { .. }
                | TermKind::Only { .. }
                | TermKind::AsContract { .. } => {}
            }
            waiting.extend(term.parts());
        }
        stated
    }
}

/// Where the file would stand that holds what a name means.
enum Held {
    /// It is this module.
    Module(Vec<String>),
    /// It stands in the directory of a namespace, whatever its own name is.
    InDirectory(Vec<String>),
    /// Nothing says in which file a namespace is declared.
    Anywhere,
}

/// A name that is looked for in a module from a place.
type Sought = (Spot, ModuleRef, String);

/// The names of one state that lie between a place and what it leads to.
struct Way<'w, 'v, R: GraphReader + ?Sized> {
    view: &'w View<'v, R>,
    members: BTreeSet<String>,
    waiting: Vec<Sought>,
    /// Every name that was met, with the file that it stands in.
    met: Vec<(Arc<SourceFile>, ModuleRef, String)>,
    seen: BTreeSet<(RelativePath, ModuleRef, String)>,
    /// The names that were looked for in each file.
    taken: BTreeSet<(RelativePath, String)>,
    /// Where files would stand that were looked for, and the file that asked for each.
    held: Vec<(Arc<SourceFile>, Held)>,
}

impl<'w, 'v, R: GraphReader + ?Sized> Way<'w, 'v, R> {
    fn new(view: &'w View<'v, R>, members: &BTreeSet<String>) -> Self {
        Self {
            view,
            members: members.clone(),
            waiting: Vec::new(),
            met: Vec::new(),
            seen: BTreeSet::new(),
            taken: BTreeSet::new(),
            held: Vec::new(),
        }
    }

    /// The way of names that stand in a file of the state.
    fn of(view: &'w View<'v, R>, names: &Names) -> Result<Self, EngineError> {
        let mut way = Self::new(view, &names.members);
        for path in &names.paths {
            way.go_by(&names.at, path);
        }
        if let Some(own) = names.own
            && let Some(facts) = view.engine.question().lookups.facts(&names.at.file)?
        {
            let is_it = |id: LocalId| move |one: &&Declaration| one.id == id;
            let mut around = facts.declarations.iter().find(is_it(own));
            while let Some(declaration) = around {
                way.take(&names.at.file, &facts, &declaration.name, &names.at.file);
                let above = declaration.container;
                around = above.and_then(|id| facts.declarations.iter().find(is_it(id)));
            }
        }
        way.go()?;
        Ok(way)
    }

    fn go_by(&mut self, at: &Spot, path: &NamePath) {
        for candidate in &path.candidates {
            self.waiting
                .push((at.clone(), candidate.module.clone(), candidate.name.clone()));
        }
    }

    fn go(&mut self) -> Result<(), EngineError> {
        while let Some((at, module, name)) = self.waiting.pop() {
            go_on(self.view.engine.budget())?;
            let key = (at.file.path.clone(), module.clone(), name.clone());
            if !self.seen.insert(key) {
                continue;
            }
            self.met
                .push((Arc::clone(&at.file), module.clone(), name.clone()));
            let question = self.view.engine.question();
            let mut modules = question.modules_meant(&module, &at)?;
            match &module {
                ModuleRef::Named(path) => {
                    modules.extend(question.under_roots(&at.file, path)?);
                    if !is_placed(&self.view.packages, &at.file.path, path) {
                        self.held.push((Arc::clone(&at.file), Held::Anywhere));
                    }
                }
                // The name is that of a whole package.
                ModuleRef::Absolute(path) if path.is_empty() && name != ITSELF => {
                    let whole = ModuleRef::Absolute(vec![name.clone()]);
                    self.waiting.push((at.clone(), whole, ITSELF.to_owned()));
                }
                ModuleRef::Absolute(_)
                | ModuleRef::Tree(_)
                | ModuleRef::Root(_)
                | ModuleRef::Package { .. } => {}
            }
            let is_namespace = matches!(module, ModuleRef::Named(_));
            self.enter(&at, (&modules, is_namespace), &name)?;
        }
        Ok(())
    }

    /// Looks for a name in modules, and for the modules themselves.
    fn enter(
        &mut self,
        at: &Spot,
        (modules, is_namespace): (&[FileModule], bool),
        name: &str,
    ) -> Result<(), EngineError> {
        let question = self.view.engine.question();
        for module in modules {
            for file in question.files_with(module, at)? {
                if let Some(facts) = question.lookups.facts(&file)? {
                    self.take(&file, &facts, name, &at.file);
                }
            }
            // The name can be that of a module inside this one.
            if name != ITSELF
                && let FileModule::Tree(inner) = joined(module, &[name.to_owned()])
            {
                self.held.push((Arc::clone(&at.file), Held::Module(inner)));
            }
            if let FileModule::Tree(path) = module {
                let path = path.clone();
                let held = if is_namespace {
                    Held::InDirectory(path)
                } else {
                    Held::Module(path)
                };
                self.held.push((Arc::clone(&at.file), held));
            }
        }
        Ok(())
    }

    /// Goes on by what a file says of a name: from where it takes the name, and by which names it
    /// states the type that the name has or stands under.
    fn take(&mut self, file: &Arc<SourceFile>, facts: &FileFacts, name: &str, by: &SourceFile) {
        if name == ITSELF || !self.taken.insert((file.path.clone(), name.to_owned())) {
            return;
        }
        for import in &facts.imports {
            let is_kept =
                !import.exported && offers_by_code(&file.language) && file.path != by.path;
            let sought = match import.name.as_deref() {
                Some(own) if own == name => ITSELF,
                None if import.everything => name,
                Some(_) | None => continue,
            };
            if is_kept {
                continue;
            }
            let at = Spot {
                file: Arc::clone(file),
                site: import.site,
            };
            if !import.everything {
                self.go_by(&at, &import.path);
                continue;
            }
            for candidate in &import.path.candidates {
                let whole = whole_module(candidate);
                self.waiting.push((at.clone(), whole, sought.to_owned()));
            }
        }
        for declaration in &facts.declarations {
            let is_it = declaration.name == name;
            if !is_it && !self.members.contains(&declaration.name) {
                continue;
            }
            let at = Spot {
                file: Arc::clone(file),
                site: declaration.site,
            };
            for above in declaration.supertypes.iter().filter(|_| is_it) {
                self.go_by(&at, &above.path);
            }
            let stated = Stated::by(&declaration.result);
            for path in stated.paths {
                self.go_by(&at, path);
            }
            self.members.extend(stated.members.into_iter().cloned());
        }
    }
}

/// The two states between which it is asked what was not read in the new one.
pub(crate) struct Unread<'u, 'v, R: GraphReader + ?Sized> {
    before: &'u View<'v, R>,
    after: &'u View<'v, R>,
    /// The gaps of the files that the new state knows of and did not read.
    files: OnceCell<Vec<(RelativePath, Gap)>>,
    /// The languages of the files that were read, by the ending of their names.
    languages: OnceCell<BTreeMap<String, BTreeSet<Language>>>,
}

impl<'u, 'v, R: GraphReader + ?Sized> Unread<'u, 'v, R> {
    pub const fn between(before: &'u View<'v, R>, after: &'u View<'v, R>) -> Self {
        Self {
            before,
            after,
            files: OnceCell::new(),
            languages: OnceCell::new(),
        }
    }

    /// What was not read on the way of a use, by the names that it goes by in the two states.
    pub fn on_the_way(&self, old: &Names, new: &Names) -> Result<Vec<Gap>, EngineError> {
        let mut gaps = BTreeSet::new();
        let was = Way::of(self.before, old)?;
        self.of_manifests(self.before, &was, &mut gaps)?;
        let is = Way::of(self.after, new)?;
        self.of_manifests(self.after, &is, &mut gaps)?;
        self.of_files(&is, &mut gaps)?;
        Ok(gaps.into_iter().collect())
    }

    /// The same for a use by another repository of a package that the old state has. The entries are
    /// those by which the other one is built from it.
    pub fn in_package(
        &self,
        old: &Package,
        entries: &[&Dependency],
        names: &Names,
    ) -> Result<Vec<Gap>, EngineError> {
        let mut gaps = BTreeSet::new();
        self.of_package(old, &mut gaps)?;
        let now = self.same(old).next().unwrap_or(old);
        let mut way = Way::new(self.after, &names.members);
        for candidate in names.paths.iter().flat_map(|path| &path.candidates) {
            let (path, is_namespace) = match &candidate.module {
                ModuleRef::Absolute(path) => (path.clone(), false),
                ModuleRef::Named(path) => (path.clone(), true),
                ModuleRef::Package { name, path } => {
                    (std::iter::once(name).chain(path).cloned().collect(), false)
                }
                // These stay in the other repository.
                ModuleRef::Tree(_) | ModuleRef::Root(_) => continue,
            };
            let whole = [candidate.name.clone()];
            let begins = if path.is_empty() { &whole } else { &*path };
            let lengths = entries
                .iter()
                .filter_map(|one| longest_beginning(one, begins));
            let Some(length) = lengths.max() else {
                continue;
            };
            let rest = path.get(length..).unwrap_or_default();
            let modules = modules_in(now, &path, rest);
            way.enter(&names.at, (&modules, is_namespace), &candidate.name)?;
        }
        way.go()?;
        self.of_manifests(self.after, &way, &mut gaps)?;
        self.of_files(&way, &mut gaps)?;
        Ok(gaps.into_iter().collect())
    }

    /// The packages of the new state that a package of one of the two is.
    fn same<'p>(&'p self, package: &'p Package) -> impl Iterator<Item = &'p Package> {
        let all = self.after.packages.iter();
        all.filter(move |one| one.name == package.name && one.ecosystem == package.ecosystem)
    }

    /// What is not known of the names that a package gives to others.
    fn of_package(&self, package: &Package, gaps: &mut BTreeSet<Gap>) -> Result<(), EngineError> {
        // One that cannot be read declares no package, and stands where the package was.
        self.of_offers(&package.manifest, gaps)?;
        for now in self.same(package) {
            self.of_offers(&now.manifest, gaps)?;
        }
        Ok(())
    }

    /// What is not understood of a manifest, but for what it says of the packages that it needs.
    fn of_offers(
        &self,
        manifest: &RelativePath,
        gaps: &mut BTreeSet<Gap>,
    ) -> Result<(), EngineError> {
        let scope = GapScope::File(manifest.clone());
        let mut own = self.after.engine.reader().gaps(scope, usize::MAX)?;
        own.retain(|gap| may_hide_a_target(gap.reason) && gap.reason != GapReason::VersionUnknown);
        gaps.extend(own);
        Ok(())
    }

    /// Why a manifest was not read, or not whole.
    fn of_reading(
        &self,
        manifest: &RelativePath,
        gaps: &mut BTreeSet<Gap>,
    ) -> Result<(), EngineError> {
        let lookups = &self.after.engine.question().lookups;
        gaps.extend(lookups.hiding_gaps(Some(manifest))?);
        Ok(())
    }

    /// What is not known of the manifests that say what the names of a way mean, as a state has them.
    fn of_manifests(
        &self,
        state: &View<'_, R>,
        way: &Way<'_, '_, R>,
        gaps: &mut BTreeSet<Gap>,
    ) -> Result<(), EngineError> {
        for (file, module, name) in &way.met {
            // The others are found by the place of the file, or by what the files say themselves.
            if let ModuleRef::Absolute(_) | ModuleRef::Package { .. } = module {
                self.of_name(state, (file, &segments(module, name)), gaps)?;
            }
        }
        Ok(())
    }

    fn of_name(
        &self,
        state: &View<'_, R>,
        (file, segments): (&SourceFile, &[String]),
        gaps: &mut BTreeSet<Gap>,
    ) -> Result<(), EngineError> {
        let own = own_packages(&state.packages, &file.path);
        let roots = || own.iter().flat_map(|package| &package.roots);
        let begins_with =
            |root: &SourceRoot| !root.prefix.is_empty() && segments.starts_with(&root.prefix);
        let itself = own.iter().copied().find(|package| {
            let mut offered = package.roots.iter().filter(|root| !root.reach.own_only);
            offered.any(begins_with)
        });
        let needed = needed_by(&own, segments).filter(|_| itself.is_none());
        if let Some(itself) = itself {
            self.of_package(itself, gaps)?;
        }
        if let Some((package, needed)) = needed {
            // Whether it is needed still, and from where, is said by whoever needs it.
            self.of_reading(&package.manifest, gaps)?;
            self.of_reading(&needed.manifest, gaps)?;
            if let Some(local) = &needed.local {
                let mut all = state.packages.iter();
                let led = all.find(|one| is_at(one, local, package));
                if let Some(led) = led {
                    self.of_package(led, gaps)?;
                } else if let Some(manifest) = in_directory(local, package.manifest.file_name()) {
                    self.of_offers(&manifest, gaps)?;
                }
            }
        }
        let is_package = itself.is_some() || needed.is_some();
        let mut aliases = roots().filter(|root| root.reach.own_only);
        let is_alias =
            aliases.any(|root| begins_with(root) || (root.prefix.is_empty() && !is_package));
        if !is_package && !is_alias {
            // No manifest says anything of the name, and one that was not read may.
            for package in own_packages(&self.before.packages, &file.path) {
                self.of_reading(&package.manifest, gaps)?;
            }
        }
        if (is_alias || !is_package) && offers_by_code(&file.language) {
            self.of_aliases(&file.path, gaps)?;
        }
        Ok(())
    }

    /// What is not known of the files that give names to the modules around a file and declare no
    /// package themselves.
    fn of_aliases(&self, file: &RelativePath, gaps: &mut BTreeSet<Gap>) -> Result<(), EngineError> {
        let listed = self
            .after
            .engine
            .reader()
            .gaps(GapScope::Listed, usize::MAX)?;
        gaps.extend(listed.into_iter().filter(|gap| {
            let is_around = |path: &&RelativePath| path.directory().holds(file);
            gap.path.as_ref().filter(is_around).is_some_and(|path| {
                let mut packages = self.after.packages.iter();
                let is_entry = gap.reason == GapReason::NamesUnread
                    && packages.all(|package| package.manifest != *path);
                is_entry || (may_hide_a_target(gap.reason) && gives_aliases(path))
            })
        }));
        Ok(())
    }

    /// The files that were not read and may be what a way looks for.
    fn of_files(&self, way: &Way<'_, '_, R>, gaps: &mut BTreeSet<Gap>) -> Result<(), EngineError> {
        for (path, gap) in self.unread_files()? {
            for (by, held) in &way.held {
                if may_be(path, held, by) && !self.is_foreign(path, by)? {
                    gaps.insert(gap.clone());
                    break;
                }
            }
        }
        Ok(())
    }

    fn unread_files(&self) -> Result<&[(RelativePath, Gap)], EngineError> {
        if let Some(known) = self.files.get() {
            return Ok(known);
        }
        let lookups = &self.after.engine.question().lookups;
        let mut unread = Vec::new();
        for gap in self
            .after
            .engine
            .reader()
            .gaps(GapScope::Listed, usize::MAX)?
        {
            if let Some(path) = gap.path.clone().filter(|_| hides_a_file(gap.reason))
                && lookups.file(&path)?.is_none()
            {
                unread.push((path, gap));
            }
        }
        Ok(self.files.get_or_init(|| unread))
    }

    /// Whether the files with such an ending are of a language whose modules the file cannot name.
    fn is_foreign(&self, path: &RelativePath, by: &SourceFile) -> Result<bool, EngineError> {
        let languages = self.languages()?;
        let known = ending(path).and_then(|own| languages.get(own));
        Ok(known.is_some_and(|known| {
            let mut known = known.iter();
            known.all(|one| !share_modules(one, &by.language))
        }))
    }

    fn languages(&self) -> Result<&BTreeMap<String, BTreeSet<Language>>, EngineError> {
        if let Some(known) = self.languages.get() {
            return Ok(known);
        }
        let mut languages: BTreeMap<String, BTreeSet<Language>> = BTreeMap::new();
        for row in self.after.engine.question().lookups.files()? {
            if let Some(own) = ending(&row.file.path) {
                let known = languages.entry(own.to_owned()).or_default();
                known.insert(row.file.language.clone());
            }
        }
        Ok(self.languages.get_or_init(|| languages))
    }
}

/// A name with the module that it is looked for in, as a path that begins with a package or an alias.
/// Where a whole package is named, the name itself is the path.
pub(crate) fn segments(module: &ModuleRef, name: &str) -> Vec<String> {
    let mut segments = match module {
        ModuleRef::Absolute(path)
        | ModuleRef::Named(path)
        | ModuleRef::Tree(path)
        | ModuleRef::Root(path) => path.clone(),
        ModuleRef::Package { name, path } => std::iter::once(name).chain(path).cloned().collect(),
    };
    segments.push(name.to_owned());
    segments
}

/// The dependency that a path begins with, and the one of these packages that needs it.
pub(crate) fn needed_by<'p>(
    own: &[&'p Package],
    segments: &[String],
) -> Option<(&'p Package, &'p Dependency)> {
    let needed = own.iter().flat_map(|package| {
        let needed = package.dependencies.iter();
        needed.map(move |one| (*package, one))
    });
    needed
        .filter_map(|(of, one)| Some((longest_beginning(one, segments)?, of, one)))
        .max_by_key(|(length, _, _)| *length)
        .map(|(_, of, one)| (of, one))
}

/// Whether a package is the one that another one of its ecosystem takes from a directory.
fn is_at(package: &Package, directory: &Directory, by: &Package) -> bool {
    package.directory == *directory && package.ecosystem == by.ecosystem
}

fn in_directory(directory: &Directory, file_name: &str) -> Option<RelativePath> {
    let path = match directory.path() {
        Some(above) => format!("{}/{file_name}", above.as_str()),
        None => file_name.to_owned(),
    };
    RelativePath::parse(&path).ok()
}

/// Whether a manifest says in which directory the files of a namespace stand.
fn is_placed(packages: &[Package], file: &RelativePath, namespace: &[String]) -> bool {
    let own = own_packages(packages, file);
    let begins = |root: &SourceRoot| !root.prefix.is_empty() && namespace.starts_with(&root.prefix);
    own.iter().any(|package| package.roots.iter().any(begins))
        || needed_by(&own, namespace).is_some()
}

fn gives_aliases(path: &RelativePath) -> bool {
    let name = path.file_name();
    ending(path) == Some("json") && GIVES_ALIASES.iter().any(|own| name.starts_with(own))
}

/// Whether a gap says that a file was not read at all.
const fn hides_a_file(reason: GapReason) -> bool {
    matches!(
        reason,
        GapReason::GrammarError
            | GapReason::FileTooLarge
            | GapReason::UnknownLanguage
            | GapReason::TooManyFacts
            | GapReason::TextUnavailable
            | GapReason::Restricted
    )
}

fn ending(path: &RelativePath) -> Option<&str> {
    path.file_name().rsplit_once('.').map(|(_, ending)| ending)
}

/// Whether what was not read at a path may hold what a file looks for.
fn may_be(path: &RelativePath, held: &Held, by: &SourceFile) -> bool {
    let is_stem = |stem: &str| {
        let rest = path.file_name().strip_prefix(stem);
        // A declaration file has a second ending.
        rest.and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|rest| !rest.contains('.') || rest.starts_with("d."))
    };
    let directory = path.directory();
    let stands_in = |module: &[String]| {
        let parts = directory.path().into_iter().flat_map(RelativePath::parts);
        parts.eq(module.iter().map(String::as_str))
    };
    // A directory that may not be opened stands for all that is below it.
    let is_above = |module: &[String]| {
        let mut module = module.iter().map(String::as_str);
        path.parts().all(|part| module.next() == Some(part))
    };
    match held {
        Held::Module(module) => {
            let is_it = module
                .split_last()
                .is_some_and(|(last, above)| is_stem(last) && stands_in(above));
            is_it || (stands_in(module) && ENTRIES.into_iter().any(is_stem)) || is_above(module)
        }
        // A file that is called like a type holds that type, by the rule that loads it.
        Held::InDirectory(module) => {
            let mut letters = path.file_name().chars();
            let is_of_a_type = letters.next().is_some_and(char::is_uppercase);
            (stands_in(module) && !is_of_a_type) || is_above(module)
        }
        Held::Anywhere => ending(path) == ending(&by.path),
    }
}
