//! What a module holds under a name: what it declares, and what it passes on.

use std::collections::BTreeMap;
use std::sync::Arc;

use yw_code_model::facts::{
    Condition, DeclarationKind, FileModule, LocalId, ModuleRef, Visibility,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Language;
use yw_code_model::reader::{
    DeclarationRow, FileId, FileRow, GraphReader, ModuleDigest, SourceFile,
};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::inside::{modules_around, with_own_name};
use crate::memory::Namesakes;
use crate::packages::joined;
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
    /// The language of the place that asks, which chooses among files of several that are one module,
    /// and whether it takes one of another language.
    asks: (Language, bool),
    /// What the question sees, and what that comes to for this module.
    sees: (Sees, Sees),
    left_out: Vec<LeftOut>,
}

/// The file that is the root of the other crate where two crates of one directory are one module,
/// and says nothing of the one that is looked in. None where nothing is left out.
pub(crate) type LeftOut = Option<FileId>;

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
    pub fn join(&mut self, other: Self) {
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
    /// Looks for a name in one module. What it offers stands before what it keeps to itself, and
    /// what is named before what comes in with everything of another module.
    ///
    /// The module is one that a place comes to by the name of its package. That name means the
    /// library, and nobody but the program itself comes to a program that stands beside it.
    pub fn look_in(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let roots = self.two_roots(module, &at.file.language)?;
        let left_out = roots.map(|roots| roots.program.id);
        self.look_in_without(module, at, sought, &[left_out], followed)
    }

    /// The same for a module that is named by its place in the crate of the file. A library and a
    /// program of one directory are two crates, and only one of them may take the file in.
    pub fn look_in_own_crate(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let left_out = match self.two_roots(module, &at.file.language)? {
            Some(roots) if roots.are_above(&at.file) => self.other_roots(&roots, &at.file)?,
            Some(_) | None => vec![None],
        };
        self.look_in_without(module, at, sought, &left_out, followed)
    }

    /// The same for a module that another name led to. Below the two crates that name may have been
    /// given to a module of the own one or of the library, and each is looked in.
    pub fn look_in_led_to(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        match self.two_roots(module, &at.file.language)? {
            Some(roots) if roots.are_above(&at.file) => {
                self.look_in_without(module, at, sought, &roots.each_left_out(), followed)
            }
            Some(_) | None => self.look_in(module, at, sought, followed),
        }
    }

    /// Looks for a name in one module once for each root that may be the other crate's.
    pub fn look_in_without(
        &self,
        module: &FileModule,
        at: &Spot,
        sought: Sought<'_>,
        left_out: &[LeftOut],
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
            asks: (at.file.language.clone(), sought.across_languages),
            sees: (sought.sees, sees),
            left_out: left_out.to_vec(),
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
            let inside = Sought { sees, ..sought };
            room.leads.modules = self.module_inside(module, at, inside, left_out)?;
            return Ok(room);
        }
        followed.rooms.insert(key.clone(), None);
        let mut rooms = Vec::new();
        for one in left_out {
            rooms.push(self.search(module, at, sought, sees, *one, followed)?);
        }
        let mut room = side_by_side(rooms, at, sought.name);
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
        left_out: LeftOut,
        followed: &mut Followed,
    ) -> Result<Room, EngineError> {
        let is_of_it = |file: &SourceFile| left_out != Some(file.id);
        let mut files = self.files_of(module, at, sought)?;
        files.retain(|row| is_of_it(&row.file));
        let language = files
            .first()
            .map_or(&at.file.language, |row| &row.file.language);
        let mut inner = if files.is_empty() {
            self.inner_modules(module, language)?
        } else {
            Namesakes::default()
        };
        inner.rows.retain(|row| is_of_it(&row.file));
        let namesakes = self.lookups.named(sought.name, |row| {
            row.declaration.container.is_none()
                && row.file.language == *language
                && is_of_it(&row.file)
                && sought.wanted.means(&row.declaration)
                && stands_in(row, module)
        })?;
        let cut = |is_cut: bool| {
            is_cut.then(|| at.gap(GapReason::SeveralTargets, Some(sought.name.to_owned())))
        };
        if files.is_empty() && inner.rows.is_empty() && namesakes.rows.is_empty() {
            // Where no file is a module, the modules inside it are there all the same.
            let inside = Sought { sees, ..sought };
            let modules = self.module_inside(module, at, inside, &[left_out])?;
            if !modules.is_empty() {
                let mut room = Room::default();
                room.leads.modules = modules;
                return Ok(room);
            }
            let mut room = self.behind_holder(module, at, sought, left_out, followed)?;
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
        let holder = Holder {
            module,
            passages: &passages,
            at,
            hides: room.hides.as_ref(),
            left_out,
        };
        let inside = Sought { sees, ..sought };
        room.leads = if *language == Language::python() {
            self.bound_last(holder, offered, kept, inside, followed)?
        } else if offered.is_empty() {
            self.passed_on(holder, kept, inside, followed)?
        } else {
            Leads {
                found: offered.into_iter().map(declared_here).collect(),
                ..Leads::default()
            }
        };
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
        left_out: &[LeftOut],
    ) -> Result<Vec<ModuleLead>, EngineError> {
        // In these a directory is no module that holds what lies in it.
        let is_apart = share_modules(&at.file.language, &Language::typescript());
        let is_type = sought.wanted == Wanted::Holder && matches!(module, FileModule::Named(_));
        if !sought.wanted.admits_modules() || is_apart || is_type || sought.name == ITSELF {
            return Ok(Vec::new());
        }
        let child = joined(module, &[sought.name.to_owned()]);
        let mut inner = self.inner_modules(&child, &at.file.language)?.rows;
        inner.retain(|row| left_out.iter().any(|one| *one != Some(row.file.id)));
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

    /// The roots of the two crates when the module is of a directory that holds both, in files of
    /// this language. The files say so by their names, and it is no matter which language it is.
    fn two_roots(
        &self,
        module: &FileModule,
        language: &Language,
    ) -> Result<Option<TwoRoots>, EngineError> {
        let FileModule::Tree(path) = module else {
            return Ok(None);
        };
        // The nearest module above that is a file is the one that would hold it.
        for many in (0..=path.len()).rev() {
            let above = FileModule::Tree(path.iter().take(many).cloned().collect());
            let files = self.lookups.files_of(&above)?;
            if files.is_empty() {
                continue;
            }
            let root = |name: &str| {
                let mut files = files.iter().map(|row| &row.file);
                let is_it = |file: &&Arc<SourceFile>| {
                    file.path.file_name() == name && file.language == *language
                };
                files.find(is_it).cloned()
            };
            let roots = root("lib.rs").zip(root("main.rs"));
            return Ok(roots.map(|(library, program)| TwoRoots { library, program }));
        }
        Ok(None)
    }

    /// The root that is not of the crate of a file; each of the two in turn when both of them or
    /// none declare the way to it.
    fn other_roots(
        &self,
        roots: &TwoRoots,
        file: &SourceFile,
    ) -> Result<Vec<LeftOut>, EngineError> {
        let TwoRoots { library, program } = roots;
        if file.id == library.id {
            return Ok(vec![Some(program.id)]);
        }
        if file.id == program.id {
            return Ok(vec![Some(library.id)]);
        }
        let is_of_library = self.takes_in(library, file)?;
        let is_of_program = self.takes_in(program, file)?;
        Ok(match (is_of_library, is_of_program) {
            (true, false) => vec![Some(program.id)],
            (false, true) => vec![Some(library.id)],
            (true, true) | (false, false) => roots.each_left_out(),
        })
    }

    /// Whether a file declares the way to another one, each module on it in the file of the module
    /// above. Of a file whose declarations are not known it is not said that it does not.
    fn takes_in(&self, root: &Arc<SourceFile>, file: &SourceFile) -> Result<bool, EngineError> {
        let mut waiting = vec![Arc::clone(root)];
        while let Some(holder) = waiting.pop() {
            let Some(skeleton) = self.lookups.skeleton(&holder)? else {
                return Ok(true);
            };
            for child in &skeleton.children {
                let ModuleRef::Tree(path) = &child.module else {
                    continue;
                };
                // Each step goes further down, so that no circle of declarations is walked twice.
                let is_below = path.len() > segments(&holder.module).len();
                let child = FileModule::Tree(path.clone());
                if !is_below || !is_within(&file.module, &child, path.len()) {
                    continue;
                }
                for row in self.lookups.files_of(&child)?.iter() {
                    if row.file.id == file.id {
                        return Ok(true);
                    }
                    waiting.push(Arc::clone(&row.file));
                }
            }
        }
        Ok(false)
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
    pub fn stands_below(&self, at: &Spot, module: &FileModule) -> Result<bool, EngineError> {
        if at.file.language != Language::rust() {
            return Ok(false);
        }
        let own = self.module_around(at)?;
        Ok(is_within(&own, module, segments(module).len())
            || self.is_program_above(module, &at.file)?)
    }

    /// The module in which a place stands.
    fn module_around(&self, at: &Spot) -> Result<FileModule, EngineError> {
        Ok(joined(&at.file.module, &self.modules_inside(at)?))
    }

    /// The names of the modules inside a file that hold a place, the outermost first.
    pub fn modules_inside(&self, at: &Spot) -> Result<Vec<String>, EngineError> {
        let skeleton = self.lookups.skeleton(&at.file)?;
        Ok(skeleton.map_or_else(Vec::new, |all| modules_around(&all, at.site.span)))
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
    pub fn files_of(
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
    pub fn inner_modules(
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

/// The first files of a library and of a program that stand in one directory, and are one module by
/// their paths.
struct TwoRoots {
    library: Arc<SourceFile>,
    program: Arc<SourceFile>,
}

impl TwoRoots {
    /// Whether a file is one of the two or stands below them.
    fn are_above(&self, file: &SourceFile) -> bool {
        let own = &self.library.module;
        is_within(&file.module, own, segments(own).len())
    }

    /// Each of the two in turn.
    fn each_left_out(&self) -> Vec<LeftOut> {
        vec![Some(self.program.id), Some(self.library.id)]
    }
}

/// What rooms hold of which only one is meant. One that may hold the name unseen leaves a doubt
/// about what another one has.
fn side_by_side(mut rooms: Vec<Room>, at: &Spot, name: &str) -> Room {
    if rooms.len() == 1 {
        return rooms.pop().unwrap_or_default();
    }
    let is_nowhere = rooms.iter().all(|room| room.is_nowhere);
    let is_unsure =
        |room: &&Room| room.leads.is_silent() && !room.surely_lacks_it() && !room.is_nowhere;
    let unsure: Vec<Missing> = rooms
        .iter()
        .filter(is_unsure)
        .map(|room| room.lacking(at, name))
        .collect();
    let mut all = Room::default();
    for room in rooms {
        all.join(room);
    }
    if !all.leads.is_silent() {
        all.leads.missing.extend(unsure);
    }
    all.is_nowhere = is_nowhere;
    all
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
        inside: with_own_name(&row.declaration.module, &row.declaration.name),
        conditions: row.declaration.conditions.clone(),
    });
    files.chain(inner).collect()
}

/// Whether a module begins with so many segments of another one.
pub(crate) fn is_within(module: &FileModule, other: &FileModule, many: usize) -> bool {
    let is_one_kind = matches!(
        (module, other),
        (FileModule::Tree(_), FileModule::Tree(_)) | (FileModule::Named(_), FileModule::Named(_))
    );
    let beginning = segments(other).get(..many).unwrap_or_default();
    is_one_kind && segments(module).starts_with(beginning)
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

/// Whether the fields and the methods of a type share one space of names, so that one hides the other.
pub(crate) fn share_names(language: &Language) -> bool {
    offers_by_code(language) || *language == Language::python()
}

/// Whether a file of the language gives others nothing but what its code passes on, which may be
/// under a name that only the running program knows.
pub(crate) fn offers_by_code(language: &Language) -> bool {
    *language == Language::typescript() || *language == Language::javascript()
}
