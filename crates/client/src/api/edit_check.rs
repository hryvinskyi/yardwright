//! The check of an edit before it is made: the paths, and the verdict on each.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::area::QualifiedArea;
use yw_domain::handle::Handle;
use yw_domain::hot_rule::{Note, Recipe};
use yw_domain::ids::{ItemId, SessionId};
use yw_domain::item::ExternalRef;
use yw_domain::paths::RelPath;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::report::MachineId;
use yw_domain::review::PrRef;
use yw_domain::session::CheckoutToken;
use yw_domain::worktree::{PoolId, WorktreeName};

/// `POST /v1/edit-check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EditCheckRequest {
    /// The caller's session.
    pub session_id: SessionId,
    /// The repository every path lies in.
    pub repo: RepoId,
    /// The paths, relative to that repository's root.
    pub paths: Vec<RelPath>,
    /// Whether the edits are being made, so what the check plans is recorded.
    pub reserve: bool,
    /// The checkout the edits are made in, which a check that reserves reports; none from a
    /// machine without an id, and none for a check that only asks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkout: Option<CheckoutToken>,
    /// The branch the checkout is on; none on a detached head.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<BranchName>,
    /// The worktree of the caller's pool the edits are made in, when the checkout is one; none
    /// for a check that only asks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<InWorktree>,
}

/// A worktree of one of the caller's pools, named as a take names its pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InWorktree {
    /// The machine the pool lives on.
    pub machine: MachineId,
    /// The pool, on that machine.
    pub pool: PoolId,
    /// The worktree's name.
    pub name: WorktreeName,
}

/// The checkout a request comes from and the branch it is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OnBranch {
    /// The repository.
    pub repo: RepoId,
    /// The branch.
    pub branch: BranchName,
}

/// `POST /v1/edit-check`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditCheck {
    /// One verdict per path, in the order asked.
    pub verdicts: Vec<PathVerdict>,
}

/// The verdict on one path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathVerdict {
    /// The path's repository.
    pub repo: RepoId,
    /// The path inside it.
    pub path: RelPath,
    /// The verdict.
    #[serde(flatten)]
    pub verdict: Verdict,
}

/// The name of a hot-file rule's kind (`warn-shared`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RuleKind(pub String);

/// Another member's live claim that edited the same file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toucher {
    /// The member.
    pub holder: Handle,
    /// The claim's item.
    pub item: ItemId,
    /// That item's reference, when it has one.
    #[serde(default)]
    pub item_ref: Option<ExternalRef>,
}

impl Toucher {
    /// How the item is named to a person: its reference, or `#<id>` for a local item.
    pub fn item_label(&self) -> String {
        self.item_ref
            .as_ref()
            .map_or_else(|| format!("#{}", self.item), ToString::to_string)
    }
}

/// The way on from a held path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeldReason {
    /// The holder's claim is in review: the area is free once its pull requests merge.
    InReview,
    /// Message the holder or ask for a grant.
    AskHolder,
    /// The caller's wide claim names the area: wait for the holder to acknowledge its
    /// announcement.
    AwaitingAck,
    /// The caller's claim waits for the holder's debt claim to hand the area over.
    AwaitingHandover,
    /// The holder's claim is debt work: declaring the area on the caller's feature claim asks for
    /// it.
    AskHandover,
    /// A way this client does not know yet.
    #[serde(other)]
    Other,
}

