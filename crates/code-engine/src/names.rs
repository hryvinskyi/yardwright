//! Where a name leads by the precedence of its candidates.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::evidence::StepKind;
use yw_code_model::facts::{Candidate, FileModule, ModuleRef, NameGround, NamePath};
use yw_code_model::gaps::GapReason;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};
use yw_code_model::terms::Origin;

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::{Followed, Sees, Sought, declared_here, segments, stands_in};
use crate::trail::{Leads, Missing, Trail};
use crate::wanted::Wanted;

/// What one candidate gives.
struct Outcome {
    leads: Leads,
    /// Whether no later candidate may be looked at: the text says that the name leads here.
    ends: bool,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Where a name leads.
    pub fn lead(&self, path: &NamePath, at: &Spot, wanted: Wanted) -> Result<Leads, EngineError> {
        self.lead_on(path, at, wanted, &mut Followed::default())
    }

    /// Where a name leads that other modules may have passed on.
    ///
    /// The lowest rank wins at which there is anything, or at which an import says that there has to
    /// be. What a lower rank may hide stays beside what a higher one shows.
    pub fn lead_on(
        &self,
        path: &NamePath,
        at: &Spot,
        wanted: Wanted,
        followed: &mut Followed,
    ) -> Result<Leads, EngineError> {
        let ranks: BTreeSet<u8> = path.candidates.iter().map(|one| one.rank).collect();
        let mut hidden = Vec::new();
        for rank in ranks {
            let mut leads = Leads::default();
            let mut ends = false;
            for candidate in path.candidates.iter().filter(|one| one.rank == rank) {
                let outcome = self.try_candidate(candidate, at, wanted, followed)?;
                leads.join(outcome.leads);
                ends |= outcome.ends;
            }
            hidden.append(&mut leads.missing);
            if ends || !leads.found.is_empty() || leads.is_module {
                leads.missing = hidden;
                leads.merge();
                return Ok(leads);
            }
        }
        if hidden.is_empty() {
            hidden.push(Missing {
                gap: at.gap(GapReason::UnresolvedName, Some(path.written.clone())),
                outside: None,
            });
        }
        Ok(Leads {
            missing: hidden,
            ..Leads::default()
        })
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
            NameGround::Import | NameGround::Glob => (true, Sees::OfferedFirst),
        };
        let sought = Sought {
            name: &candidate.name,
            wanted,
            across_languages,
            sees,
        };
        let mut leads = if candidate.ground == NameGround::SameFile {
            self.in_own_file(candidate, at, wanted)?
        } else {
            let room = self.enter(&candidate.module, at, sought, followed)?;
            let has_to_be_there = match candidate.ground {
                NameGround::Import => true,
                NameGround::Glob => !room.is_there,
                NameGround::SameFile | NameGround::SameModule | NameGround::Ambient => false,
            };
            if room.leads.is_silent() && (has_to_be_there || room.hides.is_some()) {
                Leads::lacking(room.lacking(at, &candidate.name))
            } else {
                room.leads
            }
        };
        let was_cut = leads
            .missing
            .iter()
            .any(|missing| missing.gap.reason == GapReason::SeveralTargets);
        for lead in &mut leads.found {
            let ground = StepKind::from(candidate.ground);
            let mut way = Trail::of(self.step(at, ground, Some(&lead.row), Origin::Declared));
            way.conditions.extend(candidate.conditions.iter().cloned());
            lead.trail = way.then(std::mem::take(&mut lead.trail));
        }
        Ok(Outcome {
            leads,
            ends: was_cut || candidate.ground == NameGround::Import,
        })
    }

    /// What the file of the name declares itself.
    fn in_own_file(
        &self,
        candidate: &Candidate,
        at: &Spot,
        wanted: Wanted,
    ) -> Result<Leads, EngineError> {
        let Some(facts) = self.lookups.facts(&at.file)? else {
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
        for declaration in &facts.declarations {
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
                row.filter(|row| is_meant(row, &candidate.module, &modules))
                    .map(declared_here),
            );
        }
        if leads.found.is_empty()
            && let Some(reason) = self.lookups.hides(&at.file)?
        {
            leads.missing.push(Missing {
                gap: at.gap(reason, Some(candidate.name.clone())),
                outside: None,
            });
        }
        Ok(leads)
    }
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
