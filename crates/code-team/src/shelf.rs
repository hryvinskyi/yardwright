//! Finding a generation among what is published of a repository.

use yw_code_model::digest::Digest;
use yw_code_model::publication::{Generation, Target, TargetState};
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;

/// The generation that a target names, if anything was published as it.
pub(crate) fn newest<'s>(states: &'s [TargetState], target: &Target) -> Option<&'s Generation> {
    current(states.iter().find(|state| state.target == *target)?)
}

/// A generation of a revision on a branch. The default branch is looked at first, then the others by
/// their names.
pub(crate) fn of_revision<'s>(
    states: &'s [TargetState],
    default: &BranchName,
    revision: &Revision,
) -> Option<&'s Generation> {
    on_branches(states, default).find_map(|state| at(state, revision))
}

/// A generation of a revision on one branch, and on no other.
pub(crate) fn on_branch<'s>(
    states: &'s [TargetState],
    branch: &BranchName,
    revision: &Revision,
) -> Option<&'s Generation> {
    let branch = Target::Branch(branch.to_string());
    let state = states.iter().find(|state| state.target == branch)?;
    at(state, revision)
}

/// The state that a branch is compared with: a generation of the revision on the default branch, as
/// the base of this very branch, or on another branch.
pub(crate) fn of_base<'s>(
    states: &'s [TargetState],
    default: &BranchName,
    branch: &BranchName,
    revision: &Revision,
) -> Option<&'s Generation> {
    let is = |target: Target| states.iter().filter(move |state| state.target == target);
    is(Target::Branch(default.to_string()))
        .chain(is(Target::BaseOf(branch.to_string())))
        .chain(on_branches(states, default))
        .find_map(|state| at(state, revision))
}

/// The generation that is read by this name, among the targets that may be read.
pub(crate) fn named(
    states: &[TargetState],
    snapshot: Digest,
    may_be: impl Fn(&Target) -> bool,
) -> Option<&Generation> {
    let states = states.iter().filter(|state| may_be(&state.target));
    let mut generations = states.flat_map(|state| &state.generations);
    generations.find(|generation| generation.snapshot == snapshot)
}

/// Whether a target is a branch. The base of a branch answers only for that branch.
pub(crate) fn is_branch(target: &Target) -> bool {
    match target {
        Target::Branch(_) => true,
        Target::BaseOf(_) => false,
    }
}

fn on_branches<'s>(
    states: &'s [TargetState],
    default: &BranchName,
) -> impl Iterator<Item = &'s TargetState> {
    let default = Target::Branch(default.to_string());
    let mut branches: Vec<&TargetState> = states
        .iter()
        .filter(|state| is_branch(&state.target))
        .collect();
    branches.sort_by_key(|state| (state.target != default, &state.target));
    branches.into_iter()
}

fn current(state: &TargetState) -> Option<&Generation> {
    let mut generations = state.generations.iter();
    generations.find(|one| one.number == state.pointer.generation)
}

/// The generation of a revision: the one that the target names if it is of it, else the newest.
fn at<'s>(state: &'s TargetState, revision: &Revision) -> Option<&'s Generation> {
    let all = current(state).into_iter().chain(&state.generations);
    let mut of_revision = all.filter(|one| one.revision == *revision);
    of_revision.next()
}
