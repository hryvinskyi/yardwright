//! The areas a claim made on the board does not simply get, and what it meets there.

use std::collections::BTreeSet;

use serde::Serialize;

use yw_app::use_cases::{HeldItem, StatusView};
use yw_domain::area::QualifiedArea;
use yw_domain::handle::Handle;
use yw_domain::handover::ClaimKind;

use crate::ui::links::{LinkContext, PersonView, TicketView};

/// How such an area stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Way {
    /// Another member's claim holds it and keeps it.
    Held,
    /// A claim waits for it already. An area waits for one claim at a time, so the server refuses
    /// it to any other.
    Waited,
    /// Every claim of another member that holds it hands it over: a new claim takes it too, and
    /// waits.
    HandedOver,
}

/// An area a claim made on the board does not simply get.
#[derive(Debug, Serialize)]
pub(super) struct TakenArea {
    /// The area, `repo:name`.
    area: String,
    /// How it stands.
    way: Way,
    /// Who holds the claim that holds the area or waits for it.
    holder: PersonView,
    /// The ticket of that claim.
    ticket: TicketView,
}

/// The areas a claim `viewer` makes on the board does not simply get, in order.
pub(super) fn taken(status: &StatusView, viewer: &Handle, links: &LinkContext) -> Vec<TakenArea> {
    let named: BTreeSet<_> = (status.live.iter().chain(&status.stale))
        .flat_map(|held| {
            let claim = &held.claim.claim;
            claim.areas.iter().chain(claim.pending.keys())
        })
        .collect();
    named
        .into_iter()
        .filter_map(|area| {
            let (way, held) = way(area, status, viewer)?;
            let item = &held.item.item;
            Some(TakenArea {
                area: area.to_string(),
                way,
                holder: PersonView::of(&held.claim.holder),
                ticket: TicketView::of(item.id, item.external_ref.as_ref(), links),
            })
        })
        .collect()
}

/// How `area` stands for a claim `viewer` makes on the board, with the claim that makes it so;
/// `None` when they simply get it. Such a claim is of the kind a claim has when nobody names one. A
/// silent claim holds nothing, but what it waits for stays its own until the wait is withdrawn.
pub(super) fn way<'a>(
    area: &QualifiedArea,
    status: &'a StatusView,
    viewer: &Handle,
) -> Option<(Way, &'a HeldItem)> {
    let waiting = (status.live.iter().chain(&status.stale))
        .find(|held| held.claim.claim.waits_for(area))
        .map(|held| (Way::Waited, held));
    let holders = || {
        (status.live.iter())
            .filter(|held| held.claim.holder != *viewer && held.claim.claim.holds(area))
    };
    let keeping = || {
        holders()
            .find(|held| !ClaimKind::default().takes_from(held.claim.claim.kind))
            .map(|held| (Way::Held, held))
    };
    let handing_over = || holders().next().map(|held| (Way::HandedOver, held));
    waiting.or_else(keeping).or_else(handing_over)
}
