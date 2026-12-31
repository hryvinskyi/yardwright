//! What the graph answers to an example, put together from all parts of the answer.

use std::collections::BTreeMap;

use yw_code_model::answer::{
    Address, Answer, Continuation, Exploration, Found, Link, Node, NodeKey, TypeAnswer,
};
use yw_code_model::evidence::{Confidence, Relation};
use yw_code_model::gaps::StopReason;
use yw_code_model::reader::Budget;
use yw_code_model::snapshot::Revision;

use super::examples::{Around, Asks, Example, Kind};
use crate::asking::{Asking, Limits};
use crate::error::Result;
use crate::graph::Graph;
use crate::view::View;

/// What stands next to a definition, in parts as large as they may be.
const NEXT_TO_IT: Limits = Limits {
    depth: 1,
    limit: 200,
    bytes: 1024 * 1024,
};

/// Definitions by their addresses, each with whether it is told as proven. A definition that is
/// told for several places is there once, and proven when one of them is.
pub type Told = BTreeMap<String, bool>;

/// An answer as far as it is compared with an example.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// The definitions that stand to the one of the question as was asked.
    Around(Around, Told),
    /// The question leads to no definition, or to several, so that nothing is told around it.
    NoStart(Around),
    /// The types at the place, as far as their declarations are in the repository.
    Types(Told),
    /// The definitions that the words lead to, the likeliest first.
    Roots(Vec<String>),
    /// The limit of time ended the work, so that what is missing says nothing of the graph.
    OutOfTime,
}

impl Graph {
    /// What the graph answers to an example over a commit. The budget is that of the whole answer.
    ///
    /// # Errors
    /// [`Error`](crate::Error) when the graph cannot be brought up to date, or the question has no
    /// answer.
    pub fn reply(
        &self,
        commit: &Revision,
        example: &Example,
        budget: &dyn Budget,
    ) -> Result<Reply> {
        let view = View::Revision(commit.to_string());
        match &example.asks {
            Asks::Around(around) => self.around(&view, &example.query, *around, budget),
            Asks::Type(path, place) => {
                let answer = self.type_at(&view, path, *place, budget)?;
                if is_out_of_time(&answer) {
                    return Ok(Reply::OutOfTime);
                }
                Ok(Reply::Types(types(answer.result)))
            }
            Asks::Search => {
                let answer = self.next_to(&view, &example.query, budget, None)?;
                if is_out_of_time(&answer) {
                    return Ok(Reply::OutOfTime);
                }
                let roots = answer.result.roots.iter();
                Ok(Reply::Roots(
                    roots.map(|root| written(&root.address)).collect(),
                ))
            }
        }
    }

    fn around(
        &self,
        view: &View,
        query: &str,
        around: Around,
        budget: &dyn Budget,
    ) -> Result<Reply> {
        let mut told = Told::new();
        let mut answer = self.next_to(view, query, budget, None)?;
        // Only the first part names what the question is about.
        let start = match answer.result.roots.as_slice() {
            [root] if answer.found() != Found::Ambiguous => root.address.key(),
            _ if is_out_of_time(&answer) => return Ok(Reply::OutOfTime),
            _ => return Ok(Reply::NoStart(around)),
        };
        loop {
            if is_out_of_time(&answer) {
                return Ok(Reply::OutOfTime);
            }
            take(&answer.result, around, &start, &mut told);
            let Some(more) = &answer.more else {
                return Ok(Reply::Around(around, told));
            };
            answer = self.next_to(view, query, budget, Some(more))?;
        }
    }

    fn next_to(
        &self,
        view: &View,
        query: &str,
        budget: &dyn Budget,
        more: Option<&Continuation>,
    ) -> Result<Answer<Exploration>> {
        let asking = Asking {
            limits: NEXT_TO_IT,
            budget,
            more,
            ..Asking::default()
        };
        self.explore(view, query, &asking)
    }
}

fn is_out_of_time<T>(answer: &Answer<T>) -> bool {
    answer.stopped() == Some(StopReason::Time)
}

/// Takes in the definitions of one part that stand to the start as was asked.
fn take(part: &Exploration, around: Around, start: &NodeKey, told: &mut Told) {
    let mut tell = |key: &NodeKey, confidence| {
        let is_proven = confidence == Confidence::Proven;
        *told.entry(name(key, &part.nodes)).or_default() |= is_proven;
    };
    let next_to_it = || part.links.iter().filter(|link| link.distance() == 1);
    match around {
        Around::UsedBy(kind) => {
            for link in next_to_it().filter(|link| link.to() == start && is_of(link, kind)) {
                tell(link.from(), link.confidence());
            }
        }
        Around::Uses(kind) => {
            for link in next_to_it().filter(|link| link.from() == start && is_of(link, kind)) {
                tell(link.to(), link.confidence());
            }
        }
        Around::Implementations => {
            for one in part
                .implementations
                .iter()
                .filter(|one| one.contract == *start)
            {
                tell(&one.implementation, one.confidence);
            }
        }
    }
}

fn is_of(link: &Link, kind: Kind) -> bool {
    match link.relation() {
        Relation::Calls | Relation::MayCall => kind == Kind::Calls,
        Relation::References => kind == Kind::References,
        Relation::Defines
        | Relation::Implements
        | Relation::DependsOn
        | Relation::TestedBy
        | Relation::Other => false,
    }
}

fn types(answer: TypeAnswer) -> Told {
    let mut told = Told::new();
    for variant in answer.variants {
        if let Some(address) = variant.address {
            let is_proven = variant.confidence == Confidence::Proven;
            *told.entry(written(&address)).or_default() |= is_proven;
        }
    }
    told
}

/// The address behind a key. A part names every definition that it holds a key of.
fn name(key: &NodeKey, nodes: &[Node]) -> String {
    let node = nodes.iter().find(|node| node.key == *key);
    node.map_or_else(|| key.to_string(), |node| written(&node.address))
}

fn written(address: &Address) -> String {
    format!("{}#{}", address.path, address.qualified)
}
