//! Where a name leads by the precedence of its candidates.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{Candidate, FileModule, Import, ModuleRef, NameGround, NamePath};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};
use yw_code_model::terms::Origin;

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::{Followed, Sees, Sought, declared_here, segments, stands_in};
use crate::packages::Led;
use crate::trail::{Leads, Missing, Trail};
use crate::wanted::Wanted;

/// What one candidate gives.
struct Outcome {
    leads: Leads,
    /// Whether no later candidate may be looked at: the text says that the name leads here.
    ends: bool,
    /// What else the name could mean where anything is found at this rank or behind it.
    doubt: Option<Missing>,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Where a name leads.
    pub fn lead(&self, path: &NamePath, at: &Spot, wanted: Wanted) -> Result<Leads, EngineError> {
        self.lead_on(path, at, wanted, &mut Followed::default())
    }

    /// Where a name leads that other modules may have passed on.
    ///
    /// The lowest rank wins at which there is anything, or at which an import says that there has to
    /// be. What a lower rank may hide stays beside what a higher one shows. A module of which
    /// everything is taken in may have the name under a condition only, and leaves it otherwise to
    /// whatever has it behind: both are told then.
    pub fn lead_on(
        &self,
        path: &NamePath,
        at: &Spot,
        wanted: Wanted,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        if let Some(leads) = self.whole_named(path, at, followed)? {
            return Ok(leads);
        }
        let ranks: BTreeSet<u8> = path.candidates.iter().map(|one| one.rank).collect();
        let mut hidden = Vec::new();
        let mut doubts = Vec::new();
        let mut found = Leads::default();
        for rank in ranks {
            let mut leads = Leads::default();
            let mut ends = false;
            let mut is_by_glob = true;
            for candidate in path.candidates.iter().filter(|one| one.rank == rank) {
                is_by_glob &= candidate.ground == NameGround::Glob;
                let outcome = self.try_candidate(candidate, at, wanted, followed)?;
                leads.join(outcome.leads);
                ends |= outcome.ends;
                doubts.extend(outcome.doubt);
            }
            hidden.append(&mut leads.missing);
            let leads_somewhere = !leads.leads_nowhere();
            let is_open = is_by_glob && is_there_sometimes(&leads, at);
            found.join(leads);
            if ends || (leads_somewhere && !is_open) {
                break;
            }
        }
        if !found.leads_nowhere() {
            hidden.append(&mut doubts);
            found.missing = hidden;
            found.merge();
            return Ok(found);
        }
        if hidden.is_empty() {
            let gap = at.gap(GapReason::UnresolvedName, Some(path.written.clone()));
            hidden.push(Missing::of(gap));
        }
        Ok(Leads {
            missing: hidden,
            ..Leads::default()
        })
    }

    /// The module that a name stands for by which the file takes in a module as a whole. Something
    /// may have the name of that module beside it, and only the import says that it is not meant.
    fn whole_named(
        &self,
        path: &NamePath,
        at: &Spot,
        followed: &mut Followed,
    ) -> Result<Option<Leads>, EngineError> {
        if path
            .candidates
            .iter()
            .all(|one| one.ground != NameGround::Import)
        {
            return Ok(None);
        }
        let imports = self.lookups.imports(&at.file)?;
        let is_it = |import: &&Import| {
            import.everything
                && import.name.as_ref() == Some(&path.written)
                && import.path.candidates == path.candidates
        };
        let Some(import) = imports.iter().find(is_it) else {
            return Ok(None);
        };
        let mut leads = self.whole(import, at, followed)?;
        let step = self.step(at, StepKind::Import, None, Origin::Declared);
        for lead in &mut leads.modules {
            let mut way = Trail::of(step.clone());
            let stated = path.candidates.iter().flat_map(|one| &one.conditions);
            way.conditions.extend(stated.cloned());
            lead.trail = way.then(std::mem::take(&mut lead.trail));
        }
        Ok(Some(leads))
    }

