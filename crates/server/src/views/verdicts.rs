//! The verdicts of an edit check.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::named::NamedVerdict;
use yw_domain::area::QualifiedArea;
use yw_domain::edit::{HeldReason, Verdict};
use yw_domain::handle::Handle;
use yw_domain::hot_rule::{HotRuleKind, Note, Recipe};
use yw_domain::ids::ItemId;
use yw_domain::item::ExternalRef;
use yw_domain::repo::RepoId;
use yw_domain::review::PrRef;

/// A member's live claim on an item.
#[derive(Debug, Serialize)]
pub struct HolderView {
    /// The member.
    pub holder: Handle,
    /// The item.
    pub item: ItemId,
    /// The item's reference, when it has one.
    pub item_ref: Option<ExternalRef>,
}

/// The verdict on one path.
#[derive(Debug, Serialize)]
pub struct PathVerdictView {
    /// The path's repository.
    pub repo: RepoId,
    /// The path inside it.
    pub path: String,
    /// The verdict.
    #[serde(flatten)]
    pub verdict: VerdictView,
}

/// A verdict, tagged by `verdict`.
#[derive(Debug, Serialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum VerdictView {
    /// The member may edit.
    Allowed,
    /// The member may edit; a hot-file rule has something to say.
    AllowedWithNote {
        /// The rule's kind.
        rule: HotRuleKind,
        /// The rule's note.
        note: Option<Note>,
        /// The command that regenerates the file, for a rule that names one.
        #[serde(skip_serializing_if = "Option::is_none")]
        recipe: Option<Recipe>,
        /// Other members' live claims that edited the same file.
        touched_by: Vec<HolderView>,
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
        item_ref: Option<ExternalRef>,
        /// The area.
        area: QualifiedArea,
        /// The way on: `in_review`, the holder's claim is in review and the area is free once its
        /// pull requests merge; `ask_holder`, message the holder or ask for a grant;
        /// `awaiting_ack`, the caller's wide claim names the area and the holder has not
        /// acknowledged its announcement; `awaiting_handover`, the caller's claim waits for the
        /// holder's debt claim to hand the area over; `ask_handover`, the holder's claim is debt
        /// work, and declaring the area on the caller's feature claim `claim` asks for it.
        reason: &'static str,
        /// For `in_review`, the pull requests the holder's claim recorded; empty otherwise.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        prs: Vec<PrRef>,
        /// For `ask_handover`, the item of the caller's feature claim to declare the area on.
        #[serde(skip_serializing_if = "Option::is_none")]
        claim: Option<ItemId>,
        /// For `ask_holder`, the claim of another member that already waits for the holder to
        /// hand the area over, when one does.
        #[serde(skip_serializing_if = "Option::is_none")]
        waiting: Option<Box<HolderView>>,
        /// For `awaiting_handover`, when the request goes to the arbiters if the area is not
        /// handed over by then; absent before the holder was asked and once it was escalated.
        #[serde(
            skip_serializing_if = "Option::is_none",
            serialize_with = "time::serde::rfc3339::option::serialize"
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

impl PathVerdictView {
    /// The view of one path's verdict.
    pub fn of(named: NamedVerdict) -> Self {
        let path = named.verdict.path;
        let view = match named.verdict.verdict {
            Verdict::Allowed => VerdictView::Allowed,
            Verdict::AllowedWithNote {
                rule,
                note,
                recipe,
                touched_by,
            } => VerdictView::AllowedWithNote {
                rule,
                note,
                recipe,
                touched_by: touched_by
                    .into_iter()
                    .zip(named.touched_by)
                    .zip(
                        named
                            .touched_refs
                            .into_iter()
                            .chain(std::iter::repeat(None)),
                    )
                    .map(|((holder, handle), item_ref)| HolderView {
                        holder: handle,
                        item: holder.item,
                        item_ref,
                    })
                    .collect(),
            },
            Verdict::NeedsClaim => VerdictView::NeedsClaim,
            Verdict::HeldBy {
                item, area, reason, ..
            } => VerdictView::HeldBy {
                holder: named.member,
                item,
                item_ref: named.item_ref,
                area,
                reason: reason.code(),
                claim: match &reason {
                    HeldReason::AskHandover { claim } => Some(*claim),
                    HeldReason::InReview { .. }
                    | HeldReason::AskHolder { .. }
                    | HeldReason::AwaitingAck
                    | HeldReason::AwaitingHandover { .. } => None,
                },
                waiting: match &reason {
                    HeldReason::AskHolder { waiting } => {
                        let waiting = waiting.as_ref().zip(named.waiting);
                        waiting.map(|(waiting, (holder, item_ref))| {
                            Box::new(HolderView {
                                holder,
                                item: waiting.item,
                                item_ref,
                            })
                        })
                    }
                    HeldReason::InReview { .. }
                    | HeldReason::AwaitingAck
                    | HeldReason::AwaitingHandover { .. }
                    | HeldReason::AskHandover { .. } => None,
                },
                escalates_at: match &reason {
                    HeldReason::AwaitingHandover { escalates_at } => *escalates_at,
                    HeldReason::InReview { .. }
                    | HeldReason::AskHolder { .. }
                    | HeldReason::AwaitingAck
                    | HeldReason::AskHandover { .. } => None,
                },
                prs: match reason {
                    HeldReason::InReview { prs } => prs,
                    HeldReason::AskHolder { .. }
                    | HeldReason::AwaitingAck
                    | HeldReason::AwaitingHandover { .. }
                    | HeldReason::AskHandover { .. } => Vec::new(),
                },
            },
            Verdict::Granted { area, .. } => VerdictView::Granted {
                by: named.member,
                area,
            },
        };
        Self {
            repo: path.repo,
            path: path.path.as_str().to_owned(),
            verdict: view,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::datetime;

    use yw_domain::claim::Holder;
    use yw_domain::edit::PathVerdict;
    use yw_domain::hot_rule::HotRuleRegistry;
    use yw_domain::ids::MemberId;
    use yw_domain::paths::RepoPath;

    use super::*;

    fn handle(text: &str) -> Handle {
        Handle::parse(text).unwrap()
    }

    #[test]
    fn a_verdict_is_tagged_and_flattened() {
        let named = NamedVerdict {
            verdict: PathVerdict {
                path: RepoPath::parse("api:src/billing/a.rs").unwrap(),
                verdict: Verdict::HeldBy {
                    member: MemberId(2),
                    item: ItemId(3),
                    area: QualifiedArea::parse("api:billing").unwrap(),
                    reason: HeldReason::AskHolder { waiting: None },
                },
            },
            member: Some(handle("bob")),
            item_ref: Some(ExternalRef::parse("gh:acme/api#3").unwrap()),
            touched_by: Vec::new(),
            touched_refs: Vec::new(),
            waiting: None,
        };
        assert_eq!(
            serde_json::to_value(PathVerdictView::of(named)).unwrap(),
            json!({
                "repo": "api", "path": "src/billing/a.rs", "verdict": "held_by",
                "holder": "bob", "item": 3, "item_ref": "gh:acme/api#3",
                "area": "api:billing", "reason": "ask_holder"
            })
        );
        let reviewing = NamedVerdict {
            verdict: PathVerdict {
                path: RepoPath::parse("api:src/billing/a.rs").unwrap(),
                verdict: Verdict::HeldBy {
                    member: MemberId(2),
                    item: ItemId(3),
                    area: QualifiedArea::parse("api:billing").unwrap(),
                    reason: HeldReason::InReview {
                        prs: vec![PrRef::parse("acme/api#12").unwrap()],
                    },
                },
            },
            member: Some(handle("bob")),
            item_ref: None,
            touched_by: Vec::new(),
            touched_refs: Vec::new(),
            waiting: None,
        };
        let view = serde_json::to_value(PathVerdictView::of(reviewing)).unwrap();
        assert_eq!(
            (&view["reason"], &view["prs"]),
            (&json!("in_review"), &json!(["acme/api#12"]))
        );
        let held_while_waited = |reason| NamedVerdict {
            verdict: PathVerdict {
                path: RepoPath::parse("api:src/billing/a.rs").unwrap(),
                verdict: Verdict::HeldBy {
                    member: MemberId(2),
                    item: ItemId(3),
                    area: QualifiedArea::parse("api:billing").unwrap(),
                    reason,
                },
            },
            member: Some(handle("bob")),
            item_ref: None,
            touched_by: Vec::new(),
            touched_refs: Vec::new(),
            waiting: Some((handle("carol"), None)),
        };
        let view = serde_json::to_value(PathVerdictView::of(held_while_waited(
            HeldReason::AskHolder {
                waiting: Some(Holder {
                    member: MemberId(4),
                    item: ItemId(9),
                }),
            },
        )))
        .unwrap();
        assert_eq!(view["reason"], "ask_holder");
        assert_eq!(
            view["waiting"],
            json!({"holder": "carol", "item": 9, "item_ref": null})
        );
        let view = serde_json::to_value(PathVerdictView::of(held_while_waited(
            HeldReason::AwaitingHandover {
                escalates_at: Some(datetime!(2026-01-02 03:36:00 UTC)),
            },
        )))
        .unwrap();
        assert_eq!(view["escalates_at"], "2026-01-02T03:36:00Z");
        assert!(view.get("waiting").is_none());
    }

    #[test]
    fn the_editors_of_a_shared_file_are_named_in_order() {
        let kind = HotRuleRegistry::standard().kind("warn-shared").unwrap();
        let named = NamedVerdict {
            verdict: PathVerdict {
                path: RepoPath::parse("api:Cargo.lock").unwrap(),
                verdict: Verdict::AllowedWithNote {
                    rule: kind,
                    note: None,
                    recipe: None,
                    touched_by: vec![
                        Holder {
                            member: MemberId(1),
                            item: ItemId(4),
                        },
                        Holder {
                            member: MemberId(2),
                            item: ItemId(6),
                        },
                    ],
                },
            },
            member: None,
            item_ref: None,
            touched_by: vec![handle("alice"), handle("bob")],
            touched_refs: vec![Some(ExternalRef::parse("gh:acme/api#4").unwrap()), None],
            waiting: None,
        };
        assert_eq!(
            serde_json::to_value(PathVerdictView::of(named)).unwrap()["touched_by"],
            json!([
                {"holder": "alice", "item": 4, "item_ref": "gh:acme/api#4"},
                {"holder": "bob", "item": 6, "item_ref": null}
            ])
        );
    }
}
