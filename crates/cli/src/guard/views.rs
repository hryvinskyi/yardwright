//! The client's answers as the guard reads them.

use std::collections::BTreeSet;

use yw_agent_host::SessionKey;
use yw_agent_host::ports::{
    ClaimLine, ClaimedDelivery as GuardClaim, GrantAskLine, HeldWay, HoldLine, InboxView,
    OfferLine, PathAnswer, Pending, PendingMessage, PortError, ReadyLine, SlotHoldLine,
    SlotHoldState, SlotLine, SlotOfferState, SlotState, SlotWaiterState, StatusView, TouchedBy,
    UnackedLine, UnreadLine, WideAreaLine, WideLine,
};
use yw_client::ClientError;
use yw_client::api::{
    Deliverable, HeldItem, HeldReason, Inbox, InboxRequest, NotReady, PendingOffer, Slot, Status,
    Verdict, WideAreaState,
};
use yw_client::state::{ClaimedDelivery, RememberedMessage};

use crate::failure::sentence;

/// The status as the guard reads it.
pub fn status(status: &Status) -> StatusView {
    let managed = status
        .live
        .iter()
        .filter(|held| held.claim.run.is_some())
        .map(|held| held.item.id)
        .collect::<BTreeSet<_>>();
    let line = |held: &HeldItem| ClaimLine {
        item: held.item.id,
        reference: held.item.external_ref.clone(),
        title: held.item.title.clone(),
        holder: held.claim.holder.clone(),
        areas: held.claim.areas.iter().cloned().collect(),
        prs: held
            .claim
            .review
            .as_ref()
            .map(|review| review.prs.iter().cloned().collect())
            .unwrap_or_default(),
        base_moved_by: status.moved_bases(held.item.id),
    };
    StatusView {
        live: status.live.iter().map(line).collect(),
        stale: status.stale.iter().map(line).collect(),
        holds: status
            .holds
            .iter()
            .map(|hold| HoldLine {
                area: hold.area.clone(),
                holder: hold.holder.clone(),
                item: hold.item,
                managed_run: managed.contains(&hold.item),
            })
            .collect(),
        wide: status
            .wide
            .iter()
            .map(|wide| WideLine {
                item: wide.item.id,
                reference: wide.item.external_ref.clone(),
                title: wide.item.title.clone(),
                holder: wide.claim.holder.clone(),
                reason: wide
                    .claim
                    .wide
                    .as_ref()
                    .map(|scope| scope.reason.clone())
                    .unwrap_or_default(),
                areas: wide
                    .areas
                    .iter()
                    .map(|area| WideAreaLine {
                        area: area.area.clone(),
                        holder: area.holder.clone(),
                        granted: area.state == WideAreaState::Granted,
                    })
                    .collect(),
            })
            .collect(),
        ready: status
            .ready
            .ready
            .iter()
            .map(|entry| ReadyLine {
                item: entry.item.id,
                reference: entry.item.external_ref.clone(),
                title: entry.item.title.clone(),
                priority: entry.item.priority,
                areas_hint: entry.item.areas_hint.iter().cloned().collect(),
                stale_holder: entry.stale_holder.clone(),
            })
            .collect(),
        blocked: count(status, |reason| {
            matches!(reason, NotReady::BlockedBy { .. })
        }),
        area_held: count(status, |reason| matches!(reason, NotReady::AreaHeld { .. })),
        slots: status
            .slots
            .iter()
            .map(|slot| SlotLine {
                slot: slot.name.clone(),
                hold: slot
                    .hold
                    .as_ref()
                    .filter(|hold| hold.slot == slot.name)
                    .map(|hold| SlotHoldLine {
                        holder: hold.holder.clone(),
                        purpose: hold.purpose.clone(),
                        expires_at: hold.expires_at,
                        last_seen: hold.last_seen,
                        stalled: hold.stalled,
                    }),
                waiting: slot
                    .queue
                    .iter()
                    .map(|waiter| (waiter.member.clone(), waiter.slot.clone()))
                    .collect(),
            })
            .collect(),
        integration_silent_since: status.integration_silent_since,
    }
}