    fn try_candidate(
        &self,
        candidate: &Candidate,
        at: &Spot,
        wanted: Wanted,
        followed: &mut Followed,
    ) -> Result<Outcome, EngineError> {
        let (across_languages, sees) = match candidate.ground {
            NameGround::SameFile | NameGround::SameModule => (false, Sees::Everything),
            NameGround::Ambient => (false, Sees::OfferedFirst),
            NameGround::Import => (true, Sees::OfferedFirst),
            NameGround::Glob => (true, Sees::ByGlob),
        };
        let sought = Sought {
            name: &candidate.name,
            wanted,
            across_languages,
            sees,
        };
        let mut is_nowhere = false;
        // What the import brings in may be no macro, such as a function, and hides none then.
        let mut hides_nothing = false;
        let mut leads = match candidate.ground {
            NameGround::SameFile => self.in_own_file(candidate, at, wanted)?,
            NameGround::Glob => self.brought_in(candidate, at, sought, followed)?,
            NameGround::Import | NameGround::SameModule | NameGround::Ambient => {
                let room = self.enter(&candidate.module, at, sought, followed)?;
                is_nowhere = room.is_nowhere;
                if wanted == Wanted::Macro && room.is_there && room.leads.leads_nowhere() {
                    let whatever = Sought {
                        wanted: Wanted::Anything,
                        ..sought
                    };
                    let other = self.enter(&candidate.module, at, whatever, followed)?;
                    hides_nothing = !other.leads.leads_nowhere();
                }
                let has_to_be_there =
                    candidate.ground == NameGround::Import && !is_nowhere && !hides_nothing;
                if room.leads.is_silent() && (has_to_be_there || room.hides.is_some()) {
                    Leads::lacking(room.lacking(at, &candidate.name))
                } else {
                    room.leads
                }
            }
        };
        let doubt = self.doubt_at(candidate, &leads, at)?;
        let was_cut = leads
            .missing
            .iter()
            .any(|missing| missing.gap.reason == GapReason::SeveralTargets);
        let before = |to: Option<&DeclarationRow>, trail: &mut Trail| {
            let ground = StepKind::from(candidate.ground);
            let mut way = Trail::of(self.step(at, ground, to, Origin::Declared));
            way.conditions.extend(candidate.conditions.iter().cloned());
            *trail = way.then(std::mem::take(trail));
        };
        for lead in &mut leads.found {
            before(Some(&lead.row), &mut lead.trail);
        }
        for lead in &mut leads.modules {
            before(None, &mut lead.trail);
        }
        Ok(Outcome {
            leads,
            ends: was_cut
                || (candidate.ground == NameGround::Import && !is_nowhere && !hides_nothing),
            doubt,
        })
    }

    /// What could have the name nearer than a glob or the language brings it, and is not known: what
    /// a macro of the file declares, or a package that adds to the module of the place.
    fn doubt_at(
        &self,
        candidate: &Candidate,
        leads: &Leads,
        at: &Spot,
    ) -> Result<Option<Missing>, EngineError> {
        let gap = match (candidate.ground, &candidate.module) {
            (NameGround::Glob | NameGround::Ambient, _) if !leads.leads_nowhere() => {
                self.lookups.hides(&at.file, &self.modules_inside(at)?)?
            }
            (NameGround::SameModule, ModuleRef::Named(path)) if leads.is_silent() => {
                match self.in_dependency(at, &candidate.module, path, &candidate.name)? {
                    Led::Outside(missing) => Some(missing.gap),
                    Led::Here(_) | Led::Nowhere => None,
                }
            }
            (
                NameGround::SameFile
                | NameGround::SameModule
                | NameGround::Import
                | NameGround::Glob
                | NameGround::Ambient,
                _,
            ) => None,
        };
        Ok(gap.map(Missing::of))
    }

    /// What the file of the name declares itself.
    fn in_own_file(
        &self,
        candidate: &Candidate,
        at: &Spot,
        wanted: Wanted,
    ) -> Result<Leads, EngineError> {
        let Some(skeleton) = self.lookups.skeleton(&at.file)? else {
            return Ok(Leads::default());
        };
        let modules = match &candidate.module {
            ModuleRef::Tree(path) => vec![FileModule::Tree(path.clone())],
            ModuleRef::Named(path) => vec![FileModule::Named(path.clone())],
            ModuleRef::Root(path) => self.under_own_root(&at.file, path)?,
            ModuleRef::Absolute(path) => self.under_roots(&at.file, path)?,
            ModuleRef::Package { .. } => Vec::new(),
        };
        let mut leads = Leads::default();
        for declaration in &skeleton.declarations {
            if declaration.name != candidate.name
                || declaration.container.is_some()
                || !wanted.admits(declaration.kind)
            {
                continue;
            }
            let id = SymbolId {
                file: at.file.id,
                local: declaration.id,
            };
            let row = self.lookups.declaration(id)?;
            leads.found.extend(
                row.filter(|row| wanted.means(&row.declaration))
                    .filter(|row| is_meant(row, &candidate.module, &modules))
                    .map(declared_here),
            );
        }
        if leads.found.is_empty()
            && let Some(gap) = self.lookups.hides(&at.file, &self.modules_inside(at)?)?
        {
            leads.missing.push(Missing::of(Gap {
                detail: Some(candidate.name.clone()),
                ..gap
            }));
        }
        Ok(leads)
    }
}

/// Whether everything that a name leads to is there under a condition only which the file of the name
/// does not stand under itself.
fn is_there_sometimes(leads: &Leads, at: &Spot) -> bool {
    let is_sometimes = |trail: &Trail| {
        let mut conditions = trail.conditions.iter();
        conditions.any(|one| !at.file.conditions.contains(one))
    };
    let mut found = leads.found.iter().map(|lead| &lead.trail);
    let mut modules = leads.modules.iter().map(|lead| &lead.trail);
    found.all(is_sometimes) && modules.all(is_sometimes)
}

/// Whether a declaration of the file stands in the module that its own text means. Where no manifest
/// says from which directory the module is counted, its path has to end like that of the
/// declaration.
fn is_meant(row: &Arc<DeclarationRow>, stated: &ModuleRef, modules: &[FileModule]) -> bool {
    if !modules.is_empty() {
        return modules.iter().any(|module| stands_in(row, module));
    }
    let (ModuleRef::Root(path) | ModuleRef::Absolute(path)) = stated else {
        return false;
    };
    let inside = &row.declaration.module;
    path.strip_suffix(inside.as_slice())
        .is_some_and(|above| segments(&row.file.module).ends_with(above))
}
