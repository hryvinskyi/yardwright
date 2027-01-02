//! Whether a function calls another one, and everything that may run there.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use yw_code_model::digest::{Digest, Digester};
use yw_code_model::evidence::Confidence;
use yw_code_model::facts::{
    Declaration, FileFacts, GrammarVersion, LocalId, Reference, ReferenceRole, Target,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{
    DeclarationRow, GraphReader, ReadError, ReferenceId, Resolution, SourceFile, SymbolId, Used,
};
use yw_code_model::touched::names_of;

use crate::address::Address;
use crate::found::{Doubt, Found, Ground};
use crate::in_file::definition_of;
use crate::proof::{Level, Place, Proof, Rules};
use crate::resolver::{Asked, Ended, Resolver, read_file};

/// One of the two addresses of a question whether one reaches the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    From,
    To,
}

/// Whether one function reaches another definition by a call of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// It does, and the proof is of all that its calls may run.
    Here {
        from: Place,
        to: Place,
        proof: Proof,
    },
    /// Both are there, and no call in the first one leads to the other.
    NoCall { from: Place, to: Place },
    /// It is not known where one of its calls leads that may be meant.
    Unsure(Doubt),
    /// One of the two is not found, or not for sure.
    Lost { end: End, found: Found },
    /// One of the two is no code that calls, or none that can be called.
    NotCode { end: End, place: Place },
}

/// An answer with all that it rests on. It holds until one of these changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReachLookup {
    pub found: Reach,
    pub grounds: BTreeSet<Ground>,
}

/// A definition that an address led to.
struct Standing {
    file: Arc<SourceFile>,
    facts: Arc<FileFacts>,
    id: LocalId,
    place: Place,
}

impl Standing {
    fn declaration(&self) -> Option<&Declaration> {
        self.facts.declaration(self.id)
    }

    fn symbol(&self) -> SymbolId {
        SymbolId {
            file: self.file.id,
            local: self.id,
        }
    }
}

/// What the calls of one function may run, call by call.
#[derive(Default)]
struct Calls {
    /// The digest of what each call that leads to the other definition may run, in the order of the text.
    leading: Vec<Digest>,
    grammars: BTreeSet<GrammarVersion>,
    /// The first thing that is not known of a call which may lead there.
    doubt: Option<GapReason>,
}

impl<R: GraphReader + ?Sized> Resolver<'_, R> {
    /// Whether the function of the first address calls what the second one names, directly and not through
    /// others. The readings and the package are those of [`Resolver::look_up`].
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn reaches(
        &self,
        from: &[Address],
        to: &[Address],
        package: Option<&str>,
    ) -> Result<ReachLookup, ReadError> {
        let mut asked = Asked {
            grounds: BTreeSet::new(),
            level: None,
            package,
        };
        let found = match self.reach(from, to, &mut asked) {
            Ok(found) => found,
            Err(Ended::Unfinished) => Reach::Unsure(Doubt::NotFinished),
            Err(Ended::Failed(error)) => return Err(error),
        };
        Ok(ReachLookup {
            found,
            grounds: asked.grounds,
        })
    }

    fn reach(
        &self,
        from: &[Address],
        to: &[Address],
        asked: &mut Asked<'_>,
    ) -> Result<Reach, Ended> {
        let from = match self.standing(from, End::From, asked)? {
            Ok(standing) => standing,
            Err(reach) => return Ok(reach),
        };
        let to = match self.standing(to, End::To, asked)? {
            Ok(standing) => standing,
            Err(reach) => return Ok(reach),
        };
        let (Some(caller), Some(called)) = (from.declaration(), to.declaration()) else {
            return Err(Ended::Failed(ReadError::Gone));
        };
        if !caller.kind.is_function() {
            return Ok(Reach::NotCode {
                end: End::From,
                place: from.place,
            });
        }
        let mut calls = self.calls(&from, &to, &called.name, asked)?;
        if calls.leading.is_empty() {
            calls.doubt = calls.doubt.or_else(|| unread_call(&from.facts, caller));
        }
        if let Some(reason) = calls.doubt {
            return Ok(Reach::Unsure(Doubt::Unproven(reason)));
        }
        if calls.leading.is_empty() {
            return Ok(Reach::NoCall {
                from: from.place,
                to: to.place,
            });
        }
        let mut digester = Digester::new();
        digester.part(definition_of(caller).as_bytes());
        for call in &calls.leading {
            digester.part(call.as_bytes());
        }
        Ok(Reach::Here {
            proof: Proof {
                level: Level::Behaviour,
                digest: digester.finish(),
                rules: Rules::of_calls(&calls.grammars),
            },
            from: from.place,
            to: to.place,
        })
    }

    fn standing(
        &self,
        readings: &[Address],
        end: End,
        asked: &mut Asked<'_>,
    ) -> Result<Result<Standing, Reach>, Ended> {
        let lookup = self.look_up(readings, asked.package, Some(Level::Exists))?;
        asked.grounds.extend(lookup.grounds);
        let place = match lookup.found {
            Found::Here(located) => located.place,
            found @ (Found::Gone(_) | Found::Unsure(_) | Found::Nothing) => {
                return Ok(Err(Reach::Lost { end, found }));
            }
        };
        let Some(symbol) = &place.symbol else {
            return Ok(Err(Reach::NotCode { end, place }));
        };
        let Some((file, facts)) = self.facts(&place.path, asked)? else {
            return Err(Ended::Failed(ReadError::Gone));
        };
        let id = read_file(&file, &facts)
            .of_full_name(symbol)
            .next()
            .map(|one| one.id);
        let id = id.ok_or(ReadError::Gone)?;
        Ok(Ok(Standing {
            file,
            facts,
            id,
            place,
        }))
    }

    fn calls(
        &self,
        from: &Standing,
        to: &Standing,
        name: &str,
        asked: &mut Asked<'_>,
    ) -> Result<Calls, Ended> {
        let mut calls = Calls::default();
        calls.grammars.insert(from.facts.grammar.clone());
        for reference in &from.facts.references {
            if !uses(reference.role) || !stands_within(&from.facts, reference.source, from.id) {
                continue;
            }
            if !may_name(&from.facts, reference, name) {
                continue;
            }
            let resolution = self.engine.target_of(ReferenceId {
                file: from.file.id,
                local: reference.id,
            })?;
            let used = resolution.used.iter().cloned().map(Ground::Code);
            asked.grounds.extend(used);
            if let Some(reason) = doubt_of(&resolution) {
                calls.doubt = calls.doubt.or(Some(reason));
                continue;
            }
            let may_run = self.may_run(&resolution, asked)?;
            if may_run.iter().any(|row| row.id() == to.symbol()) {
                calls
                    .leading
                    .push(self.digest_of_all(&may_run, &mut calls.grammars, asked)?);
            }
        }
        Ok(calls)
    }

    /// What a call leads to and everything that may run in the place of it, tests apart.
    fn may_run(
        &self,
        resolution: &Resolution,
        asked: &mut Asked<'_>,
    ) -> Result<Vec<DeclarationRow>, Ended> {
        let mut all: Vec<DeclarationRow> = Vec::new();
        for target in &resolution.targets {
            let row = self.graph.declaration(target.symbol)?;
            all.push(row.ok_or(ReadError::Gone)?);
            let (others, used) = self.engine.implementations_with_grounds(target.symbol)?;
            asked.grounds.extend(used.into_iter().map(Ground::Code));
            let others = others.into_iter().filter(|one| !one.test);
            all.extend(others.map(|one| one.declaration));
        }
        all.sort_by_key(DeclarationRow::id);
        all.dedup_by_key(|row| row.id());
        Ok(all)
    }

    /// The digest of definitions by what they are called and what they say, wherever their files are.
    fn digest_of_all(
        &self,
        rows: &[DeclarationRow],
        grammars: &mut BTreeSet<GrammarVersion>,
        asked: &mut Asked<'_>,
    ) -> Result<Digest, Ended> {
        let mut all = Vec::new();
        for row in rows {
            let path = &row.file.path;
            asked.grounds.insert(Ground::Code(Used::File(path.clone())));
            let facts = self.facts_of(row.file.id)?;
            grammars.insert(facts.grammar.clone());
            let located = read_file(&row.file, &facts).located(&row.declaration, None);
            let Ok(proof) = located.proof else {
                return Err(Ended::Unfinished);
            };
            all.push((row.qualified.as_str(), proof.digest));
        }
        all.sort_unstable();
        let mut digester = Digester::new();
        for (name, digest) in all {
            digester.part(name.as_bytes());
            digester.part(digest.as_bytes());
        }
        Ok(digester.finish())
    }
}

