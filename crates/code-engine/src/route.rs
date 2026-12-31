//! The shortest way of relations between two definitions.

use std::collections::BTreeMap;
use std::sync::Arc;

use yw_code_model::answer::{Found, Node, PathBetween};
use yw_code_model::gaps::{Gap, StopReason};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use crate::error::EngineError;
use crate::telling::{Piece, Telling, Told};
use crate::view::{Joint, Met};
use crate::views::Sight;

/// How many of the things that leave a search open are told.
const MOST_OPEN: usize = 5;

/// A definition of one of the repositories.
type Point = (usize, SymbolId);

/// What a search has reached from one of the two ends.
struct Reach {
    /// How each definition was come to: by which link, from which definition. None for the end.
    from: BTreeMap<Point, Option<(Joint, Point)>>,
    /// The definitions that were come to last, each with its repository.
    edge: Vec<(usize, Arc<DeclarationRow>)>,
    /// How many links lead from the end to the edge.
    steps: u32,
}

/// How a search ended.
enum Searched {
    /// Both ends lead to this definition.
    Meet(Point),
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
    sight: Sight<'_, R>,
    telling: &mut Telling<'_>,
    from: &Arc<DeclarationRow>,
    to: &Arc<DeclarationRow>,
) -> Result<(), EngineError> {
    let mut ends = [Reach::of(sight, from), Reach::of(sight, to)];
    let mut open = Vec::new();
    let searched = search(sight, telling, &mut ends, &mut open)?;
    let mut path = unfinished(&sight.node(from), &sight.node(to));
    let mut nodes = vec![sight.node(from), sight.node(to)];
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
    sight: Sight<'_, R>,
    telling: &mut Telling<'_>,
    ends: &mut [Reach; 2],
    open: &mut Vec<Gap>,
) -> Result<Searched, EngineError> {
    let mut visited = 0_usize;
    loop {
        let mut has_gone_on = false;
        let mut is_exhausted = false;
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
            for (member, row) in std::mem::take(&mut own.edge) {
                visited += 1;
                if visited > telling.most() {
                    return Ok(Searched::Limit(StopReason::Nodes));
                }
                if let Some(meet) = own.go_on_from(sight.of(member), telling, &row, other, open)? {
                    return Ok(Searched::Meet(meet));
                }
            }
            own.steps += 1;
            own.edge
                .sort_by_cached_key(|(member, row)| sight.of(*member).view.address(row));
            is_exhausted |= own.edge.is_empty();
            has_gone_on = true;
        }
        // Both ends have gone equally far, so that what is open does not follow which came first.
        if is_exhausted {
            return Ok(Searched::Nowhere);
        }
        if !has_gone_on {
            return Ok(Searched::Limit(StopReason::Depth));
        }
    }
}

impl Reach {
    fn of<R: GraphReader + ?Sized>(sight: Sight<'_, R>, end: &Arc<DeclarationRow>) -> Self {
        let member = sight.view.member;
        Self {
            from: BTreeMap::from([((member, end.id()), None)]),
            edge: vec![(member, Arc::clone(end))],
            steps: 0,
        }
    }

    /// Goes along everything that joins one definition to others, and gives the first of them that
    /// the other end has reached too.
    fn go_on_from<R: GraphReader + ?Sized>(
        &mut self,
        sight: Sight<'_, R>,
        telling: &mut Telling<'_>,
        row: &Arc<DeclarationRow>,
        other: &Self,
        open: &mut Vec<Gap>,
    ) -> Result<Option<Point>, EngineError> {
        let mut meet = None;
        let own = (sight.view.member, row.id());
        let mut then = |met| {
            match met {
                Met::Nothing => {}
                Met::Unknown(gaps) => {
                    // What leads out of the repository leads to nothing in it.
                    let is_open = |gap: &Gap| !gap.reason.leads_out();
                    open.extend(gaps.into_iter().filter(is_open));
                }
                Met::Joint(joint) => {
                    let member = joint.member;
                    if let Some(next) = joint.other.clone()
                        && !self.from.contains_key(&(member, next.id()))
                    {
                        let point = (member, next.id());
                        if other.from.contains_key(&point) {
                            meet.get_or_insert(point);
                        }
                        self.from.insert(point, Some((*joint, own)));
                        self.edge.push((member, next));
                    }
                }
            }
            telling.step()
        };
        sight.each_contract(row, &mut then)?;
        sight.each_replacement(row, &mut then)?;
        sight.each_relative(row, &mut then)?;
        sight.each_used(row, &mut then)?;
        sight.each_use(row, &mut then)?;
        then(Met::Unknown(sight.where_it_is_hidden(row)?))?;
        let inside = sight.view.engine.question().lookups.gaps_in(row)?;
        then(Met::Unknown(sight.view.all_signed(inside)))?;
        Ok(meet)
    }

    /// The links from a definition back to the end.
    fn way_to(mut self, at: Point) -> Vec<Joint> {
        let mut way = Vec::new();
        let mut at = at;
        while let Some(Some((joint, before))) = self.from.remove(&at) {
            way.push(joint);
            at = before;
        }
        way
    }
}
