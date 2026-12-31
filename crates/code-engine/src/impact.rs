//! What a change reaches.

use std::cell::Cell;

use yw_code_model::answer::{Answer, Continuation, Found, Impact, Requested, ViewSide};
use yw_code_model::digest::{Digester, digest_of_rows};
use yw_code_model::gaps::Gap;
use yw_code_model::reader::{DeclarationRow, GraphReader};

use crate::changes::Comparison;
use crate::delta::Delta;
use crate::engine::Engine;
use crate::error::EngineError;
use crate::explore::Bound;
use crate::fates::{FateOf, Fates};
use crate::federation::Beside;
use crate::limits::Limits;
use crate::needs;
use crate::telling::{Ending, MOST_VISITED, Patience, Piece, Telling, Told};
use crate::view::Joint;
use crate::views::{Sight, Views};
use crate::walk::{Walk, Way};
use crate::wires;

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
    impact_beside(&Beside::default(), (before, after), delta, limits, more)
}

/// The same, where the walk goes on into other repositories, which are the same before and after.
pub(crate) fn impact_beside<R: GraphReader + ?Sized>(
    beside: &Beside<'_, R>,
    (before, after): (&Engine<'_, R>, &Engine<'_, R>),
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
        snapshots: beside.snapshots([versions.0, versions.1]),
        question: beside.asked(question.finish()),
        scope: scope.finish(),
    };
    let from = bound.resume(more)?;

    let answer = |found: Found, result: Impact| {
        let actual = versions.1.clone();
        let mut answer = Answer::new(Requested::Version(actual.clone()), actual, found, result);
        answer.restricted = before.is_restricted() || after.is_restricted();
        answer.also = beside.versions();
        answer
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
    let comparison = match Comparison::of(before, after, delta) {
        // This part tells nothing, so that a next one goes on where this one was to begin.
        Err(EngineError::Stopped(reason)) => {
            let mut answer = answer(Found::No, nothing);
            answer.stop(Some(reason));
            answer.more = more.cloned();
            return Ok(answer);
        }
        comparison => comparison?,
    };
    let found = if comparison.all.is_empty() {
        Found::No
    } else {
        Found::Yes
    };

    let has_begun = Cell::new(false);
    let patience = (
        Patience::new(before.budget(), &has_begun),
        Patience::new(after.budget(), &has_begun),
    );
    let views = (
        Views::new(
            before.reader(),
            &beside.readers,
            &patience.0,
            ViewSide::Before,
        )?,
        Views::new(
            after.reader(),
            &beside.readers,
            &patience.1,
            ViewSide::After,
        )?,
    );
    let fates = Fates::new((&views.0, &views.1), (&comparison, delta));
    let fate_of = |side, target: &DeclarationRow, joint: &Joint| fates.of(side, target, joint);
    let size = bound.length_around(answer(found, nothing.clone()))?;
    let mut telling = Telling::new(*limits, MOST_VISITED, from, size, &has_begun);
    let sights = (Sight::home(&views.0), Sight::home(&views.1));
    let gaps = beside.gaps();
    let walked = tell_all(sights, &mut telling, (&comparison, delta, gaps), &fate_of);
    let Ending { reason, next } = telling.ending(walked)?;

    let mut part = telling.part;
    part.sort();
    let mut answer = answer(
        found,
        Impact {
            nodes: part.sorted_nodes(),
            changes: part.changes,
            consumers: part.links,
            implementations: part.implementations,
            tests: part.tests,
            ..nothing
        },
    );
    answer.add_gaps(part.gaps);
    answer.stop(reason);
    answer.more = next.map(|cursor| bound.seal(cursor)).transpose()?;
    Ok(answer)
}

fn tell_all<R: GraphReader + ?Sized>(
    (before, after): (Sight<'_, R>, Sight<'_, R>),
    telling: &mut Telling<'_>,
    (comparison, delta, gaps): (&Comparison, &Delta, Vec<Gap>),
    fate_of: &FateOf<'_>,
) -> Result<(), EngineError> {
    let own = comparison.gaps.iter().cloned();
    for gap in gaps
        .into_iter()
        .chain(own.map(|gap| after.view.signed(gap)))
    {
        telling.tell(Piece::gaps(vec![gap]))?;
    }
    for altered in &comparison.all {
        let old = altered.before.iter().map(|row| before.node(row));
        let new = altered.after.iter().map(|row| after.node(row));
        let change = Told::Change(Box::new(altered.change.clone()));
        telling.tell(Piece::of(change, old.chain(new).collect()))?;
    }
    telling.finish();
    needs::tell((before.view, after.view), delta, telling)?;
    wires::tell((before, after), delta, telling)?;
    let mut walk = Walk::new(telling, fate_of);
    for altered in &comparison.all {
        match (&altered.before, &altered.after) {
            (Some(old), _) => walk.start(before, old, Way::Inwards),
            (None, Some(new)) => walk.start(after, new, Way::Inwards),
            (None, None) => {}
        }
    }
    for end in comparison.closed.ends.values() {
        walk.start(before, end, Way::Through);
    }
    walk.run()
}