/// A verdict, tagged by `verdict`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    /// The member may edit.
    Allowed,
    /// The member may edit; a hot-file rule has something to say.
    AllowedWithNote {
        /// The rule's kind.
        rule: RuleKind,
        /// The rule's note.
        note: Option<Note>,
        /// The command that regenerates the file, for a rule that names one; a server before
        /// 0.1.11 names none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recipe: Option<Recipe>,
        /// Other members' live claims that edited the same file.
        touched_by: Vec<Toucher>,
    },
    /// The path needs a live claim first.
    NeedsClaim,
    /// Another member holds the path's area.
    HeldBy {
        /// The holder.
        holder: Option<Handle>,
        /// The holder's item.
        item: ItemId,
        /// The holder's item's reference, when it has one.
        #[serde(default)]
        item_ref: Option<ExternalRef>,
        /// The area.
        area: QualifiedArea,
        /// The way on.
        reason: HeldReason,
        /// For a holder in review, the pull requests their claim waits for.
        #[serde(default)]
        prs: Vec<PrRef>,
        /// For a debt holder, the item of the caller's feature claim to declare the area on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        claim: Option<ItemId>,
        /// Another member's claim that already waits for the holder to hand the area over.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        waiting: Option<Toucher>,
        /// When the caller's request goes to the arbiters if the area is not handed over by then.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "time::serde::rfc3339::option"
        )]
        escalates_at: Option<OffsetDateTime>,
    },
    /// The holder granted the member edits in the area.
    Granted {
        /// The holder who granted.
        by: Option<Handle>,
        /// The area.
        area: QualifiedArea,
    },
}

impl Verdict {
    /// Whether the member may go ahead with the edit.
    pub fn permits(&self) -> bool {
        matches!(
            self,
            Self::Allowed | Self::AllowedWithNote { .. } | Self::Granted { .. }
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_verdict_reads_its_tag_and_flattened_fields() {
        let verdict: PathVerdict = serde_json::from_value(json!({
            "repo": "api", "path": "src/billing/a.rs", "verdict": "held_by",
            "holder": "bob", "item": 3, "area": "api:billing", "reason": "ask_holder"
        }))
        .unwrap();
        assert_eq!(verdict.path.as_str(), "src/billing/a.rs");
        assert!(!verdict.verdict.permits());
        assert!(matches!(
            verdict.verdict,
            Verdict::HeldBy {
                item: ItemId(3),
                reason: HeldReason::AskHolder,
                ..
            }
        ));
        let unknown_reason: Verdict = serde_json::from_value(json!({
            "verdict": "held_by", "holder": null, "item": 3, "area": "api:billing",
            "reason": "wait_for_review"
        }))
        .unwrap();
        assert!(matches!(
            unknown_reason,
            Verdict::HeldBy {
                reason: HeldReason::Other,
                ..
            }
        ));
    }

    #[test]
    fn a_noted_verdict_reads_its_recipe_and_one_without_it() {
        let noted = |more: serde_json::Value| -> Verdict {
            let mut value = json!({
                "verdict": "allowed_with_note", "rule": "regenerate", "note": "never merge it",
                "touched_by": []
            });
            if let (Some(value), Some(more)) = (value.as_object_mut(), more.as_object()) {
                value.extend(more.clone());
            }
            serde_json::from_value(value).unwrap()
        };
        let Verdict::AllowedWithNote { recipe, .. } = noted(json!({"recipe": "make gen"})) else {
            panic!("not a noted verdict");
        };
        assert_eq!(recipe.as_ref().map(Recipe::as_str), Some("make gen"));
        let Verdict::AllowedWithNote { recipe, note, .. } = noted(json!({})) else {
            panic!("not a noted verdict");
        };
        assert_eq!(recipe, None, "a server before recipes names none");
        assert_eq!(note.as_ref().map(Note::as_str), Some("never merge it"));
    }

    #[test]
    fn a_verdict_with_a_field_this_client_does_not_know_still_reads() {
        let verdict: PathVerdict = serde_json::from_value(json!({
            "repo": "api", "path": "Cargo.lock", "verdict": "allowed_with_note",
            "rule": "regenerate", "note": null, "recipe": "make lock",
            "touched_by": [], "a_field_added_later": {"any": ["shape"]}
        }))
        .unwrap();
        assert!(verdict.verdict.permits());
        assert!(matches!(
            verdict.verdict,
            Verdict::AllowedWithNote {
                recipe: Some(_),
                ..
            }
        ));
        let plain: Verdict = serde_json::from_value(json!({
            "verdict": "allowed", "recipe": "make lock"
        }))
        .unwrap();
        assert_eq!(plain, Verdict::Allowed);
    }
}
