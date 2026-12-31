//! The commands by which a person sees a failure of a candidate by hand.

use yw_candidate::{ChangeName, Failure, Verdict};

use super::record::Record;

/// The commands that show a person the failure which `record` tells of.
pub(super) fn reproduced(record: &Record) -> Vec<String> {
    let mut lines = by_git(record);
    lines.extend(by_the_project(record));
    lines
}

/// Those of Git, which make the tree that the failure shows in.
pub(super) fn by_git(record: &Record) -> Vec<String> {
    let Some((_, changes)) = shown_by(record) else {
        return Vec::new();
    };
    let candidate = &record.candidate;
    let tree = format!("../candidate-{}", candidate.id.short());
    let mut lines = vec![
        format!(
            "git worktree add --detach {tree} {}",
            candidate.base.revision
        ),
        format!("cd {tree}"),
    ];
    let joined = candidate.changes.iter();
    let joined = joined.filter(|change| changes.contains(&change.name));
    lines.extend(joined.map(|change| format!("git merge --no-edit {}", change.revision)));
    lines
}

/// Those of the project behind them, up to the one that fails.
fn by_the_project(record: &Record) -> Vec<String> {
    let Some((Failure::Step { step, .. }, _)) = shown_by(record) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for one in &record.prepare {
        lines.push(one.command.clone());
        if one.name == *step {
            break;
        }
    }
    let wanted = record.checks.iter().find(|check| check.name == *step);
    lines.extend(wanted.map(|check| check.command.clone()));
    lines
}

/// The failure that `record` tells of, and the changes that show it.
fn shown_by(record: &Record) -> Option<(&Failure, &[ChangeName])> {
    match &record.verdict {
        Some(Verdict::Broken { failure, found, .. }) => Some((failure, &found.changes)),
        Some(Verdict::Unsteady { failure, changes }) => Some((failure, changes)),
        Some(Verdict::BaseFails { failure }) => Some((failure, &[])),
        Some(Verdict::Passed | Verdict::NoAnswer { .. }) | None => None,
    }
}
