//! What stands around the definitions that a question names.

use std::cell::Cell;

use yw_code_model::answer::{
    Answer, Continuation, Cursor, Exploration, Found, FoundBy, Node, Resumption, Root, ViewSide,
};
use yw_code_model::digest::{Digest, Digester, digest_of_rows};
use yw_code_model::gaps::{Gap, StopReason};
use yw_code_model::reader::{Budget, GraphReader, SymbolId};

use crate::engine::Engine;
use crate::error::EngineError;
use crate::fates::Fate;
use crate::federation::Beside;
use crate::limits::Limits;
use crate::question::Question;
use crate::roots::Starts;
use crate::route::{tell_path, unfinished};
use crate::telling::{Ending, MOST_VISITED, Patience, Piece, Telling, Told, length};
use crate::views::{Sight, Views};
use crate::walk::{Walk, Way};

/// A budget that never ends, for work that has bounds of its own.
pub(crate) struct Unlimited;

impl Budget for Unlimited {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

/// What an answer is bound to, so that a next part is one of the same answer.
pub(crate) struct Bound {
    pub snapshots: Vec<Digest>,
    pub question: Digest,
    pub scope: Digest,
}

impl Bound {
    /// Where to go on.
    pub fn resume(&self, more: Option<&Continuation>) -> Result<Cursor, EngineError> {
        let Some(more) = more else {
            return Ok(Cursor { nodes: 0, links: 0 });
        };
        Ok(more.resume(&self.snapshots, self.question, self.scope)?)
    }

    pub fn seal(&self, cursor: Cursor) -> Result<Continuation, EngineError> {
        Ok(Continuation::seal(&Resumption {
            snapshots: self.snapshots.clone(),
            question: self.question,
            scope: self.scope,
            cursor,
        })?)
    }

    /// How long an answer is around its result at most.
    pub fn length_around<T: serde::Serialize>(
        &self,
        mut answer: Answer<T>,
    ) -> Result<usize, EngineError> {
        /// The names of the parts of an answer that are left out while they are empty.
        const NAMES: usize = 128;
        answer.stop(Some(StopReason::Depth));
        answer.more = Some(self.seal(Cursor {
            nodes: u32::MAX,
            links: u32::MAX,
        })?);
        Ok(length(&answer).saturating_add(NAMES))
    }
}

impl<R: GraphReader + ?Sized> Engine<'_, R> {
    /// What stands around the definitions that a question names: who uses them and what they use,
    /// what fulfils them and what they fulfil, the tests that reach them, and the ways between
    /// them. `more_roots` are definitions that the caller found by other means. An answer that a
    /// limit ended goes on with the continuation that it gives.
    ///
    /// Where a name fits several definitions they are told as a choice, and nothing is said of what
    /// stands around them.
    ///
    /// # Errors
    /// [`EngineError`] when the continuation is not one of this question over this snapshot, or the
    /// question could not be answered.
    pub fn explore(
        &self,
        question: &Question,
        more_roots: &[(SymbolId, FoundBy)],
        limits: &Limits,
        more: Option<&Continuation>,
    ) -> Result<Answer<Exploration>, EngineError> {
        self.explore_within(question, more_roots, limits, more, MOST_VISITED)
    }

    /// The same, where the walk as a whole goes to at most so many definitions.
    pub(crate) fn explore_within(
        &self,
        question: &Question,
        more_roots: &[(SymbolId, FoundBy)],
        limits: &Limits,
        more: Option<&Continuation>,
        most: usize,
    ) -> Result<Answer<Exploration>, EngineError> {
        self.explore_beside(
            &Beside::default(),
            (question, more_roots),
            limits,
            more,
            most,
        )
    }