/// How many open items nobody holds live are left out of the ready list for a reason `of` picks.
fn count(status: &Status, of: impl Fn(&NotReady) -> bool) -> u64 {
    let unheld = |reasons: &[NotReady]| {
        !reasons
            .iter()
            .any(|reason| matches!(reason, NotReady::Claimed { .. }))
    };
    let counted = status
        .ready
        .excluded
        .iter()
        .filter(|entry| unheld(&entry.reasons) && entry.reasons.iter().any(&of))
        .count();
    u64::try_from(counted).unwrap_or(u64::MAX)
}

/// What the guard asks the inbox for, and keeps on this machine: the conversations with unread
/// messages, the messages awaiting the member's acknowledgement, and the messages still to be
/// delivered to one of the member's sessions.
pub const GUARD_INBOX: InboxRequest = InboxRequest {
    unread: true,
    unacked: true,
    deliverable: true,
};

/// The conversations with unread messages from people and how many have unread messages from
/// yw, the messages awaiting an acknowledgement or still to be delivered, the grants asked of the
/// member that wait for their decision, and the deliveries this machine claimed, as the guard reads
/// them. A claim this yw cannot read back is left out. From a server that does not tell people's
/// unread messages from yw's, every unread message counts as from people, so that nothing unread
/// is hidden.
pub fn inbox(inbox: &Inbox, claims: &[ClaimedDelivery]) -> InboxView {
    let unread = inbox.unread();
    InboxView {
        unread_from_people: unread.from_people,
        people: inbox
            .threads
            .iter()
            .filter(|summary| summary.unread_people() > 0)
            .map(|summary| UnreadLine {
                thread: summary.thread.id,
                from: summary.last_unread_from.clone(),
                subject: summary.thread.subject.clone(),
            })
            .collect(),
        unread_from_dibs: unread.from_dibs,
        unacked: inbox
            .unacked
            .iter()
            .map(|unacked| UnackedLine {
                message: unacked.message.id,
                sender: unacked.message.author.clone(),
                from_dibs: unacked.message.system,
                subject: unacked.thread.subject.clone(),
                importance: unacked.message.importance,
            })
            .collect(),
        offers: inbox
            .offers
            .iter()
            .map(|offer| OfferLine {
                slot: offer.slot.clone(),
                until: offer.until,
            })
            .collect(),
        deliverable: inbox.deliverable.iter().map(pending_message).collect(),
        claims: claims.iter().filter_map(claimed).collect(),
        grant_asks: inbox
            .grant_asks
            .iter()
            .map(|ask| GrantAskLine {
                thread: ask.thread_id,
                asker: ask.asker.clone(),
                item: ask.item.id,
                reference: ask.item.external_ref.clone(),
                title: ask.item.title.clone(),
                area: ask.area.clone(),
                holder_item: ask.holder_item.id,
                holder_reference: ask.holder_item.external_ref.clone(),
                left_to_holder: ask.left_to_holder,
            })
            .collect(),
    }
}

/// A message still to be delivered, as the guard reads it.
pub fn pending_message(entry: &Deliverable) -> PendingMessage {
    remembered_message(&RememberedMessage {
        id: entry.message.id,
        thread: entry.thread.id,
        item: entry.thread.item,
        author: entry.message.author.clone(),
        system: entry.message.system,
        subject: entry.thread.subject.clone(),
        importance: entry.message.importance,
        awaiting_ack: entry.awaiting_ack,
        ack_grants: entry.ack_grants,
        body: entry.message.body.as_str().to_owned(),
    })
}

