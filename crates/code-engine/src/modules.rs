//! What a module holds under a name: what it declares, and what it passes on.

use std::collections::BTreeMap;
use std::sync::Arc;

use yw_code_model::facts::{
    Candidate, ChildModule, Condition, Declaration, DeclarationKind, FileFacts, FileModule,
    LocalId, ModuleRef, Visibility,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Language;
use yw_code_model::place::Span;
use yw_code_model::reader::{DeclarationRow, FileRow, GraphReader, ModuleDigest, SourceFile};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::lookups::Namesakes;
use crate::packages::{Led, joined};
use crate::passing::Holder;
use crate::trail::{Lead, Leads, Missing, ModuleLead, Trail};
use crate::wanted::Wanted;

/// The name by which a module is asked for itself.
pub(crate) const ITSELF: &str = "*";

/// A name that is looked for in modules.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sought<'q> {
    pub name: &'q str,
    pub wanted: Wanted,
    /// Whether the module may be written in another language that shares its modules with this one.
    pub across_languages: bool,
    pub sees: Sees,
}

/// What of a module can be seen from where the name stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Sees {
    /// All of it: the name stands in the same module.
    Everything,
    /// What the module offers first, and only then what it keeps to itself, which some places may
    /// see all the same.
    OfferedFirst,
    /// Only what the module offers, to a place that names it.
    OfferedOnly,
    /// Only what the module offers, to a glob.
    Offered,
    /// What a glob at the place brings in: all of a module around the place where the language lets
    /// a module see what is private to those above it, and what is offered of any other one.
    ByGlob,
}

/// A name in a module, as it was looked for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    module: ModuleDigest,
    name: String,
    wanted: Wanted,
    /// What the question sees, and what that comes to for this module.
    sees: (Sees, Sees),
}

/// The modules in which a name was looked for already.
#[derive(Debug, Default)]
pub(crate) struct Followed {
    /// What each of them holds; none while that is still being found, which closes a circle.
    rooms: BTreeMap<Key, Option<Room>>,
    pub depth: u32,
}

/// What a module holds under a name.
#[derive(Debug, Clone, Default)]
pub(crate) struct Room {
    pub leads: Leads,
    /// Whether there is such a module.
    pub is_there: bool,
    /// Whether it is known that there is none.
    pub is_nowhere: bool,
    /// Why the module may hold more than is known of it.
    pub hides: Option<Gap>,
}

impl Room {
    fn join(&mut self, other: Self) {
        self.leads.join(other.leads);
        self.is_there |= other.is_there;
        self.hides = self.hides.take().or(other.hides);
    }

    /// Whether it is known that the module does not have the name.
    pub fn surely_lacks_it(&self) -> bool {
        self.is_there && self.leads.is_silent() && self.hides.is_none()
    }

    /// What is told when the module has to hold the name and nothing was found in it.
    pub fn lacking(&self, at: &Spot, name: &str) -> Missing {
        let hidden = self.hides.clone().map(|gap| Gap {
            detail: Some(name.to_owned()),
            ..gap
        });
        let gap = || at.gap(GapReason::UnresolvedName, Some(name.to_owned()));
        Missing::of(hidden.unwrap_or_else(gap))
    }
}

/// A file, or a module inside one, that can pass names on.
pub(crate) struct Passage {
    pub file: Arc<SourceFile>,
    /// The module inside the file; none for the file itself.
    pub inner: Option<LocalId>,
    /// The names of the modules inside the file down to this one.
    pub inside: Vec<String>,
    pub conditions: Vec<Condition>,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Looks for a name in the module that a place means.
    pub fn enter(
        &self,
        module: &ModuleRef,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let mut room = Room::default();
        let path = match module {
            ModuleRef::Tree(path) => {
                let module = FileModule::Tree(path.clone());
                return self.look_in(&module, at, sought, followed);
            }
            ModuleRef::Root(path) => {
                for module in self.under_own_root(&at.file, path)? {
                    room.join(self.look_in(&module, at, sought, followed)?);
                }
                return Ok(room);
            }
            ModuleRef::Named(path) => {
                room = self.look_in(&FileModule::Named(path.clone()), at, sought, followed)?;
                if room.is_there || !room.leads.is_silent() {
                    return Ok(room);
                }
                path.as_slice()
            }
            ModuleRef::Absolute(path) => return self.enter_absolute(path, at, sought, followed),
            ModuleRef::Package { name, path } => {
                let whole: Vec<String> = [name].into_iter().chain(path).cloned().collect();
                let led = self.in_dependency(at, module, &whole, sought.name)?;
                if matches!(led, Led::Nowhere) {
                    let gap = at.gap(GapReason::ExternalPackage, Some(name.clone()));
                    room.leads = Leads::lacking(Missing::of(gap));
                    return Ok(room);
                }
                return self.follow(led, at, sought, followed);
            }
        };
        match self.in_dependency(at, module, path, sought.name)? {
            Led::Nowhere => Ok(room),
            led @ (Led::Here(_) | Led::Outside(_)) => self.follow(led, at, sought, followed),
        }
    }

