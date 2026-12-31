//! How the modules are found that a place means, and entered in search of a name.

use std::sync::Arc;

use yw_code_model::facts::{Candidate, ChildModule, FileModule, ModuleRef};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Language;
use yw_code_model::reader::{GraphReader, SourceFile};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::{Followed, ITSELF, Room, Sought};
use crate::packages::Led;
use crate::trail::{Leads, Missing};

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
                let mut is_nowhere = true;
                for module in self.by_own_place(&at.file, path)? {
                    let found = self.look_in_own_crate(&module, at, sought, followed)?;
                    is_nowhere &= found.is_nowhere;
                    room.join(found);
                }
                room.is_nowhere = is_nowhere;
                return Ok(room);
            }
            ModuleRef::Root(path) => {
                for module in self.under_own_root(&at.file, path)? {
                    room.join(self.look_in_own_crate(&module, at, sought, followed)?);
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
            let skeleton = self.lookups.skeleton(&file)?;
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
            if skeleton.is_none_or(|skeleton| skeleton.children.iter().any(is_it)) {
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
            ModuleRef::Tree(path) => return self.by_own_place(&at.file, path),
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
