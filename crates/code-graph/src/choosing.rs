//! Where the callers of a contract take the value from that decides which implementation runs.

use std::collections::BTreeMap;

use yw_code_engine::{Engine, EngineError};
use yw_code_model::answer::{Implementation, Link, Node, NodeKey};
use yw_code_model::evidence::{Evidence, Relation, Step, StepKind};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;
use yw_code_model::reader::GraphReader;

use crate::error::Result;
use crate::holding;

/// The most callers that are told of one contract.
const MOST_CALLERS: usize = 3;

/// Where a caller takes a value from.
struct Source {
    told: String,
    /// Whether the code of the caller ends there: the value came in from elsewhere.
    is_open: bool,
}

/// Adds to what chooses an implementation where the callers in this part of the answer take the value
/// from, in the order of the links. Where that is a variable, the fields and constants that keep such
/// values follow, and the word that the graph does not lead from one to the other.
pub(crate) fn tell<'a, R: GraphReader>(
    engine: &Engine<'_, R>,
    reader: &R,
    nodes: &[Node],
    links: impl Iterator<Item = &'a Link>,
    implementations: &mut [Implementation],
) -> Result<()> {
    let mut calls: BTreeMap<&NodeKey, Vec<&Link>> = BTreeMap::new();
    for link in links.filter(|link| is_call(link.relation())) {
        calls.entry(link.to()).or_default().push(link);
    }
    let mut holders: BTreeMap<&NodeKey, Option<String>> = BTreeMap::new();
    for one in implementations {
        let Some(of) = calls.get(&one.contract) else {
            continue;
        };
        let mut told: Vec<String> = Vec::new();
        let mut is_open = false;
        for link in of {
            let from = link.from();
            let name = nodes.iter().find(|node| node.key == *from);
            let name = name.map_or(from.as_str(), |node| &node.address.qualified);
            let source = source_of(reader, link)?;
            is_open |= source.is_open;
            let line = format!("{name} takes it from {}", source.told);
            if !told.contains(&line) {
                told.push(line);
            }
        }
        let others = told.len().saturating_sub(MOST_CALLERS);
        told.truncate(MOST_CALLERS);
        if others > 0 {
            let ending = if others == 1 { "" } else { "s" };
            told.push(format!("{others} more caller{ending}"));
        }
        if is_open && let Some((key, _)) = calls.get_key_value(&one.contract) {
            let known = match holders.get(key) {
                Some(known) => known.clone(),
                None => match nodes.iter().find(|node| node.key == **key) {
                    Some(node) => holding::tell(engine, reader, &node.address)?,
                    None => None,
                },
            };
            told.extend(
                known
                    .as_ref()
                    .map(|known| format!("the graph does not say which value that is: {known}")),
            );
            holders.insert(key, known);
        }
        let type_first = one.chosen_by.take().into_iter();
        one.chosen_by = Some(type_first.chain(told).collect::<Vec<_>>().join("; "));
    }
    Ok(())
}

const fn is_call(relation: Relation) -> bool {
    match relation {
        Relation::Calls | Relation::MayCall => true,
        Relation::Defines
        | Relation::References
        | Relation::Implements
        | Relation::DependsOn
        | Relation::TestedBy
        | Relation::Other => false,
    }
}

/// What the value is that the called member is taken of: the field or the call that the steps lead
/// through last, else the variable whose stated type they begin at.
fn source_of(reader: &impl GraphReader, link: &Link) -> Result<Source> {
    let steps = link.evidence().iter().find_map(|evidence| match evidence {
        Evidence::Declared { steps } => Some(steps.as_slice()),
        Evidence::Build { .. }
        | Evidence::Adapter { .. }
        | Evidence::Manifest { .. }
        | Evidence::Interface { .. }
        | Evidence::Coverage { .. }
        | Evidence::Name
        | Evidence::Other => None,
    });
    let is_before_the_call = |step: &&Step| step.site != link.at() || step.path != *link.path();
    let before = || {
        let steps = steps.unwrap_or_default().iter();
        steps.filter(is_before_the_call)
    };
    let last = before().rfind(|step| matches!(step.what, StepKind::Member | StepKind::Result));
    if let Some((step, address)) = last.and_then(|step| Some((step, step.address.as_ref()?))) {
        let at = place(&address.path, address.site);
        let name = &address.qualified;
        return Ok(Source {
            told: if step.what == StepKind::Result {
                format!("what {name} returns ({at})")
            } else {
                format!("{name} ({at})")
            },
            is_open: false,
        });
    }
    if let Some(stated) = before().find(|step| step.what == StepKind::Type)
        && stated.path == *link.path()
        && let Some((name, site)) = variable(reader, stated)?
    {
        return Ok(Source {
            told: format!("`{name}` ({})", place(&stated.path, site)),
            is_open: true,
        });
    }
    let at = place(link.path(), link.at());
    Ok(Source {
        told: format!("a value that the graph does not name ({at})"),
        is_open: true,
    })
}

/// The variable or the parameter whose type is stated at this step, where it is bound.
fn variable(reader: &impl GraphReader, stated: &Step) -> Result<Option<(String, Site)>> {
    let Some(file) = reader.file(&stated.path).map_err(EngineError::from)? else {
        return Ok(None);
    };
    let Some(facts) = reader.facts(file.file.id).map_err(EngineError::from)? else {
        return Ok(None);
    };
    let span = stated.site.span;
    let of_this_type = facts.locals.iter().filter(|local| {
        let at = local.term.at;
        at.is_some_and(|at| at.start <= span.start && span.end <= at.end)
    });
    let bound = of_this_type.min_by_key(|local| local.site.span.start);
    Ok(bound.map(|local| (local.name.clone(), local.site)))
}

fn place(path: &RelativePath, site: Site) -> String {
    format!("{path}:{}:{}", site.place.line, site.place.column)
}
