//! The order in which the bases of a type are looked through, where its language fixes one.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use yw_code_model::facts::SupertypeRole;
use yw_code_model::names::Language;
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use crate::error::EngineError;
use crate::evaluation::Evaluation;
use crate::trail::{Lead, Trail};

/// How a type and all that it extends stand behind each other.
#[derive(Debug, Clone)]
pub(crate) enum Order {
    /// The type itself first, each with the way to it.
    Known(Vec<Lead>),
    /// The bases contradict each other, and no program could declare such a type.
    Contradicted,
    /// The language fixes none, or something that the type extends is not surely known.
    Open,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// The linearization C3, by which Python looks a member up.
    pub fn order_of(&self, row: &Arc<DeclarationRow>) -> Result<Order, EngineError> {
        if row.file.language != Language::python() {
            return Ok(Order::Open);
        }
        self.linear(row, &mut BTreeMap::new())
    }

    fn linear(
        &self,
        row: &Arc<DeclarationRow>,
        known: &mut BTreeMap<SymbolId, Order>,
    ) -> Result<Order, EngineError> {
        if let Some(order) = known.get(&row.id()) {
            return Ok(order.clone());
        }
        // This is what a type gets that extends itself in a circle.
        known.insert(row.id(), Order::Open);
        if !self.takes_a_step() {
            return Ok(Order::Open);
        }
        let above = self.above(row, &[SupertypeRole::Extends])?;
        if !above.missing.is_empty() || !above.found.iter().all(|lead| lead.trail.is_certain()) {
            return Ok(Order::Open);
        }
        let mut lists: Vec<VecDeque<Lead>> = Vec::new();
        for base in &above.found {
            match self.linear(&base.row, known)? {
                Order::Known(order) => lists.push(
                    order
                        .into_iter()
                        .map(|lead| Lead {
                            row: lead.row,
                            trail: base.trail.clone().then(lead.trail),
                        })
                        .collect(),
                ),
                order @ (Order::Contradicted | Order::Open) => return Ok(order),
            }
        }
        lists.push(above.found.into());
        let own = Lead {
            row: Arc::clone(row),
            trail: Trail::default(),
        };
        let order = joined_after(own, lists).map_or(Order::Contradicted, Order::Known);
        known.insert(row.id(), order.clone());
        Ok(order)
    }
}

/// Takes the first type of a list again and again that no list has further back; none when every
/// list begins with one that another list wants later.
fn joined_after(own: Lead, mut lists: Vec<VecDeque<Lead>>) -> Option<Vec<Lead>> {
    let mut order = vec![own];
    loop {
        lists.retain(|list| !list.is_empty());
        if lists.is_empty() {
            return Some(order);
        }
        let is_wanted_later = |id: SymbolId| {
            let mut rest = lists.iter().flat_map(|list| list.iter().skip(1));
            rest.any(|lead| lead.row.id() == id)
        };
        let mut firsts = lists.iter().filter_map(VecDeque::front);
        let next = firsts.find(|lead| !is_wanted_later(lead.row.id()))?.clone();
        for list in &mut lists {
            if list.front().map(|lead| lead.row.id()) == Some(next.row.id()) {
                list.pop_front();
            }
        }
        order.push(next);
    }
}