/// A remembered message, as the guard reads it.
fn remembered_message(message: &RememberedMessage) -> PendingMessage {
    PendingMessage {
        message: message.id,
        thread: message.thread,
        item: message.item,
        sender: message.author.clone(),
        from_dibs: message.system,
        subject: message.subject.clone(),
        importance: message.importance,
        awaiting_ack: message.awaiting_ack,
        ack_grants: message.ack_grants,
        body: message.body.clone(),
    }
}

/// A delivery this machine remembers, as the guard reads it: the message, or else the offer.
pub fn pending_of(
    message: Option<&RememberedMessage>,
    offer: Option<&PendingOffer>,
) -> Option<Pending> {
    match (message, offer) {
        (Some(message), _) => Some(Pending::Message(remembered_message(message))),
        (None, Some(offer)) => Some(Pending::Offer(OfferLine {
            slot: offer.slot.clone(),
            until: offer.until,
        })),
        (None, None) => None,
    }
}

/// What this machine remembers of a delivery: its message, or its offer.
pub fn remember_pending(pending: &Pending) -> (Option<RememberedMessage>, Option<PendingOffer>) {
    match pending {
        Pending::Message(message) => (Some(deliverable(message)), None),
        Pending::Offer(offer) => (
            None,
            Some(PendingOffer {
                slot: offer.slot.clone(),
                until: offer.until,
            }),
        ),
    }
}

/// A claim this machine remembers, as the guard reads it.
fn claimed(claim: &ClaimedDelivery) -> Option<GuardClaim> {
    let pending = pending_of(claim.message.as_ref(), claim.offer.as_ref())?;
    Some(GuardClaim {
        pending,
        host: claim.host.clone(),
        session: SessionKey::parse(&claim.session)?,
        won: claim.won,
        at: claim.at,
    })
}

/// A claim made for the guard, as this machine remembers it.
pub fn remembered(claim: &GuardClaim) -> ClaimedDelivery {
    let (message, offer) = remember_pending(&claim.pending);
    ClaimedDelivery {
        subject: claim.pending.subject().key(),
        host: claim.host.clone(),
        session: claim.session.as_str().to_owned(),
        won: claim.won,
        at: claim.at,
        message,
        offer,
    }
}

/// What a remembered claim keeps of a message: enough to show it once the server no longer lists
/// it.
fn deliverable(message: &PendingMessage) -> RememberedMessage {
    RememberedMessage {
        id: message.message,
        thread: message.thread,
        item: message.item,
        author: message.sender.clone(),
        system: message.from_dibs,
        subject: message.subject.clone(),
        importance: message.importance,
        awaiting_ack: message.awaiting_ack,
        ack_grants: message.ack_grants,
        body: message.body.clone(),
    }
}

/// Where each slot asked about stands, as the guard reads it.
pub fn slot_state(slot: &Slot) -> SlotState {
    SlotState {
        slot: slot.name.clone(),
        hold: slot.hold.as_ref().map(|hold| SlotHoldState {
            slot: hold.slot.clone(),
            holder: hold.holder.clone(),
            purpose: hold.purpose.clone(),
            session: hold.session_id,
            host: hold.host.clone(),
            item: hold.item,
            liveness: hold.liveness.clone(),
            taken_at: hold.taken_at,
            expires_at: hold.expires_at,
            last_seen: hold.last_seen,
            stalled: hold.stalled,
        }),
        queue: slot
            .queue
            .iter()
            .map(|waiter| SlotWaiterState {
                member: waiter.member.clone(),
                slot: waiter.slot.clone(),
                purpose: waiter.purpose.clone(),
                since: waiter.since,
                last_seen: waiter.last_seen,
            })
            .collect(),
        offer: slot.offer.as_ref().map(|offer| SlotOfferState {
            member: offer.member.clone(),
            slot: offer.slot.clone(),
            purpose: offer.purpose.clone(),
            until: offer.until,
        }),
    }
}

