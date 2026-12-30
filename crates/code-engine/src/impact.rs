//! What a change reaches.

use std::cell::Cell;

use yw_code_model::answer::{Answer, Continuation, Found, Impact, Requested, ViewSide};
use yw_code_model::digest::{Digester, digest_of_rows};
use yw_code_model::reader::{GraphReader, ReferenceRow, SymbolId};

use crate::changes::{Comparison, elsewhere};
use crate::delta::Delta;
use crate::engine::Engine;
use crate::error::EngineError;
use crate::evaluation::Evaluation;
use crate::explore::{Bound, Unlimited};
use crate::limits::Limits;
use crate::telling::{Ending, MOST_VISITED, Patience, Piece, Telling, Told};
use crate::view::View;
use crate::walk::{IsBroken, Walk, Way};

/// What changed between two states of a repository, and who depends on it. Who used what is gone or
/// other now is found in the state before the change, and who uses what is new in the state after
/// it. An answer that a limit ended goes on with the continuation that it gives.
///
/// # Errors
/// [`EngineError`] when the continuation is not one of this change, or the question could not be
/// answered.
pub fn impact<R: GraphReader + ?Sized>(
    before: &Engine<'_, R>,
    after: &Engine<'_, R>,
    delta: &Delta,
    limits: &Limits,
    more: Option<&Continuation>,
) -> Result<Answer<Impact>, EngineError> {
    let versions = (before.reader().version(), after.reader().version());
    let mut question = Digester::new();
    question
        .part(digest_of_rows([delta])?.as_bytes())
        .number(limits.depth().into());
    let mut scope = Digester::new();
    scope
        .part(before.scope().as_bytes())
        .part(after.scope().as_bytes());
    let bound = Bound {
        snapshots: vec![versions.0.snapshot, versions.1.snapshot],
        question: question.finish(),
        scope: scope.finish(),
    };
    let from = bound.resume(more)?;

    // The comparison is bounded by the delta, and without it there is no answer to begin.
    let old = Evaluation::new(before.reader(), &Unlimited);
    let new = Evaluation::new(after.reader(), &Unlimited);
    let comparison = Comparison::of(&old, &new, delta)?;
    let found = if comparison.all.is_empty() {
        Found::No
    } else {
        Found::Yes
    };
    let answer = |result: Impact| {
        let actual = versions.1.clone();
        Answer::new(Requested::Version(actual.clone()), actual, found, result)
    };
    let nothing = Impact {
        before: versions.0.clone(),
        after: versions.1.clone(),
        changes: Vec::new(),
        nodes: Vec::new(),
        consumers: Vec::new(),
        implementations: Vec::new(),
        tests: Vec::new(),
        fragments: Vec::new(),
    };

    let has_begun = Cell::new(false);
    let patience = (
        Patience::new(before.budget(), &has_begun),
        Patience::new(after.budget(), &has_begun),
    );
    let views = (
        View::new(before, &patience.0, ViewSide::Before)?,
        View::new(after, &patience.1, ViewSide::After)?,
    );
    let gone = elsewhere(&comparison.all);
    let is_broken = |side: ViewSide, target: SymbolId, reference: &ReferenceRow| {
        if side == ViewSide::After || !gone.contains(&target) {
            return Ok(false);
        }
        let engines = (&views.0.engine, &views.1.engine);
        let now = comparison.use_after(&engines.0.question(), &engines.1.question(), reference)?;
        let Some(now) = now else {
            return Ok(false);
        };
        let resolution = engines.1.target_of(now.id())?;
        Ok(resolution.targets.is_empty() && resolution.outside.is_empty())
    };
    let size = bound.length_around(answer(nothing.clone()))?;
    let mut telling = Telling::new(*limits, MOST_VISITED, from, size, &has_begun);
    let walked = tell_all((&views.0, &views.1), &mut telling, &comparison, &is_broken);
    let Ending { reason, next } = telling.ending(walked)?;

    let mut part = telling.part;
    part.sort();
    let mut answer = answer(Impact {
        nodes: part.sorted_nodes(),
        changes: part.changes,
        consumers: part.links,
        implementations: part
            .implementations
            .into_iter()
            .map(|(one, _)| one)
            .collect(),
        tests: part.tests,
        ..nothing
    });
    answer.add_gaps(part.gaps);
    answer.stop(reason);
    answer.more = next.map(|cursor| bound.seal(cursor)).transpose()?;
    Ok(answer)
}

fn tell_all<R: GraphReader + ?Sized>(
    (before, after): (&View<'_, R>, &View<'_, R>),
    telling: &mut Telling<'_>,
    comparison: &Comparison,
    is_broken: &IsBroken<'_>,
) -> Result<(), EngineError> {
    for gap in &comparison.gaps {
        telling.tell(Piece::gaps(vec![gap.clone()]))?;
    }
    for altered in &comparison.all {
        let old = altered.before.iter().map(|row| before.node(row));
        let new = altered.after.iter().map(|row| after.node(row));
        let change = Told::Change(Box::new(altered.change.clone()));
        telling.tell(Piece::of(change, old.chain(new).collect()))?;
    }
    telling.finish();
    let mut walk = Walk::new(telling, is_broken);
    for altered in &comparison.all {
        match (&altered.before, &altered.after) {
            (Some(old), _) => walk.start(before, old, Way::Inwards),
            (None, Some(new)) => walk.start(after, new, Way::Inwards),
            (None, None) => {}
        }
    }
    walk.run()
}
