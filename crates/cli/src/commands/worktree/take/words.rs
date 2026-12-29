//! What a take says of the worktrees it could not hand out.

use yw_client::api::OwnWorktreeHold;
use yw_domain::worktree::WorktreeName;

use crate::commands::worktree::select::Facts;

/// What a take that had nothing to offer says: the `broken` worktrees, with why each was set aside
/// when that is known, and the ones `in_use` on this machine.
pub(super) fn unservable(
    broken: &[(&WorktreeName, Option<String>)],
    in_use: &[&WorktreeName],
) -> String {
    let mut parts = Vec::new();
    for (name, reason) in broken {
        let why = reason
            .as_deref()
            .map(|reason| format!(" ({})", clause(reason)))
            .unwrap_or_default();
        parts.push(format!(
            "{name} is set aside as broken{why}, and yw worktree prepare {name} takes it back"
        ));
    }
    if !in_use.is_empty() {
        let names: Vec<&str> = in_use.iter().map(|name| name.as_str()).collect();
        let verb = if names.len() == 1 { "is" } else { "are" };
        parts.push(format!(
            "{} {verb} still worked in on this machine",
            names.join(", ")
        ));
    }
    if parts.is_empty() {
        return "No worktree of this pool can be handed out now.".to_owned();
    }
    format!(
        "No worktree of this pool can be handed out now: {}.",
        parts.join("; ")
    )
}

/// A sentence as a clause inside another: its first letter in lower case, its full stop dropped.
pub(super) fn clause(sentence: &str) -> String {
    let trimmed = sentence.trim().trim_end_matches('.');
    let mut chars = trimmed.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

/// What a busy take says: who holds each worktree offered, and which are set aside.
pub(super) fn busy_sentence(held: &[OwnWorktreeHold], facts: &[Facts]) -> String {
    let mut parts = Vec::new();
    if held.is_empty() {
        parts.push("No worktree of this pool is free to hand out.".to_owned());
    } else {
        let holds: Vec<String> = held
            .iter()
            .map(|hold| {
                let who = hold.agent.as_ref().map_or_else(
                    || format!("the session {}", hold.session),
                    |agent| format!("the agent {agent} of {}", hold.session),
                );
                format!("{} by {who} ({})", hold.worktree, hold.purpose)
            })
            .collect();
        parts.push(format!(
            "Every worktree this machine could hand out is held: {}.",
            holds.join("; ")
        ));
    }
    let broken: Vec<&str> = facts
        .iter()
        .filter(|facts| facts.broken)
        .map(|facts| facts.name.as_str())
        .collect();
    if !broken.is_empty() {
        parts.push(format!(
            "Set aside as broken: {}; yw worktree prepare <name> takes one back.",
            broken.join(", ")
        ));
    }
    parts.join(" ")
}

/// What a take says of a pool still being prepared: which of its `unprepared` worktrees are being
/// prepared — by another run, or by the one this take started, `preparing` — or, when none is,
/// which wait for a preparation that could not be started.
pub(super) fn preparing_sentence(
    unprepared: &[&Facts],
    preparing: Option<&WorktreeName>,
) -> String {
    let (being, waiting): (Vec<&Facts>, Vec<&Facts>) = unprepared
        .iter()
        .partition(|facts| facts.locked || Some(&facts.name) == preparing);
    let listed = |list: &[&Facts]| -> (String, &'static str) {
        let names: Vec<&str> = list.iter().map(|facts| facts.name.as_str()).collect();
        let verb = if names.len() == 1 { "is" } else { "are" };
        (names.join(", "), verb)
    };
    let said = if being.is_empty() {
        let (names, verb) = listed(&waiting);
        format!("{names} {verb} not prepared yet; yw worktree prepare <name> prepares one.")
    } else {
        let (names, verb) = listed(&being);
        format!("{names} {verb} being prepared and can be taken once ready.")
    };
    format!("No prepared worktree of this pool is free yet. {said}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unprepared(name: &str, locked: bool) -> Facts {
        Facts {
            name: WorktreeName::parse(name).unwrap(),
            prepared: false,
            stopped: false,
            broken: false,
            in_use: false,
            worked_in_by_taker: false,
            locked,
        }
    }

    #[test]
    fn a_pool_with_nothing_to_offer_names_the_broken_worktrees_and_their_repair() {
        let first = WorktreeName::parse("worktree1").unwrap();
        let second = WorktreeName::parse("worktree2").unwrap();
        assert_eq!(
            unservable(
                &[(
                    &first,
                    Some("Its prepare command failed with status 5.".to_owned())
                )],
                &[]
            ),
            "No worktree of this pool can be handed out now: worktree1 is set aside as broken (its prepare command failed with status 5), and yw worktree prepare worktree1 takes it back."
        );
        assert_eq!(
            unservable(&[(&second, None)], &[&first]),
            "No worktree of this pool can be handed out now: worktree2 is set aside as broken, and yw worktree prepare worktree2 takes it back; worktree1 is still worked in on this machine."
        );
    }

    #[test]
    fn a_pool_being_prepared_names_what_is_prepared_and_what_waits() {
        let started = unprepared("worktree1", false);
        let other = unprepared("worktree2", true);
        let idle = unprepared("worktree3", false);
        assert_eq!(
            preparing_sentence(&[&started], Some(&started.name)),
            "No prepared worktree of this pool is free yet. worktree1 is being prepared and can be taken once ready."
        );
        assert_eq!(
            preparing_sentence(&[&started, &other, &idle], Some(&started.name)),
            "No prepared worktree of this pool is free yet. worktree1, worktree2 are being prepared and can be taken once ready.",
            "a worktree a later take prepares on demand is not named"
        );
        assert_eq!(
            preparing_sentence(&[&started, &idle], None),
            "No prepared worktree of this pool is free yet. worktree1, worktree3 are not prepared yet; yw worktree prepare <name> prepares one.",
            "a preparation that could not start is not said to run"
        );
    }
}
