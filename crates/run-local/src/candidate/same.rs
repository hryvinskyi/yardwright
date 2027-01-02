//! Whether the changes that were checked together are still those that go out.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use yw_candidate::{
    Candidate, CandidateId, Change, ChangeName, Need, Needed, Revision, Sameness, arrange,
};

use super::placing::{Misplaced, PlacedChanges, PlacingError, place_changes};
use super::scenario::{ReleaseBase, ReleaseScenario};
use super::source::{ListedChange, Listing};
use super::trials::commit_of;
use crate::trees::{TreeError, Trees};

/// How much of a commit's name a person is shown.
const SHOWN: usize = 12;

/// A candidate as it was checked.
#[derive(Clone, Copy)]
pub struct CheckedCandidate<'a> {
    /// What it is known by.
    pub id: &'a CandidateId,
    /// The commit that its changes were joined to.
    pub base: &'a Revision,
    /// They, in the order in which they were joined.
    pub changes: &'a [(ChangeName, Revision)],
    /// Who gets the result.
    pub recipient: &'a str,
    /// The commit that they make together.
    pub commit: &'a Revision,
}

/// What the project says now.
#[derive(Clone, Copy)]
pub struct SaidNow<'a> {
    /// How its changes are joined and checked.
    pub scenario: &'a ReleaseScenario,
    /// Which changes are to go out.
    pub listing: &'a Listing,
    /// What the items of the changes wait for.
    pub needs: &'a BTreeMap<ChangeName, Vec<Need>>,
}

