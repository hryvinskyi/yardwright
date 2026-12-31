//! What a package offers to the repositories that are built from it.

use std::sync::Arc;

use yw_code_model::digest::Digest;
use yw_code_model::facts::{Condition, FileModule, ModuleRef, ReferenceRole, Visibility};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Language;
use yw_code_model::packages::Package;
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::{DeclarationRow, FileId, GraphReader, SourceFile};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::modules::{Followed, Sees, Sought, declared_here, share_modules};
use crate::packages::{modules_in, own_packages};
use crate::shadows::{Member, Side};
use crate::trail::{Lead, Leads, Missing};
use crate::values::DeclaredType;
use crate::view::View;
use crate::wanted::Wanted;

/// What the user of a package looks for in it.
pub(crate) struct Wish<'w> {
    /// The name; that of a type and of its member with `::` between them.
    pub name: &'w str,
    /// The module as the user names it, where that is known.
    pub module: Option<&'w ModuleRef>,
    /// The segments of that path, and those behind the name of the package.
    pub path: Vec<String>,
    pub rest: Vec<String>,
    pub wanted: Wanted,
    pub role: ReferenceRole,
    /// What the member is taken of, if it is one.
    pub of: Option<Side>,
    pub language: &'w Language,
}

/// What a package has under a name that others can use.
#[derive(Default)]
pub(crate) struct Offered {
    /// The definitions, each with what leaves a doubt that the name leads to it.
    pub found: Vec<(Arc<DeclarationRow>, Vec<Gap>)>,
    /// Why there may be one though none was found.
    pub lacking: Vec<Gap>,
}

