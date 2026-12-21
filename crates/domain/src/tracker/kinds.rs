//! The rules of each kind of tracker action: what it needs to run, which of its item's other
//! actions hold it back, and what becomes of it when it arrives while others of its item wait.

use super::action::{Action, ActionKind, ActionState};
use crate::ids::ActionId;

/// What an action needs before it can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// The repository its issue is opened in.
    Repository,
    /// The issue of its item.
    Issue,
}

/// What filing an action does, given the actions its item already has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arrival {
    /// It is filed, and the actions named are cancelled: it takes their place.
    Insert {
        /// The actions it replaces.
        cancel: Vec<ActionId>,
    },
    /// It is not filed: the waiting action named already makes the same write.
    Drop {
        /// The action that makes its write.
        into: ActionId,
    },
}

/// The rules of one kind of action.
pub trait KindRules: Send + Sync {
    /// The kind these rules are for.
    fn kind(&self) -> ActionKind;

    /// Whether a different member can take over a departed author's write.
    fn transferable(&self) -> bool {
        true
    }

    /// What an action of this kind needs to run.
    fn needs(&self) -> Needs;

    /// Whether the action `me`, of this kind, waits for `other`, an unfinished action of the same
    /// item.
    fn waits_for(&self, me: &Action, other: &Action) -> bool;

    /// What filing an action of this kind does, given every action its item has.
    fn arrival(&self, on_item: &[Action]) -> Arrival;
}

/// The unfinished actions of `on_item` that hold `action` back: only actions on what `action`
/// writes on, the same item's issue or the same named issue or pull request, ever do. An action
/// runs once none does.
pub fn blockers<'a>(action: &Action, on_item: &'a [Action]) -> Vec<&'a Action> {
    let rules = action.payload.kind().rules();
    on_item
        .iter()
        .filter(|other| {
            other.id != action.id
                && other.on == action.on
                && !other.state.is_finished()
                && rules.waits_for(action, other)
        })
        .collect()
}

/// Whether `other` opens the item's issue: nothing else can be written before it is open.
fn opens_the_issue(other: &Action) -> bool {
    other.payload.kind() == ActionKind::CreateIssue
}

/// The unfinished action of `on_item` of kind `kind` in one of `states`, if any.
fn waiting(on_item: &[Action], kind: ActionKind, states: &[ActionState]) -> Option<ActionId> {
    on_item
        .iter()
        .find(|other| other.payload.kind() == kind && states.contains(&other.state))
        .map(|other| other.id)
}

/// Opening an issue: it waits for nothing, and an item has one unfinished at most.
#[derive(Debug, Clone, Copy)]
pub struct CreateIssueRules;

impl KindRules for CreateIssueRules {
    fn kind(&self) -> ActionKind {
        ActionKind::CreateIssue
    }

    fn needs(&self) -> Needs {
        Needs::Repository
    }

    fn waits_for(&self, _me: &Action, _other: &Action) -> bool {
        false
    }

    fn arrival(&self, on_item: &[Action]) -> Arrival {
        let unfinished: Vec<ActionState> = ActionState::ALL
            .into_iter()
            .filter(|state| !state.is_finished())
            .collect();
        match waiting(on_item, ActionKind::CreateIssue, &unfinished) {
            Some(into) => Arrival::Drop { into },
            None => Arrival::Insert { cancel: Vec::new() },
        }
    }
}

/// Writing the board row: it writes the row as the item is when it runs, so one waiting update
/// stands for every later one, and one waiting for its author's token gives way to a newer one.
/// It waits only for the issue, and nothing waits for it.
#[derive(Debug, Clone, Copy)]
pub struct SetFieldsRules;

impl KindRules for SetFieldsRules {
    fn kind(&self) -> ActionKind {
        ActionKind::SetFields
    }

    fn needs(&self) -> Needs {
        Needs::Issue
    }

    fn waits_for(&self, _me: &Action, other: &Action) -> bool {
        opens_the_issue(other)
    }

    fn arrival(&self, on_item: &[Action]) -> Arrival {
        let queued = [ActionState::Queued, ActionState::Held];
        if let Some(into) = waiting(on_item, ActionKind::SetFields, &queued) {
            return Arrival::Drop { into };
        }
        Arrival::Insert {
            cancel: on_item
                .iter()
                .filter(|other| {
                    other.payload.kind() == ActionKind::SetFields
                        && other.state == ActionState::WaitingForToken
                })
                .map(|other| other.id)
                .collect(),
        }
    }
}

/// Posting a comment: every comment is posted once the issue is open. One comment never waits for
/// another, so a comment filed later can be posted first while an earlier one waits, for its
/// author's token or for a retry.
#[derive(Debug, Clone, Copy)]
pub struct CommentRules;

impl KindRules for CommentRules {
    fn kind(&self) -> ActionKind {
        ActionKind::Comment
    }

    fn needs(&self) -> Needs {
        Needs::Issue
    }

    fn waits_for(&self, _me: &Action, other: &Action) -> bool {
        opens_the_issue(other)
    }

    fn arrival(&self, _on_item: &[Action]) -> Arrival {
        Arrival::Insert { cancel: Vec::new() }
    }
}

/// Closing the issue: it waits for the issue and for the comments its author filed before it, so
/// that what the author posted is on the issue before it closes.
#[derive(Debug, Clone, Copy)]
pub struct CloseRules;

impl KindRules for CloseRules {
    fn kind(&self) -> ActionKind {
        ActionKind::Close
    }

    fn needs(&self) -> Needs {
        Needs::Issue
    }

    fn waits_for(&self, me: &Action, other: &Action) -> bool {
        opens_the_issue(other)
            || (other.payload.kind() == ActionKind::Comment
                && other.id < me.id
                && other.author == me.author)
    }

    fn arrival(&self, _on_item: &[Action]) -> Arrival {
        Arrival::Insert { cancel: Vec::new() }
    }
}

/// Each label waits for its issue to open. Other label writes can proceed while it waits.
#[derive(Debug, Clone, Copy)]
pub struct AddIssueLabelRules;

impl KindRules for AddIssueLabelRules {
    fn transferable(&self) -> bool {
        false
    }

    fn kind(&self) -> ActionKind {
        ActionKind::AddIssueLabel
    }

    fn needs(&self) -> Needs {
        Needs::Issue
    }

    fn waits_for(&self, _me: &Action, other: &Action) -> bool {
        opens_the_issue(other)
    }

    fn arrival(&self, _on_item: &[Action]) -> Arrival {
        Arrival::Insert { cancel: Vec::new() }
    }
}