    /// Looks for a name in the module that a path means which begins with a source root or with a
    /// package. A module that is there stands before a package, and a package before a module that
    /// something at the root only passes on.
    fn enter_absolute(
        &self,
        path: &[String],
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let mut room = Room::default();
        let mut elsewhere = Vec::new();
        // Every package that a Rust file can name is in its manifest.
        let is_listed = at.file.language == Language::rust() && self.has_manifest(at)?;
        for module in self.under_roots(&at.file, path)? {
            if self.is_there(&module, at, sought)? {
                room.join(self.look_in(&module, at, sought, followed)?);
            } else {
                elsewhere.push(module);
            }
        }
        // The root itself is always there, and says nothing of a package of that name.
        if !room.leads.is_silent() || (room.is_there && !path.is_empty()) {
            return Ok(room);
        }
        let stated = ModuleRef::Absolute(path.to_vec());
        let led = self.in_dependency(at, &stated, path, sought.name)?;
        if matches!(led, Led::Nowhere) {
            let mut is_nowhere = is_listed && !path.is_empty();
            for module in elsewhere {
                let found = self.look_in(&module, at, sought, followed)?;
                is_nowhere &= found.is_nowhere;
                room.join(found);
            }
            room.is_nowhere = is_nowhere;
            return Ok(room);
        }
        let is_package = path.is_empty() && sought.wanted.admits_modules();
        let sought = Sought {
            name: if is_package { ITSELF } else { sought.name },
            ..sought
        };
        self.follow(led, at, sought, followed)
    }