/// A verdict as the guard reads it.
pub fn answer(verdict: &Verdict) -> PathAnswer {
    match verdict {
        Verdict::Allowed => PathAnswer::Allowed,
        Verdict::AllowedWithNote {
            rule,
            note,
            recipe,
            touched_by,
        } => PathAnswer::Noted {
            rule: rule.0.clone(),
            note: note.clone(),
            recipe: recipe.clone(),
            touched_by: touched_by
                .iter()
                .map(|other| TouchedBy {
                    holder: other.holder.clone(),
                    item: other.item,
                    item_ref: other.item_ref.clone(),
                })
                .collect(),
        },
        Verdict::NeedsClaim => PathAnswer::NeedsClaim,
        Verdict::HeldBy {
            holder,
            item,
            item_ref,
            area,
            reason,
            prs,
            claim,
            waiting,
            escalates_at,
        } => PathAnswer::HeldBy {
            holder: holder.clone(),
            item: *item,
            item_ref: item_ref.clone(),
            area: area.clone(),
            way: match reason {
                HeldReason::InReview => HeldWay::InReview { prs: prs.clone() },
                HeldReason::AwaitingAck => HeldWay::AwaitingAck,
                HeldReason::AwaitingHandover => HeldWay::AwaitingHandover {
                    escalates_at: *escalates_at,
                },
                HeldReason::AskHandover => {
                    claim.map_or(HeldWay::AskHolder, |claim| HeldWay::AskHandover { claim })
                }
                HeldReason::AskHolder => match waiting {
                    Some(waiting) => HeldWay::WaitedFor {
                        waiter: waiting.holder.clone(),
                        claim: waiting.item,
                        claim_ref: waiting.item_ref.clone(),
                    },
                    None => HeldWay::AskHolder,
                },
                HeldReason::Other => HeldWay::AskHolder,
            },
        },
        Verdict::Granted { by, area } => PathAnswer::Granted {
            by: by.clone(),
            area: area.clone(),
        },
    }
}

/// A client failure as the guard reads it: no decision from the server, or a refusal with its
/// sentence and the way on.
pub fn port_error(error: &ClientError) -> PortError {
    let text = sentence(&error.to_string());
    if error.is_unavailable() {
        return PortError::Unavailable(text);
    }
    if matches!(error, ClientError::Unauthorized { .. }) {
        return PortError::Refused(format!("{text} Sign in again with yw login."));
    }
    PortError::Refused(text)
}

#[cfg(test)]
mod tests {
    use yw_client::ErrorDetails;
    use yw_domain::ids::ThreadId;

    use super::*;

    /// A live claim on item `id`, held by `holder`, as the status answer lists it.
    fn held(id: u64, holder: &str) -> serde_json::Value {
        serde_json::json!({
            "item": {"id": id, "ref": format!("gh:acme/widgets#{id}"), "title": "Work",
                     "status": "claimed", "created_by": holder,
                     "created_at": "2026-03-01T00:00:00Z"},
            "claim": {"item": id, "holder": holder, "session_id": 1, "host": "laptop",
                      "areas": [], "claimed_at": "2026-03-01T00:00:00Z",
                      "renewed_at": "2026-03-01T00:00:00Z",
                      "last_seen": "2026-03-01T00:00:00Z"}
        })
    }