/// Whether something is called there, or taken to be called later.
const fn uses(role: ReferenceRole) -> bool {
    match role {
        ReferenceRole::Call
        | ReferenceRole::Value
        | ReferenceRole::Field
        | ReferenceRole::Macro => true,
        ReferenceRole::Type | ReferenceRole::Import | ReferenceRole::Supertype => false,
    }
}

/// Whether a declaration is another one or stands inside it.
fn stands_within(facts: &FileFacts, mut inner: Option<LocalId>, outer: LocalId) -> bool {
    while let Some(id) = inner {
        if id == outer {
            return true;
        }
        // What holds a declaration stands before it, so that this ends for facts nobody checked.
        let above = facts.declaration(id).and_then(|one| one.container);
        inner = above.filter(|next| *next < id);
    }
    false
}

/// Whether a use may mean something of this name, which an import of the file may call otherwise.
fn may_name(facts: &FileFacts, reference: &Reference, name: &str) -> bool {
    reference.name == name
        || facts.imports.iter().any(|import| {
            import.name.as_deref() == Some(&reference.name) && names_of(&import.path).contains(name)
        })
}

/// Why a function may call more than its references say: a name that only the running program knows, or a
/// macro that nobody expanded.
fn unread_call(facts: &FileFacts, caller: &Declaration) -> Option<GapReason> {
    let is_dynamic = facts
        .references
        .iter()
        .any(|one| one.target == Target::Dynamic && stands_within(facts, one.source, caller.id));
    if is_dynamic {
        return Some(GapReason::DynamicName);
    }
    let is_inside = |gap: &&Gap| {
        let at = gap.site.map(|site| site.span.start);
        at.is_some_and(|at| caller.extent.start <= at && at < caller.extent.end)
    };
    let mut gaps = facts.gaps.iter().filter(is_inside).map(|gap| gap.reason);
    gaps.find(|reason| matches!(reason, GapReason::DynamicName | GapReason::MacroCall))
}

/// What is not known of where a use leads. That it leads to a library is known well enough.
fn doubt_of(resolution: &Resolution) -> Option<GapReason> {
    let is_outside = resolution.targets.is_empty() && !resolution.outside.is_empty();
    let is_told = |gap: &&Gap| !(is_outside && gap.reason == GapReason::ExternalPackage);
    if let Some(gap) = resolution.gaps.iter().find(is_told) {
        return Some(gap.reason);
    }
    let mut targets = resolution.targets.iter();
    targets
        .any(|target| target.confidence == Confidence::Possible)
        .then_some(GapReason::NotStated)
}