impl<R: GraphReader + ?Sized> View<'_, R> {
    /// The definitions of a package of this repository that a wish of another one leads to.
    pub fn offered(&self, package: &Package, wish: &Wish<'_>) -> Result<Offered, EngineError> {
        let at = from_outside(package, wish.language);
        let question = self.engine.question();
        let is_of_it = |row: &DeclarationRow| {
            let own = own_packages(&self.packages, &row.file.path);
            own.iter().any(|one| one.manifest == package.manifest)
        };
        let (mut leads, mut hides) = match wish.module {
            Some(module) => question.wished(package, module, wish, &at)?,
            None => (question.anywhere(wish, is_of_it, &at)?, None),
        };
        leads.merge();
        // By the name of a namespace alone, any package of the repository could be meant.
        if matches!(wish.module, Some(ModuleRef::Named(_))) {
            leads.found.retain(|lead| is_of_it(&lead.row));
        }
        let had_some = !leads.found.is_empty();
        leads
            .found
            .retain(|lead| lead.row.declaration.visibility == Visibility::Public);
        let mut shared: Vec<Gap> = leads.missing.iter().map(|one| one.gap.clone()).collect();
        shared.extend(hides.take());
        if leads.found.is_empty() {
            // A name that is there and is not for others is not what they mean.
            shared.retain(|gap| !had_some && gap.reason != GapReason::UnresolvedName);
            return Ok(Offered {
                found: Vec::new(),
                lacking: shared,
            });
        }
        if leads.found.len() > 1 {
            shared.push(at.gap(GapReason::SeveralTargets, Some(wish.name.to_owned())));
        }
        let found = leads.found.into_iter();
        Ok(Offered {
            found: found
                .map(|lead| {
                    let mut gaps = shared.clone();
                    gaps.extend(doubts_of(&lead, wish.role, &at));
                    (lead.row, gaps)
                })
                .collect(),
            lacking: Vec::new(),
        })
    }
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Where a name leads that is looked for in a module of a package, and why the module may hold
    /// more than is known of it.
    fn wished(
        &self,
        package: &Package,
        module: &ModuleRef,
        wish: &Wish<'_>,
        at: &Spot,
    ) -> Result<(Leads, Option<Gap>), EngineError> {
        let mut modules: Vec<FileModule> = Vec::new();
        if let ModuleRef::Named(path) = module {
            modules.push(FileModule::Named(path.clone()));
        }
        // Without a path the package as a whole is meant, which is no definition.
        if !wish.path.is_empty() {
            modules.extend(modules_in(package, &wish.path, &wish.rest));
        }
        let (holder, name) = match wish.name.split_once("::") {
            Some((holder, name)) => (Some(holder), name),
            None => (None, wish.name),
        };
        // Of a member of a member it is not known what it is taken of.
        if name.contains("::") {
            return Ok((Leads::default(), None));
        }
        let first = Sought {
            name: holder.unwrap_or(name),
            wanted: match holder {
                Some(_) => Wanted::Type,
                None => wish.wanted.in_module(),
            },
            across_languages: true,
            sees: Sees::OfferedOnly,
        };
        let mut leads = Leads::default();
        let mut hides = None;
        for module in &modules {
            let room = self.look_in(module, at, first, &mut Followed::default())?;
            let is_there = room.is_there || !room.leads.is_silent();
            leads = room.leads;
            hides = room.hides;
            if is_there {
                break;
            }
        }
        if holder.is_none() {
            return Ok((leads, hides));
        }
        let sought = Member {
            name,
            wanted: wish.wanted,
            of: wish.of.unwrap_or(Side::Object),
        };
        let types = leads.in_doubt(at);
        let mut members = Leads {
            missing: types.missing,
            ..Leads::default()
        };
        let is_offered = |lead: &Lead| lead.row.declaration.visibility == Visibility::Public;
        for lead in types.found.into_iter().filter(is_offered) {
            let of = DeclaredType::bare(lead.row);
            members.join(self.nearest_of(&of, sought, at)?.behind(&lead.trail));
        }
        Ok((members, hides))
    }

    /// Everything in a package that has a name, wherever it stands.
    fn anywhere(
        &self,
        wish: &Wish<'_>,
        is_of_it: impl Fn(&DeclarationRow) -> bool,
        at: &Spot,
    ) -> Result<Leads, EngineError> {
        let named = self.lookups.named(wish.name, |row| {
            wish.wanted.may_mean(row)
                && share_modules(&row.file.language, wish.language)
                && is_of_it(row)
        })?;
        let mut leads = Leads {
            found: named.rows.into_iter().map(declared_here).collect(),
            ..Leads::default()
        };
        if named.cut {
            let gap = at.gap(GapReason::TooManyFacts, Some(wish.name.to_owned()));
            leads.missing.push(Missing::of(gap));
        }
        Ok(leads)
    }
}

/// A place outside of every module of the package, from which only what is offered is seen.
fn from_outside(package: &Package, language: &Language) -> Spot {
    Spot {
        file: Arc::new(SourceFile {
            id: FileId(u64::MAX),
            path: package.manifest.clone(),
            content: Digest::from_bytes([0; 32]),
            language: language.clone(),
            module: FileModule::Named(Vec::new()),
            conditions: Vec::new(),
        }),
        site: Site {
            span: Span::default(),
            place: Place { line: 1, column: 1 },
        },
    }
}

/// Everything on the way through the package that leaves a doubt.
fn doubts_of(lead: &Lead, role: ReferenceRole, at: &Spot) -> Vec<Gap> {
    let mut trail = lead.trail.clone();
    match role {
        ReferenceRole::Call | ReferenceRole::Supertype => trail.by_name_of(&lead.row),
        ReferenceRole::Type
        | ReferenceRole::Value
        | ReferenceRole::Field
        | ReferenceRole::Import
        | ReferenceRole::Macro => {}
    }
    let mut gaps: Vec<Gap> = trail.doubts().collect();
    if !trail.conditions.is_empty() {
        let conditions: Vec<&str> = trail.conditions.iter().map(Condition::as_str).collect();
        gaps.push(at.gap(GapReason::Conditional, Some(conditions.join(", "))));
    }
    gaps
}