    #[test]
    fn a_claims_line_names_the_merges_that_moved_its_base_and_no_other_overlap() {
        let party = |id: u64, holder: &str| {
            serde_json::json!({"id": id, "ref": format!("gh:acme/widgets#{id}"),
                               "title": "Work", "holder": holder})
        };
        let answer: Status = serde_json::from_value(serde_json::json!({
            "live": [held(1, "alice"), held(2, "bob")],
            "stale": [],
            "holds": [],
            "overlaps": [
                {"kind": "same_file", "items": [party(1, "alice"), party(2, "bob")],
                 "pr": null, "paths": ["default:a.rs"]},
                {"kind": "main_moved", "items": [party(2, "bob")],
                 "pr": "acme/widgets#9", "paths": ["default:b.rs"]},
                {"kind": "main_moved", "items": [party(2, "bob")],
                 "pr": "acme/widgets#7", "paths": ["default:c.rs"]}
            ]
        }))
        .unwrap();
        let view = status(&answer);
        let moved: Vec<Vec<String>> = view
            .live
            .iter()
            .map(|line| line.base_moved_by.iter().map(ToString::to_string).collect())
            .collect();
        assert_eq!(
            moved,
            [
                Vec::<String>::new(),
                vec!["acme/widgets#7".to_owned(), "acme/widgets#9".to_owned()]
            ],
            "alice's claim has only a collision; bob's base moved twice, named in order"
        );
    }

    #[test]
    fn a_debt_holders_verdict_carries_the_way_to_the_handover() {
        let held = |reason, claim| {
            answer(&Verdict::HeldBy {
                holder: None,
                item: yw_domain::ids::ItemId(7),
                item_ref: None,
                area: yw_domain::area::QualifiedArea::parse("api:billing").unwrap(),
                reason,
                prs: Vec::new(),
                claim,
                waiting: None,
                escalates_at: None,
            })
        };
        let way = |answer: PathAnswer| match answer {
            PathAnswer::HeldBy { way, .. } => way,
            other => panic!("not held: {other:?}"),
        };
        assert_eq!(
            way(held(HeldReason::AwaitingHandover, None)),
            HeldWay::AwaitingHandover { escalates_at: None }
        );
        assert_eq!(
            way(held(
                HeldReason::AskHandover,
                Some(yw_domain::ids::ItemId(42))
            )),
            HeldWay::AskHandover {
                claim: yw_domain::ids::ItemId(42)
            }
        );
        assert_eq!(
            way(held(HeldReason::AskHandover, None)),
            HeldWay::AskHolder,
            "without the claim to declare it on, the holder is asked"
        );
    }

    #[test]
    fn a_server_that_gives_no_decision_is_unavailable_and_a_refusal_is_not() {
        let unavailable = port_error(&ClientError::Unexpected {
            server: "https://yw.example.com".to_owned(),
            status: 403,
        });
        assert!(matches!(unavailable, PortError::Unavailable(_)));
        let refused = port_error(&ClientError::Refused {
            status: 422,
            code: "invalid".to_owned(),
            message: "that is not a path".to_owned(),
            details: Box::new(ErrorDetails::default()),
        });
        assert_eq!(
            refused,
            PortError::Refused("That is not a path.".to_owned())
        );
        let token = port_error(&ClientError::Unauthorized {
            message: "The token is not valid.".to_owned(),
        });
        assert!(token.to_string().ends_with("Sign in again with yw login."));
    }

    #[test]
    fn a_grant_asked_of_the_member_reaches_the_brief_and_an_older_server_lists_none() {
        let answer: Inbox = serde_json::from_value(serde_json::json!({
            "threads": [],
            "offers": [],
            "grant_asks": [{
                "thread_id": 31,
                "message_id": 41,
                "asker": "bob",
                "item": {"id": 2, "ref": "gh:acme/widgets#2", "title": "Refunds", "link": null},
                "area": "api:billing",
                "holder_item": {"id": 1, "ref": null, "title": "Billing", "link": null},
                "asked_at": "2026-03-02T10:00:00Z"
            }, {
                "thread_id": 32,
                "message_id": 42,
                "asker": "bob",
                "item": {"id": 2, "ref": "gh:acme/widgets#2", "title": "Refunds", "link": null},
                "area": "api:search",
                "holder_item": {"id": 1, "ref": null, "title": "Billing", "link": null},
                "asked_at": "2026-03-02T09:00:00Z",
                "left_to_holder": true
            }]
        }))
        .unwrap();
        let view = inbox(&answer, &[]);
        let line = |thread: u64, area: &str, left_to_holder: bool| GrantAskLine {
            thread: yw_domain::ids::ThreadId(thread),
            asker: "bob".parse().unwrap(),
            item: yw_domain::ids::ItemId(2),
            reference: Some(yw_domain::item::ExternalRef::parse("gh:acme/widgets#2").unwrap()),
            title: "Refunds".parse().unwrap(),
            area: yw_domain::area::QualifiedArea::parse(area).unwrap(),
            holder_item: yw_domain::ids::ItemId(1),
            holder_reference: None,
            left_to_holder,
        };
        assert_eq!(
            view.grant_asks,
            [line(31, "api:billing", false), line(32, "api:search", true)],
            "a server that does not say whether it is left to the member leaves it to yw"
        );
        let older: Inbox =
            serde_json::from_value(serde_json::json!({"threads": [], "offers": []})).unwrap();
        assert!(inbox(&older, &[]).grant_asks.is_empty());
    }

