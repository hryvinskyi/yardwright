//! What a module holds under a name: what it declares, and what it passes on.

use std::collections::BTreeMap;
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{
    Candidate, Condition, DeclarationKind, FileFacts, FileModule, Import, LocalId, ModuleRef,
    Visibility,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Language;
use yw_code_model::place::Span;
use yw_code_model::reader::{DeclarationRow, FileRow, GraphReader, ModuleDigest, SourceFile};
use yw_code_model::terms::Origin;

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::lookups::Namesakes;
use crate::packages::{Led, joined};
use crate::trail::{Lead, Leads, Missing, Trail};
use crate::wanted::Wanted;

/// How many modules may pass a name on, each to the next one.
const MOST_PASSED_ON: u32 = 32;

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
    /// Only what the module offers.
    Offered,
}

/// The modules in which a name was looked for already.
#[derive(Debug, Default)]
pub(crate) struct Followed {
    /// What each of them holds; none while that is still being found, which closes a circle.
    rooms: BTreeMap<(ModuleDigest, String, Sees), Option<Room>>,
    depth: u32,
}

/// What a module holds under a name.
#[derive(Debug, Clone, Default)]
pub(crate) struct Room {
    pub leads: Leads,
    /// Whether there is such a module.
    pub is_there: bool,
    /// Why the module may hold more than is known of it.
    pub hides: Option<GapReason>,
}

impl Room {
    fn join(&mut self, other: Self) {
        self.leads.join(other.leads);
        self.is_there |= other.is_there;
        self.hides = self.hides.or(other.hides);
    }

    /// What is told when the module has to hold the name and nothing was found in it.
    pub fn lacking(&self, at: &Spot, name: &str) -> Missing {
        Missing {
            gap: at.gap(
                self.hides.unwrap_or(GapReason::UnresolvedName),
                Some(name.to_owned()),
            ),
            outside: None,
        }
    }
}

