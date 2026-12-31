//! What a change reaches.

use yw_code_model::answer::{Answer, Change, Consumer, DependencyChange, Found, Impact, ViewSide};
use yw_code_model::names::RepositoryId;
use yw_secret::model::shown;

use super::answers::{Beside, Nodes, head, said, surroundings, tail, verify};
use super::{Parts, at, definition, named};

pub(in crate::commands::code) fn impact(answer: &Answer<Impact>, beside: &Beside<'_>) -> String {
    let result = &answer.result;
    let home = &answer.actual.repository;
    let nodes = Nodes::of(&result.nodes, home);
    let mut told = Parts::new(format!(
        "Before  {}\nAfter   {}",
        result.before.revision,
        head(answer, beside.restored)
    ));
    match answer.found() {
        Found::Yes | Found::Ambiguous => {}
        Found::No => told.say("Nothing changed that the graph knows of."),
        Found::Incomplete => told.say("No change was found, and not everything is known."),
    }
    told.add(
        "Changed",
        result.changes.iter().map(|one| change(one, home)),
    );
    let (broken, others): (Vec<_>, Vec<_>) = result.consumers.iter().partition(|one| one.broken);
    let line = |one: &Consumer| {
        let side = match one.side {
            ViewSide::Before => "  (before the change)",
            ViewSide::After => "",
        };
        format!("{}{side}", nodes.link(&one.link))
    };
    let broken = broken.into_iter().map(|one| nodes.link(&one.link));
    told.add("Uses that lead nowhere now", broken);
    told.add("Who depends on it", others.into_iter().map(line));
    surroundings(
        &mut told,
        &nodes,
        &result.implementations,
        &result.tests,
        &result.fragments,
    );
    said(&mut told, answer);
    tail(&mut told, answer, beside);
    verify(&mut told, beside);
    told.end()
}

fn change(change: &Change, home: &RepositoryId) -> String {
    let mut told = change.kind.words().to_owned();
    match (&change.before, &change.after) {
        (Some(before), Some(after)) if !change.grounds.is_empty() => {
            let grounds: Vec<_> = change.grounds.iter().map(|one| one.words()).collect();
            let (before, after) = (definition(before, home), definition(after, home));
            told = format!("{told}  {before} → {after}  {}", grounds.join(", "));
        }
        (_, Some(address)) | (Some(address), None) => {
            told = format!("{told}  {}", definition(address, home));
        }
        (None, None) => {}
    }
    if let Some(needed) = &change.dependency {
        told = format!("{told}  {}", dependency(needed));
    }
    if let Some(path) = &change.path {
        told = format!("{told}  {}", shown(path.as_str()));
    }
    if let Some(detail) = &change.detail {
        told = format!("{told}  ({})", shown(detail));
    }
    for partner in &change.partners {
        let place = at(&partner.path, partner.site);
        let name = named(partner, home);
        told = format!("{told}\n      may be the same as {name}  {place}");
    }
    told
}

fn dependency(change: &DependencyChange) -> String {
    let versions = |versions: &Option<Vec<String>>| match versions.as_deref() {
        None => "not needed".to_owned(),
        Some([]) => "no version stated".to_owned(),
        Some(versions) => shown(&versions.join(", ")),
    };
    format!(
        "{} {}: {} → {}",
        change.ecosystem,
        shown(&change.package),
        versions(&change.before),
        versions(&change.after)
    )
}