    /// A thread of an inbox answer, with `split` merged into it.
    fn thread(id: u64, subject: &str, unread: u64, split: serde_json::Value) -> serde_json::Value {
        let mut summary = serde_json::json!({
            "thread": {
                "id": id, "subject": subject, "item": null, "author": "alice",
                "to_project": false, "to": [], "created_at": "2026-03-02T09:00:00Z"
            },
            "messages": 9,
            "unread": unread,
            "last_message_at": "2026-03-02T10:00:00Z",
        });
        if let (Some(summary), Some(split)) = (summary.as_object_mut(), split.as_object()) {
            summary.extend(split.clone());
        }
        summary
    }

    #[test]
    fn the_brief_names_conversations_with_unread_from_people_and_counts_those_from_yw() {
        let answer: Inbox = serde_json::from_value(serde_json::json!({
            "threads": [
                thread(41, "Rates", 3, serde_json::json!({
                    "unread_from_people": 1, "unread_from_dibs": 2, "last_unread_from": "bob"
                })),
                thread(40, "Your claim on gh:acme/widgets#2", 4, serde_json::json!({
                    "unread_from_people": 0, "unread_from_dibs": 4, "last_unread_from": null
                })),
                thread(39, "Staging", 1, serde_json::json!({
                    "unread_from_people": 1, "unread_from_dibs": 0, "last_unread_from": "carol"
                })),
            ],
            "offers": [],
            "unread_conversations": {"from_people": 2, "from_dibs": 3}
        }))
        .unwrap();
        let view = inbox(&answer, &[]);
        assert_eq!(view.unread_from_people, 2);
        assert_eq!(
            view.unread_from_dibs, 3,
            "the server's count, not the threads'"
        );
        assert_eq!(
            view.people,
            [
                UnreadLine {
                    thread: ThreadId(41),
                    from: Some("bob".parse().unwrap()),
                    subject: "Rates".parse().unwrap(),
                },
                UnreadLine {
                    thread: ThreadId(39),
                    from: Some("carol".parse().unwrap()),
                    subject: "Staging".parse().unwrap(),
                },
            ]
        );
    }

    #[test]
    fn from_a_server_that_does_not_split_unread_every_unread_conversation_is_from_people() {
        let answer: Inbox = serde_json::from_value(serde_json::json!({
            "threads": [
                thread(41, "Rates", 3, serde_json::json!({})),
                thread(40, "Read already", 0, serde_json::json!({})),
            ],
            "offers": []
        }))
        .unwrap();
        let view = inbox(&answer, &[]);
        assert_eq!(view.unread_from_people, 1, "never zero while one is unread");
        assert_eq!(view.unread_from_dibs, 0);
        assert_eq!(
            view.people,
            [UnreadLine {
                thread: ThreadId(41),
                from: None,
                subject: "Rates".parse().unwrap(),
            }]
        );
    }
}