/// A file, or a module inside one, that can pass names on.
struct Passage {
    file: Arc<SourceFile>,
    /// The module inside the file; none for the file itself.
    inner: Option<LocalId>,
    conditions: Vec<Condition>,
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
            ModuleRef::Absolute(path) => {
                for module in self.under_roots(&at.file, path)? {
                    room.join(self.look_in(&module, at, sought, followed)?);
                }
                // The root itself is always there, and says nothing of a package of that name.
                if !room.leads.is_silent() || (room.is_there && !path.is_empty()) {
                    return Ok(room);
                }
                path.as_slice()
            }
            ModuleRef::Package { name, path } => {
                let whole: Vec<String> = [name].into_iter().chain(path).cloned().collect();
                let led = self.in_dependency(at, module, &whole, sought.name)?;
                if matches!(led, Led::Nowhere) {
                    room.leads = Leads::lacking(Missing {
                        gap: at.gap(GapReason::ExternalPackage, Some(name.clone())),
                        outside: None,
                    });
                    return Ok(room);
                }
                return self.follow(led, at, sought, followed);
            }
        };
        let led = self.in_dependency(at, module, path, sought.name)?;
        match led {
            Led::Nowhere => Ok(room),
            Led::Here(_) | Led::Outside(_) => self.follow(led, at, sought, followed),
        }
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
        match self.in_dependency(at, module, &path, "*")? {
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
            return Ok(files.into_iter().map(|row| row.file).collect());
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
    fn look_in(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let key = (
            ModuleDigest::of(module),
            sought.name.to_owned(),
            sought.sees,
        );
        if let Some(known) = followed.rooms.get(&key) {
            return Ok(known.clone().unwrap_or_else(|| Room {
                is_there: true,
                ..Room::default()
            }));
        }
        followed.rooms.insert(key.clone(), None);
        let room = self.search(module, at, sought, followed)?;
        followed.rooms.insert(key, Some(room.clone()));
        Ok(room)
    }

    fn search(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let files = self.files_of(module, at, sought)?;
        let language = files
            .first()
            .map_or(&at.file.language, |row| &row.file.language);
        let namesakes = self.lookups.named(sought.name, |row| {
            row.declaration.container.is_none()
                && row.file.language == *language
                && sought.wanted.admits(row.declaration.kind)
                && stands_in(row, module)
        })?;
        let inner = if files.is_empty() {
            self.inner_modules(module, language)?
        } else {
            Namesakes::default()
        };
        let is_cut = inner.cut;
        let inner = inner.rows;
        let mut room = Room {
            leads: Leads::default(),
            is_there: !(files.is_empty() && inner.is_empty() && namesakes.rows.is_empty()),
            hides: is_cut.then_some(GapReason::SeveralTargets),
        };
        let (offered, kept): (Vec<_>, Vec<_>) = namesakes.rows.into_iter().partition(|row| {
            sought.sees == Sees::Everything || row.declaration.visibility != Visibility::Private
        });
        room.leads.found = offered.into_iter().map(declared_here).collect();
        let passages = passages(&files, &inner);
        if room.leads.found.is_empty() {
            room.leads = self.passed_on(module, &passages, kept, sought, followed)?;
        }
        if namesakes.cut {
            room.leads.missing.push(Missing {
                gap: at.gap(GapReason::SeveralTargets, Some(sought.name.to_owned())),
                outside: None,
            });
        }
        if room.leads.is_silent() {
            for passage in &passages {
                room.hides = room.hides.or(self.lookups.hides(&passage.file)?);
            }
            if sought.wanted.admits_modules() {
                let child = joined(module, &[sought.name.to_owned()]);
                room.leads.is_module = !self.files_of(&child, at, sought)?.is_empty()
                    || !self.inner_modules(&child, language)?.rows.is_empty();
            }
        }
        room.leads.merge();
        Ok(room)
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
        let (same, others): (Vec<_>, Vec<_>) =
            files.into_iter().partition(|row| row.file.language == *own);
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

    fn passed_on(
        &self,
        module: &FileModule,
        passages: &[Passage],
        kept: Vec<Arc<DeclarationRow>>,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let mut named = [Vec::new(), Vec::new()];
        let mut everything = [Vec::new(), Vec::new()];
        for passage in passages {
            for import in self.imports_of(passage)? {
                // A namespace is joined from many files, and what one of them imports is its own.
                if !import.exported && matches!(module, FileModule::Named(_)) {
                    continue;
                }
                let place = usize::from(!import.exported);
                if import.name.as_deref() == Some(sought.name) {
                    named[place].push((passage, import));
                } else if import.everything && import.name.is_none() {
                    everything[place].push((passage, import));
                }
            }
        }
        let [offered, taken_in] = named;
        let [offers_all, takes_in_all] = everything;

        let mut leads = Leads::default();
        for (passage, import) in offered {
            leads.join(self.through(passage, &import, sought, followed)?);
        }
        if !leads.is_silent() {
            return Ok(leads);
        }
        let sees_kept = sought.sees != Sees::Offered;
        if sees_kept {
            leads.found = kept.into_iter().map(declared_here).collect();
            for (passage, import) in taken_in {
                leads.join(self.through(passage, &import, sought, followed)?);
            }
        }
        for (passage, import) in offers_all {
            leads.join(self.through_everything(passage, &import, sought, followed)?);
        }
        if leads.found.is_empty() && !leads.is_module && sees_kept {
            for (passage, import) in takes_in_all {
                leads.join(self.through_everything(passage, &import, sought, followed)?);
            }
        }
        Ok(leads)
    }

    /// The imports that stand directly in a passage. One inside a function is of that function only.
    fn imports_of(&self, passage: &Passage) -> Result<Vec<Import>, EngineError> {
        let imports = self.lookups.imports(&passage.file)?;
        if imports.is_empty() {
            return Ok(Vec::new());
        }
        let Some(facts) = self.lookups.facts(&passage.file)? else {
            return Ok(Vec::new());
        };
        Ok(imports
            .iter()
            .filter(|import| innermost(&facts, import.site.span) == passage.inner)
            .cloned()
            .collect())
    }

    /// Where an import leads that gives the name.
    fn through(
        &self,
        passage: &Passage,
        import: &Import,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        if import.everything {
            return Ok(Leads {
                is_module: true,
                ..Leads::default()
            });
        }
        let at = passage.spot(import);
        let Some(leads) = deeper(followed, |followed| {
            self.lead_on(&import.path, &at, sought.wanted, followed)
        }) else {
            return Ok(too_far(&at, sought.name));
        };
        Ok(self.behind_import(passage, import, leads?))
    }

    /// Where the name leads through an import that takes in everything of a module.
    fn through_everything(
        &self,
        passage: &Passage,
        import: &Import,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let at = passage.spot(import);
        let inside = Sought {
            sees: if import.exported {
                Sees::Offered
            } else {
                sought.sees
            },
            across_languages: true,
            ..sought
        };
        let mut candidates: Vec<&Candidate> = import.path.candidates.iter().collect();
        candidates.sort_by_key(|candidate| candidate.rank);
        let mut room = Room::default();
        for candidate in candidates {
            let module = whole_module(candidate);
            let Some(entered) = deeper(followed, |followed| {
                self.enter(&module, &at, inside, followed)
            }) else {
                return Ok(too_far(&at, sought.name));
            };
            room = entered?;
            if room.is_there || !room.leads.is_silent() {
                break;
            }
        }
        if room.leads.is_silent() && (!room.is_there || room.hides.is_some()) {
            return Ok(Leads::lacking(room.lacking(&at, sought.name)));
        }
        Ok(self.behind_import(passage, import, room.leads))
    }

    fn behind_import(&self, passage: &Passage, import: &Import, mut leads: Leads) -> Leads {
        let at = passage.spot(import);
        for lead in &mut leads.found {
            let step = self.step(&at, StepKind::Reexport, Some(&lead.row), Origin::Declared);
            let mut way = Trail::of(step);
            way.through_file(&passage.file);
            way.conditions.extend(passage.conditions.iter().cloned());
            way.conditions.extend(import.conditions.iter().cloned());
            let mut rest = std::mem::take(&mut lead.trail);
            // That the module imports the name and that it passes it on is stated by one text.
            if rest.steps.first().map(|step| step.what) == Some(StepKind::Import) {
                rest.steps.remove(0);
            }
            lead.trail = way.then(rest);
        }
        leads
    }
}

impl Passage {
    fn spot(&self, import: &Import) -> Spot {
        Spot {
            file: Arc::clone(&self.file),
            site: import.site,
        }
    }
}

fn deeper<T>(followed: &mut Followed, work: impl FnOnce(&mut Followed) -> T) -> Option<T> {
    if followed.depth >= MOST_PASSED_ON {
        return None;
    }
    followed.depth += 1;
    let done = work(followed);
    followed.depth -= 1;
    Some(done)
}

fn too_far(at: &Spot, name: &str) -> Leads {
    let detail = format!("{name} is passed on by more than {MOST_PASSED_ON} modules");
    Leads::lacking(Missing {
        gap: at.gap(GapReason::UnresolvedName, Some(detail)),
        outside: None,
    })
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
        conditions: Vec::new(),
    });
    let inner = inner.iter().map(|row| Passage {
        file: Arc::clone(&row.file),
        inner: Some(row.declaration.id),
        conditions: row.declaration.conditions.clone(),
    });
    files.chain(inner).collect()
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
    if candidate.name != "*" {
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
    let shares = |language: &Language| {
        *language == Language::typescript() || *language == Language::javascript()
    };
    one == other || (shares(one) && shares(other))
}
