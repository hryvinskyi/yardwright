//! The shortest way of relations between two definitions.

use std::collections::BTreeMap;
use std::sync::Arc;

use yw_code_model::answer::{Found, Node, PathBetween};
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use crate::error::EngineError;
use crate::telling::{Piece, Telling, Told};
use crate::view::{Joint, Met, View};

/// How many of the things that leave a search open are told.
const MOST_OPEN: usize = 5;

/// What a search has reached from one of the two ends.
struct Reach {
    /// How each definition was come to: by which link, from which definition. None for the end.
    from: BTreeMap<SymbolId, Option<(Joint, SymbolId)>>,
    /// The definitions that were come to last.
    edge: Vec<Arc<DeclarationRow>>,
    /// How many links lead from the end to the edge.
    steps: u32,
}

/// How a search ended.
enum Searched {
    /// Both ends lead to this definition.
    Meet(SymbolId),
    Nowhere,
    Limit(StopReason),
}

/// Looks for the shortest way between two definitions and tells it, or that there is none, or that
/// it is not known whether there is one.
///
/// It goes from both ends at once, a whole step from one and then from the other. So the first
/// definition that both reach lies on a shortest way: a shorter one would have been met a step
/// earlier.
pub(crate) fn tell_path<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    telling: &mut Telling<'_>,
    from: &Arc<DeclarationRow>,
    to: &Arc<DeclarationRow>,
) -> Result<(), EngineError> {
    let mut ends = [Reach::of(from), Reach::of(to)];
    let mut open = Vec::new();
    let searched = search(view, telling, &mut ends, &mut open)?;
    let mut path = unfinished(&view.node(from), &view.node(to));
    let mut nodes = vec![view.node(from), view.node(to)];
    match searched {
        Searched::Meet(at) => {
            path.found = Found::Yes;
            open.clear();
            let [first, second] = ends;
            let mut way = first.way_to(at);
            way.reverse();
            way.extend(second.way_to(at));
            for (distance, joint) in (1..).zip(&way) {
                path.links.push(joint.link(distance));
                nodes.extend([joint.from.clone(), joint.to.clone()]);
            }
        }
        Searched::Nowhere if open.is_empty() => path.found = Found::No,
        Searched::Nowhere => {}
        Searched::Limit(reason) => telling.note(reason),
    }
    open.sort();
    open.truncate(MOST_OPEN);
    telling.tell(Piece {
        what: Told::Path(path),
        nodes,
        gaps: open,
    })?;
    telling.finish();
    Ok(())
}

/// What is said of two definitions while the search between them has not come to its end.
pub(crate) fn unfinished(from: &Node, to: &Node) -> PathBetween {
    PathBetween {
        from: from.key.clone(),
        to: to.key.clone(),
        found: Found::Incomplete,
        links: Vec::new(),
    }
}

fn search<R: GraphReader + ?Sized>(
    view: &View<'_, R>,
    telling: &mut Telling<'_>,
    ends: &mut [Reach; 2],
    open: &mut Vec<Gap>,
) -> Result<Searched, EngineError> {
    let mut visited = 0_usize;
    loop {
        let mut has_gone_on = false;
        for turn in [false, true] {
            let [first, second] = &mut *ends;
            let (own, other) = if turn {
                (second, &*first)
            } else {
                (first, &*second)
            };
            if own.steps >= telling.depth() {
                continue;
            }
            for row in std::mem::take(&mut own.edge) {
                visited += 1;
                if visited > telling.most() {
                    return Ok(Searched::Limit(StopReason::Nodes));
                }
                if let Some(meet) = own.go_on_from(view, telling, &row, other, open)? {
                    return Ok(Searched::Meet(meet));
                }
            }
            own.steps += 1;
            own.edge.sort_by_cached_key(|row| view.address(row));
            if own.edge.is_empty() {
                return Ok(Searched::Nowhere);
            }
            has_gone_on = true;
        }
        if !has_gone_on {
            return Ok(Searched::Limit(StopReason::Depth));
        }
    }
}

impl Reach {
    fn of(end: &Arc<DeclarationRow>) -> Self {
        Self {
            from: BTreeMap::from([(end.id(), None)]),
            edge: vec![Arc::clone(end)],
            steps: 0,
        }
    }

    /// Goes along everything that joins one definition to others, and gives the first of them that
    /// the other end has reached too.
    fn go_on_from<R: GraphReader + ?Sized>(
        &mut self,
        view: &View<'_, R>,
        telling: &mut Telling<'_>,
        row: &Arc<DeclarationRow>,
        other: &Self,
        open: &mut Vec<Gap>,
    ) -> Result<Option<SymbolId>, EngineError> {
        let mut meet = None;
        let mut then = |met| {
            match met {
                Met::Nothing => {}
                Met::Unknown(gaps) => {
                    // What leads out of the repository leads to nothing in it.
                    let is_open = |gap: &Gap| gap.reason != GapReason::ExternalPackage;
                    open.extend(gaps.into_iter().filter(is_open));
                }
                Met::Joint(joint) => {
                    if let Some(next) = joint.other.clone()
                        && !self.from.contains_key(&next.id())
                    {
                        if other.from.contains_key(&next.id()) {
                            meet.get_or_insert(next.id());
                        }
                        self.from.insert(next.id(), Some((*joint, row.id())));
                        self.edge.push(next);
                    }
                }
            }
            telling.step()
        };
        view.each_contract(row, &mut then)?;
        view.each_replacement(row, &mut then)?;
        view.each_relative(row, &mut then)?;
        view.each_used(row, &mut then)?;
        view.each_use(row, &mut then)?;
        then(Met::Unknown(view.where_it_is_hidden(row)?))?;
        then(Met::Unknown(view.engine.question().lookups.gaps_in(row)?))?;
        Ok(meet)
    }

    /// The links from a definition back to the end.
    fn way_to(mut self, at: SymbolId) -> Vec<Joint> {
        let mut way = Vec::new();
        let mut at = at;
        while let Some(Some((joint, before))) = self.from.remove(&at) {
            way.push(joint);
            at = before;
        }
        way
    }
}