/// Why it is not known.
#[derive(Debug, Error)]
enum NotCompared {
    /// Where the changes stand cannot be found.
    #[error(transparent)]
    Placing(#[from] PlacingError),
    /// Git could not say.
    #[error(transparent)]
    Git(#[from] TreeError),
    /// What they make cannot be told from others.
    #[error("the candidate cannot be told from others: {0}")]
    Id(#[from] serde_json::Error),
}

/// Whether what was `checked` is what the project says `now`. Another change of the list matters only when
/// one of those that were checked needs it.
pub fn still_same(trees: &Trees, checked: &CheckedCandidate<'_>, now: &SaidNow<'_>) -> Sameness {
    match differences(trees, checked, now) {
        Ok(what) if what.is_empty() => Sameness::Same,
        Ok(what) => Sameness::Changed { what },
        Err(NotCompared::Placing(PlacingError::Misplaced(wrong)))
            if !wrong.iter().any(is_left_open) =>
        {
            let what = wrong.iter().map(ToString::to_string).collect();
            Sameness::Changed { what }
        }
        Err(why) => Sameness::Unknown {
            why: why.to_string(),
        },
    }
}

/// Whether it says that something could not be found out, and nothing of the project.
const fn is_left_open(wrong: &Misplaced) -> bool {
    match wrong {
        Misplaced::NotFetched(_)
        | Misplaced::TagsNotRead(_)
        | Misplaced::TagNotGiven(_)
        | Misplaced::NoRemoteOfTags { .. }
        | Misplaced::NoRemoteToAsk { .. }
        | Misplaced::TagsInNoOrder { .. }
        | Misplaced::NoSuchRevision { .. } => true,
        Misplaced::NoSuchChange(_)
        | Misplaced::NoBase(_)
        | Misplaced::NoTag(_)
        | Misplaced::Unrelated { .. } => false,
    }
}

fn differences(
    trees: &Trees,
    checked: &CheckedCandidate<'_>,
    now: &SaidNow<'_>,
) -> Result<Vec<String>, NotCompared> {
    let (listed, mut what) = found(checked, now.listing);
    let recipient = &now.scenario.recipient;
    if recipient != checked.recipient {
        what.push(format!(
            "it was checked for {}, and goes to {recipient} now",
            checked.recipient
        ));
    }
    if id_with(now.scenario, checked)? != *checked.id {
        what.push("the commands that check it, or what they get, are others now".to_owned());
    }
    if !trees.is_here(&commit_of(checked.commit)?)? {
        what.push(format!(
            "the commit {} that its changes make is not here any more",
            short(checked.commit)
        ));
    }
    if !what.is_empty() {
        return Ok(what);
    }
    let placed = place_changes(trees, &now.scenario.base, &listed)?;
    if placed.base.revision != *checked.base {
        return Ok(vec![format!(
            "its base was at {}, and {} is at {} now",
            short(checked.base),
            placed.base.name,
            short(&placed.base.revision)
        )]);
    }
    in_the_way(trees, checked, now, placed)
}

/// The entry of each change that was checked, in their order, and what is wrong with the others.
fn found(checked: &CheckedCandidate<'_>, listing: &Listing) -> (Vec<ListedChange>, Vec<String>) {
    let mut listed = Vec::with_capacity(checked.changes.len());
    let mut what = Vec::new();
    for (name, revision) in checked.changes {
        let mut entries = listing.called(name);
        match (entries.next(), entries.next()) {
            (None, _) => what.push(format!("{name} is not listed any more")),
            (Some(_), Some(_)) => what.push(format!("{name} is listed twice")),
            // What the command printed there may be anything, and this is told outside the machine.
            (Some(Err(_)), None) => {
                what.push(format!(
                    "the list of changes has {name} in a way that cannot be read"
                ));
            }
            (Some(Ok(entry)), None) if entry.revision == *revision => listed.push(entry.clone()),
            (Some(Ok(entry)), None) => what.push(format!(
                "{name} was checked at {} and is at {} now",
                short(revision),
                short(&entry.revision)
            )),
        }
    }
    (listed, what)
}

/// What the candidate would be known by, were it checked as the `scenario` says.
fn id_with(
    scenario: &ReleaseScenario,
    checked: &CheckedCandidate<'_>,
) -> Result<CandidateId, serde_json::Error> {
    let order = checked.changes.iter().map(|(name, revision)| Change {
        name: name.clone(),
        revision: revision.clone(),
        needs: Vec::new(),
        is_in_base: false,
    });
    Candidate::new(
        checked.base.clone(),
        &order.collect::<Vec<_>>(),
        scenario.checked_by.clone(),
        checked.recipient.to_owned(),
    )
    .id()
}

/// Why the changes that were `placed` could not be joined as they were.
fn in_the_way(
    trees: &Trees,
    checked: &CheckedCandidate<'_>,
    now: &SaidNow<'_>,
    placed: PlacedChanges,
) -> Result<Vec<String>, NotCompared> {
    let mut changes = placed.changes;
    for change in &mut changes {
        let of_items = now.needs.get(&change.name).into_iter().flatten();
        change.needs.extend(of_items.cloned());
    }
    let ours: BTreeSet<ChangeName> = changes.iter().map(|one| one.name.clone()).collect();
    let base = ReleaseBase::Ref(placed.base.revision.as_str().to_owned());
    let needed = needed_beside(&changes, &ours, now.listing);
    let beside = place_changes(trees, &base, &needed)?.changes;
    changes.extend(beside.into_iter().map(|one| Change {
        needs: Vec::new(),
        ..one
    }));
    let order = match arrange(changes, &BTreeSet::new()) {
        Ok(arranged) => arranged.order,
        Err(problems) => return Ok(problems.iter().map(ToString::to_string).collect()),
    };
    let missing: Vec<String> = order
        .iter()
        .flat_map(|one| missing_of(one, &order, &ours))
        .collect();
    if !missing.is_empty() {
        return Ok(missing);
    }
    let names: Vec<&str> = order.iter().map(|one| one.name.as_str()).collect();
    let before = checked.changes.iter().map(|(name, _)| name.as_str());
    Ok(if before.eq(names.iter().copied()) {
        Vec::new()
    } else {
        vec![format!(
            "its changes are joined in another order now: {}",
            names.join(", ")
        )]
    })
}

/// The listed changes that one of `changes` needs and that are none of `ours`.
fn needed_beside(
    changes: &[Change],
    ours: &BTreeSet<ChangeName>,
    listing: &Listing,
) -> Vec<ListedChange> {
    let needs = changes.iter().flat_map(|one| &one.needs);
    let names: BTreeSet<&ChangeName> = needs
        .filter_map(|need| match &need.of {
            Needed::Change(name) => (!ours.contains(name)).then_some(name),
            Needed::Outside(_) => None,
        })
        .collect();
    let entries = names
        .into_iter()
        .filter_map(|name| listing.called(name).next());
    entries
        .filter_map(|entry| entry.as_ref().ok())
        .cloned()
        .collect()
}

/// What `change` needs of the `order` that is none of `ours`.
fn missing_of<'a>(
    change: &'a Change,
    order: &'a [Change],
    ours: &'a BTreeSet<ChangeName>,
) -> impl Iterator<Item = String> + 'a {
    change.needs.iter().filter_map(move |need| match &need.of {
        Needed::Change(name) if !ours.contains(name) => {
            let is_joined = order.iter().any(|one| one.name == *name);
            let known_from = &need.known_from;
            is_joined.then(|| {
                format!(
                    "{} needs {name}, which was not checked with it ({known_from})",
                    change.name
                )
            })
        }
        Needed::Change(_) | Needed::Outside(_) => None,
    })
}

/// As much of a commit's name as a person needs.
fn short(revision: &Revision) -> &str {
    let whole = revision.as_str();
    whole.get(..SHOWN).unwrap_or(whole)
}