    /// The same, where the walk goes on into other repositories.
    pub(crate) fn explore_beside(
        &self,
        beside: &Beside<'_, R>,
        (question, more_roots): (&Question, &[(SymbolId, FoundBy)]),
        limits: &Limits,
        more: Option<&Continuation>,
        most: usize,
    ) -> Result<Answer<Exploration>, EngineError> {
        let locating = self.question();
        let answer = |result, found| {
            let mut answer = locating.answer(result, found);
            answer.restricted = self.is_restricted();
            answer.also = beside.versions();
            answer
        };
        let starts = match locating.starts(question, more_roots) {
            // Before the starts are known there is nothing that a next part could go on with.
            Err(EngineError::Stopped(reason)) => {
                let mut answer = answer(Exploration::default(), Found::No);
                answer.stop(Some(reason));
                return Ok(answer);
            }
            starts => starts?,
        };
        let bound = Bound {
            snapshots: beside.snapshots([self.reader().version()]),
            question: beside.asked(digest_of(question, &starts, more_roots, limits)?),
            scope: self.scope(),
        };
        let from = bound.resume(more)?;

        let has_begun = Cell::new(false);
        let patience = Patience::new(self.budget(), &has_begun);
        let views = Views::new(self.reader(), &beside.readers, &patience, ViewSide::After)?;
        let sight = Sight::home(&views);
        let pairs = pairs_of(sight, &starts);
        let nothing = answer(Exploration::default(), starts.found);
        // The word that a search has not come to its end stands beside the sequence.
        let unfinished_length = pairs
            .iter()
            .map(|(_, from, _, to)| length(&unfinished(from, to)) + length(from) + length(to))
            .max()
            .unwrap_or(0);
        let size = bound.length_around(nothing)? + unfinished_length;
        let mut telling = Telling::new(*limits, most, from, size, &has_begun);
        let mut searching = None;
        let gaps = beside.gaps();
        let walked = tell_all(sight, &mut telling, (&starts, gaps), &pairs, &mut searching);
        let Ending { reason, next } = telling.ending(walked)?;

        let mut part = telling.part;
        if let Some((_, from, _, to)) = searching.and_then(|pair: usize| pairs.get(pair)) {
            part.paths.push(unfinished(from, to));
            for node in [from, to] {
                part.nodes.insert(node.key.clone(), node.clone());
            }
        }
        part.sort();
        let result = Exploration {
            nodes: part.sorted_nodes(),
            roots: part.roots,
            links: part.links.into_iter().map(|one| one.link).collect(),
            implementations: part.implementations,
            tests: part.tests,
            paths: part.paths,
            ..Exploration::default()
        };
        let mut answer = answer(result, starts.found);
        answer.add_gaps(part.gaps);
        answer.stop(reason);
        answer.more = next.map(|cursor| bound.seal(cursor)).transpose()?;
        Ok(answer)
    }
}

/// Two definitions between which a way is looked for: the numbers of their starts and their nodes.
type Pair = (usize, Node, usize, Node);

/// Every two definitions that names of the question mean alone.
fn pairs_of<R: GraphReader + ?Sized>(sight: Sight<'_, R>, starts: &Starts) -> Vec<Pair> {
    let alone: Vec<(usize, Node)> = (0..)
        .zip(&starts.all)
        .filter(|(_, start)| start.is_alone)
        .map(|(number, start)| (number, sight.node(&start.row)))
        .collect();
    let mut pairs = Vec::new();
    let mut rest = alone.as_slice();
    while let Some(((number, node), others)) = rest.split_first() {
        for (other, to) in others {
            pairs.push((*number, node.clone(), *other, to.clone()));
        }
        rest = others;
    }
    pairs
}

fn tell_all<R: GraphReader + ?Sized>(
    sight: Sight<'_, R>,
    telling: &mut Telling<'_>,
    (starts, mut gaps): (&Starts, Vec<Gap>),
    pairs: &[Pair],
    searching: &mut Option<usize>,
) -> Result<(), EngineError> {
    gaps.extend(sight.view.all_signed(starts.gaps.clone()));
    telling.tell(Piece::gaps(gaps))?;
    for start in &starts.all {
        let node = sight.node(&start.row);
        let root = Root {
            address: node.address.clone(),
            found_by: start.found_by,
        };
        telling.tell(Piece::of(Told::Root(root), vec![node]))?;
    }
    if starts.is_cut {
        telling.note(StopReason::Nodes);
    }
    telling.finish();
    for (number, (from, _, to, _)) in (0..).zip(pairs) {
        let (Some(from), Some(to)) = (starts.all.get(*from), starts.all.get(*to)) else {
            continue;
        };
        *searching = Some(number);
        tell_path(sight, telling, &from.row, &to.row)?;
        *searching = None;
    }
    let fate_of = |_, _: &_, _: &_| Ok(Fate::Same);
    let mut walk = Walk::new(telling, &fate_of);
    for start in starts.all.iter().filter(|start| start.is_meant) {
        walk.start(sight, &start.row, Way::Inwards);
        walk.start(sight, &start.row, Way::Outwards);
    }
    walk.run()
}

/// The digest of everything that decides what an answer holds, how much of it one part holds apart.
fn digest_of(
    question: &Question,
    starts: &Starts,
    more_roots: &[(SymbolId, FoundBy)],
    limits: &Limits,
) -> Result<Digest, EngineError> {
    let mut digester = Digester::new();
    digester
        .part(question.text().as_bytes())
        .number(limits.depth().into());
    // Ids of rows are of one store only, and the order of the roots is of the answer.
    for (number, (symbol, found_by)) in (0_u64..).zip(more_roots) {
        let start = starts.all.iter().find(|start| start.row.id() == *symbol);
        let place = start.map(|start| {
            let row = &start.row;
            (&row.file.path, &row.qualified, row.declaration.site)
        });
        let row = digest_of_rows([(place, found_by)])?;
        digester.number(number).part(row.as_bytes());
    }
    Ok(digester.finish())
}