    /// Whether a file of this module says that it has one inside that another file holds.
    pub fn says_it_holds(
        &self,
        module: &FileModule,
        child: &FileModule,
        at: &Spot,
    ) -> Result<bool, EngineError> {
        for file in self.files_with(module, at)? {
            let facts = self.lookups.facts(&file)?;
            let is_it = |one: &ChildModule| match (&one.module, child) {
                (ModuleRef::Tree(one), FileModule::Tree(child))
                | (ModuleRef::Named(one), FileModule::Named(child)) => one == child,
                // Of the others it is not said which module they are.
                (
                    ModuleRef::Tree(_)
                    | ModuleRef::Named(_)
                    | ModuleRef::Root(_)
                    | ModuleRef::Absolute(_)
                    | ModuleRef::Package { .. },
                    _,
                ) => true,
            };
            if facts.is_none_or(|facts| facts.children.iter().any(is_it)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether files or modules inside them are this module.
    fn is_there(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
    ) -> Result<bool, EngineError> {
        if !self.files_of(module, at, sought)?.is_empty() {
            return Ok(true);
        }
        let inner = self.inner_modules(module, &at.file.language)?;
        Ok(!inner.rows.is_empty())
    }

    /// Every module that a place may mean, there or not.
    pub fn modules_meant(
        &self,
        module: &ModuleRef,
        at: &Spot,
    ) -> Result<Vec<FileModule>, EngineError> {
        let (mut modules, path) = match module {
            ModuleRef::Tree(path) => return Ok(vec![FileModule::Tree(path.clone())]),
            ModuleRef::Root(path) => return self.under_own_root(&at.file, path),
            ModuleRef::Named(path) => (vec![FileModule::Named(path.clone())], path.clone()),
            ModuleRef::Absolute(path) => (self.under_roots(&at.file, path)?, path.clone()),
            ModuleRef::Package { name, path } => {
                let whole = [name].into_iter().chain(path).cloned().collect();
                (Vec::new(), whole)
            }
        };
        match self.in_dependency(at, module, &path, ITSELF)? {
            Led::Here(found) => modules.extend(found),
            Led::Nowhere | Led::Outside(_) => {}
        }
        Ok(modules)
    }

    /// The files that are a module, or else those that hold it inside, in whatever language.
    pub fn files_with(
        &self,
        module: &FileModule,
        at: &Spot,
    ) -> Result<Vec<Arc<SourceFile>>, EngineError> {
        let files = self.lookups.files_of(module)?;
        if !files.is_empty() {
            return Ok(files.iter().map(|row| Arc::clone(&row.file)).collect());
        }
        let inner = self.inner_modules(module, &at.file.language)?;
        let mut files: Vec<Arc<SourceFile>> = Vec::new();
        for row in inner.rows {
            if files.iter().all(|file| file.id != row.file.id) {
                files.push(Arc::clone(&row.file));
            }
        }
        Ok(files)
    }

    fn follow(
        &self,
        led: Led,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let mut room = Room::default();
        match led {
            Led::Nowhere => {}
            Led::Outside(missing) => room.leads = Leads::lacking(*missing),
            Led::Here(modules) => {
                for module in modules {
                    room = self.look_in(&module, at, sought, followed)?;
                    if room.is_there {
                        break;
                    }
                }
            }
        }
        Ok(room)
    }

    /// Looks for a name in one module. What it offers stands before what it keeps to itself, and
    /// what is named before what comes in with everything of another module.
    pub fn look_in(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let sees = match sought.sees {
            Sees::ByGlob if self.stands_below(at, module)? => Sees::Everything,
            Sees::ByGlob => Sees::Offered,
            Sees::OfferedFirst if !self.reaches_kept(at, module, sought.wanted)? => {
                Sees::OfferedOnly
            }
            Sees::Everything | Sees::OfferedFirst | Sees::OfferedOnly | Sees::Offered => {
                sought.sees
            }
        };
        let key = Key {
            module: ModuleDigest::of(module),
            name: sought.name.to_owned(),
            wanted: sought.wanted,
            sees: (sought.sees, sees),
        };
        if let Some(known) = followed.rooms.get(&key) {
            if let Some(room) = known {
                return Ok(room.clone());
            }
            // A module that passes on what it holds itself, by the name that it has there.
            let mut room = Room {
                is_there: true,
                ..Room::default()
            };
            room.leads.modules = self.module_inside(module, at, Sought { sees, ..sought })?;
            return Ok(room);
        }
        followed.rooms.insert(key.clone(), None);
        let mut room = self.search(module, at, sought, sees, followed)?;
        room.leads.merge();
        followed.rooms.insert(key, Some(room.clone()));
        Ok(room)
    }

    fn search(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
        sees: Sees,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let files = self.files_of(module, at, sought)?;
        let language = files
            .first()
            .map_or(&at.file.language, |row| &row.file.language);
        let inner = if files.is_empty() {
            self.inner_modules(module, language)?
        } else {
            Namesakes::default()
        };
        let namesakes = self.lookups.named(sought.name, |row| {
            row.declaration.container.is_none()
                && row.file.language == *language
                && sought.wanted.admits(row.declaration.kind)
                && stands_in(row, module)
        })?;
        let cut = |is_cut: bool| {
            is_cut.then(|| at.gap(GapReason::SeveralTargets, Some(sought.name.to_owned())))
        };
        if files.is_empty() && inner.rows.is_empty() && namesakes.rows.is_empty() {
            // Where no file is a module, the modules inside it are there all the same.
            let inside = Sought { sees, ..sought };
            let modules = self.module_inside(module, at, inside)?;
            if !modules.is_empty() {
                let mut room = Room::default();
                room.leads.modules = modules;
                return Ok(room);
            }
            let mut room = self.behind_holder(module, at, sought, followed)?;
            room.hides = room.hides.or(cut(inner.cut));
            room.is_nowhere &= room.hides.is_none();
            return Ok(room);
        }
        let mut room = Room {
            is_there: true,
            ..Room::default()
        };
        if sought.name == ITSELF {
            room.leads.modules.push(ModuleLead::to(module.clone()));
            return Ok(room);
        }
        let (offered, kept): (Vec<_>, Vec<_>) = namesakes.rows.into_iter().partition(|row| {
            sees == Sees::Everything || row.declaration.visibility != Visibility::Private
        });
        let passages = passages(&files, &inner.rows);
        for passage in &passages {
            if room.hides.is_none() {
                room.hides = self.lookups.hides(&passage.file, &passage.inside)?;
            }
            let computes = sees != Sees::Everything && passage.inner.is_none();
            if room.hides.is_none() && computes && offers_by_code(&passage.file.language) {
                room.hides = self.lookups.computed_name(&passage.file)?;
            }
        }
        room.hides = room.hides.or(cut(inner.cut));
        room.leads.found = offered.into_iter().map(declared_here).collect();
        if room.leads.found.is_empty() {
            let sought = Sought { sees, ..sought };
            let holder = Holder {
                module,
                passages: &passages,
                at,
                hides: room.hides.as_ref(),
            };
            room.leads = self.passed_on(holder, kept, sought, followed)?;
        }
        if let Some(gap) = cut(namesakes.cut) {
            room.leads.missing.push(Missing::of(gap));
        }
        Ok(room)
    }

    /// The module that stands inside another one under a name. Where a file holds it, nothing says
    /// whether others may see it.
    pub fn module_inside(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
    ) -> Result<Vec<ModuleLead>, EngineError> {
        // In these a directory is no module that holds what lies in it.
        let is_apart = share_modules(&at.file.language, &Language::typescript());
        let is_type = sought.wanted == Wanted::Holder && matches!(module, FileModule::Named(_));
        if !sought.wanted.admits_modules() || is_apart || is_type || sought.name == ITSELF {
            return Ok(Vec::new());
        }
        let child = joined(module, &[sought.name.to_owned()]);
        let inner = self.inner_modules(&child, &at.file.language)?.rows;
        let by_offer = sought.sees == Sees::Offered;
        let is_seen = |row: &&Arc<DeclarationRow>| {
            !by_offer || row.declaration.visibility != Visibility::Private
        };
        let is_offered =
            |row: &Arc<DeclarationRow>| row.declaration.visibility == Visibility::Public;
        let seen: Vec<_> = inner.iter().filter(is_seen).collect();
        if seen.is_empty() && self.files_of(&child, at, sought)?.is_empty() {
            return Ok(Vec::new());
        }
        let mut lead = ModuleLead::to(child);
        if by_offer && !seen.into_iter().any(is_offered) {
            let gap = at.gap(GapReason::NotStated, Some(sought.name.to_owned()));
            lead.trail.gaps.push(gap);
        }
        Ok(vec![lead])
    }

    /// Whether a place that names something of a module comes to what the module keeps to itself.
    fn reaches_kept(
        &self,
        at: &Spot,
        module: &FileModule,
        wanted: Wanted,
    ) -> Result<bool, EngineError> {
        if at.file.language == Language::rust() {
            // A macro is seen by the text behind it, in whatever module that is.
            return Ok(wanted == Wanted::Macro || self.stands_below(at, module)?);
        }
        // Elsewhere it is a convention that such a name is private, and the program runs.
        Ok(!offers_by_code(&at.file.language))
    }

    /// Whether a place stands in a module or in one inside it, and sees what is private there.
    fn stands_below(&self, at: &Spot, module: &FileModule) -> Result<bool, EngineError> {
        if at.file.language != Language::rust() {
            return Ok(false);
        }
        let own = self.module_around(at)?;
        Ok(is_within(&own, module, segments(module).len()))
    }

    /// The module in which a place stands.
    fn module_around(&self, at: &Spot) -> Result<FileModule, EngineError> {
        Ok(joined(&at.file.module, &self.modules_inside(at)?))
    }

    /// The names of the modules inside a file that hold a place, the outermost first.
    pub fn modules_inside(&self, at: &Spot) -> Result<Vec<String>, EngineError> {
        let facts = self.lookups.facts(&at.file)?;
        Ok(facts.map_or_else(Vec::new, |facts| modules_around(&facts, at.site.span)))
    }

    /// Weakens the ways to what a glob brings in and of which it is not stated whether so distant a
    /// module sees it. The modules beside the one that declares it surely do.
    pub fn by_glob(&self, leads: &mut Leads, at: &Spot) -> Result<(), EngineError> {
        let is_shared = |lead: &&mut Lead| lead.row.declaration.visibility == Visibility::Package;
        let mut shared = leads.found.iter_mut().filter(is_shared).peekable();
        if shared.peek().is_none() {
            return Ok(());
        }
        let own = self.module_around(at)?;
        for lead in shared {
            let module = joined(&lead.row.file.module, &lead.row.declaration.module);
            let above = segments(&module).len().saturating_sub(1);
            if !is_within(&own, &module, above) {
                let detail = Some(lead.row.qualified.clone());
                lead.trail.gaps.push(at.gap(GapReason::NotStated, detail));
            }
        }
        Ok(())
    }

    /// The files of a module in the language of the place, or else in one that shares its modules.
    fn files_of(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
    ) -> Result<Vec<FileRow>, EngineError> {
        let files = self.lookups.files_of(module)?;
        let own = &at.file.language;
        let (same, others): (Vec<_>, Vec<_>) = files
            .iter()
            .cloned()
            .partition(|row| row.file.language == *own);
        if !same.is_empty() || !sought.across_languages {
            return Ok(same);
        }
        Ok(others
            .into_iter()
            .filter(|row| share_modules(&row.file.language, own))
            .collect())
    }

    /// The declarations of a module inside files.
    fn inner_modules(
        &self,
        module: &FileModule,
        language: &Language,
    ) -> Result<Namesakes, EngineError> {
        let Some((name, above)) = segments(module).split_last() else {
            return Ok(Namesakes::default());
        };
        let above = match module {
            FileModule::Tree(_) => FileModule::Tree(above.to_vec()),
            FileModule::Named(_) => FileModule::Named(above.to_vec()),
        };
        self.lookups.named(name, |row| {
            row.declaration.kind == DeclarationKind::Module
                && row.file.language == *language
                && stands_in(row, &above)
        })
    }
}

/// A declaration at the end of a way.
pub(crate) fn declared_here(row: Arc<DeclarationRow>) -> Lead {
    let mut trail = Trail::default();
    trail.through(&row);
    Lead { row, trail }
}

fn passages(files: &[FileRow], inner: &[Arc<DeclarationRow>]) -> Vec<Passage> {
    let files = files.iter().map(|row| Passage {
        file: Arc::clone(&row.file),
        inner: None,
        inside: Vec::new(),
        conditions: Vec::new(),
    });
    let inner = inner.iter().map(|row| Passage {
        file: Arc::clone(&row.file),
        inner: Some(row.declaration.id),
        inside: with_own_name(&row.declaration),
        conditions: row.declaration.conditions.clone(),
    });
    files.chain(inner).collect()
}

/// Where a module stands inside its file, down to its own name.
fn with_own_name(module: &Declaration) -> Vec<String> {
    let names = module.module.iter().chain([&module.name]);
    names.cloned().collect()
}

/// The modules inside a file that hold some bytes of it, the outermost first.
pub(crate) fn modules_around(facts: &FileFacts, span: Span) -> Vec<String> {
    module_holding(facts, span)
        .map(with_own_name)
        .unwrap_or_default()
}

fn module_holding(facts: &FileFacts, span: Span) -> Option<&Declaration> {
    let modules = facts.declarations.iter().filter(|declaration| {
        declaration.kind == DeclarationKind::Module && declaration.extent.holds(span)
    });
    modules.min_by_key(|module| module.extent.len())
}

/// The innermost module inside a file that holds some bytes of it; none for the file itself.
pub(crate) fn innermost_module(facts: &FileFacts, span: Span) -> Option<LocalId> {
    module_holding(facts, span).map(|module| module.id)
}

/// Whether a module begins with so many segments of another one.
fn is_within(module: &FileModule, other: &FileModule, many: usize) -> bool {
    let is_one_kind = matches!(
        (module, other),
        (FileModule::Tree(_), FileModule::Tree(_)) | (FileModule::Named(_), FileModule::Named(_))
    );
    let beginning = segments(other).get(..many).unwrap_or_default();
    is_one_kind && segments(module).starts_with(beginning)
}

/// The innermost declaration around some bytes of a file.
pub(crate) fn innermost(facts: &FileFacts, span: Span) -> Option<LocalId> {
    facts
        .declarations
        .iter()
        .filter(|declaration| declaration.extent.holds(span))
        .min_by_key(|declaration| declaration.extent.len())
        .map(|declaration| declaration.id)
}

/// The module that an import takes everything of. It is named by its own name in the one that holds
/// it, or by `*` in itself.
pub(crate) fn whole_module(candidate: &Candidate) -> ModuleRef {
    let mut module = candidate.module.clone();
    if candidate.name != ITSELF {
        match &mut module {
            ModuleRef::Tree(path)
            | ModuleRef::Root(path)
            | ModuleRef::Absolute(path)
            | ModuleRef::Named(path)
            | ModuleRef::Package { path, .. } => path.push(candidate.name.clone()),
        }
    }
    module
}

pub(crate) fn segments(module: &FileModule) -> &[String] {
    match module {
        FileModule::Tree(segments) | FileModule::Named(segments) => segments,
    }
}

/// Whether a declaration stands in a module, however much of the module's path is that of the file
/// and however much stands inside it.
pub(crate) fn stands_in(row: &DeclarationRow, module: &FileModule) -> bool {
    joined(&row.file.module, &row.declaration.module) == *module
}

/// Whether code of one language imports files of the other as its own.
pub(crate) fn share_modules(one: &Language, other: &Language) -> bool {
    one == other || (offers_by_code(one) && offers_by_code(other))
}

/// Whether a file of the language gives others nothing but what its code passes on, which may be
/// under a name that only the running program knows.
fn offers_by_code(language: &Language) -> bool {
    *language == Language::typescript() || *language == Language::javascript()
}
