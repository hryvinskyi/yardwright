//! An item's history as the page lists it, newest first: who did what, the reason they gave and
//! each field that changed. An event is read as the API publishes it — its kind and its payload —
//! so a kind the page has no wording for still shows, under its own name.

use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;

use yw_app::named::NamedEvent;
use yw_app::use_cases::HistoryPage;
use yw_domain::event::{EventKind, ItemCreated};
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::item::{FieldChange, ItemField, Stage};

use crate::ui::item::view::stage_words;
use crate::ui::links::{PersonView, query_value};
use crate::ui::moments::{Moment, moment};

/// What an absent value is called.
const NOTHING: &str = "not set";

/// A page of the history.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct HistoryView {
    /// The events, newest first.
    pub rows: Vec<HistoryRow>,
    /// The address of the page of older events, when there is one.
    pub older: Option<String>,
    /// The address of the newest page, when this is not it.
    pub newest: Option<String>,
}

/// An event of the history.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct HistoryRow {
    /// When it happened.
    pub at: Moment,
    /// The member who did it; none for what yw did on its own.
    pub who: Option<PersonView>,
    /// What was done.
    pub label: String,
    /// The reason given for it.
    pub reason: Option<String>,
    /// The fields it changed.
    pub changes: Vec<ChangeRow>,
}

/// A field an event changed, in text.
#[derive(Debug, Serialize)]
pub(in crate::ui) struct ChangeRow {
    /// The field's name.
    pub field: &'static str,
    /// Its value before.
    pub before: String,
    /// Its value after.
    pub after: String,
}

impl HistoryView {
    /// The page `page` of the history of the item `item`; `later` says it is not the newest page.
    pub fn of(page: &HistoryPage, item: ItemId, later: bool, now: OffsetDateTime) -> Self {
        let address = format!("/ui/items/{item}");
        Self {
            rows: page
                .events
                .iter()
                .map(|event| HistoryRow::of(event, now))
                .collect(),
            older: page
                .next
                .as_ref()
                .map(|cursor| format!("{address}?cursor={}", query_value(&cursor.to_string()))),
            newest: later.then_some(address),
        }
    }
}

impl HistoryRow {
    /// The row of an event seen at `now`.
    fn of(named: &NamedEvent, now: OffsetDateTime) -> Self {
        let written = serde_json::to_value(&named.event.kind).unwrap_or(Value::Null);
        let payload = written.get("payload").unwrap_or(&Value::Null);
        let mut changes = payload
            .get("changes")
            .and_then(|changes| serde_json::from_value::<Vec<FieldChange>>(changes.clone()).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|change| ChangeRow {
                field: field_words(change.field),
                before: change.before.unwrap_or_else(|| NOTHING.to_owned()),
                after: change.after.unwrap_or_else(|| NOTHING.to_owned()),
            })
            .collect::<Vec<_>>();
        if let (Some(from), Some(to)) = (stage_of(payload, "from"), stage_of(payload, "to")) {
            changes.push(ChangeRow {
                field: "Stage",
                before: stage_words(from).to_owned(),
                after: stage_words(to).to_owned(),
            });
        }
        Self {
            at: moment(named.event.at, now),
            who: member_of(payload, named).map(PersonView::of),
            label: match &named.event.kind {
                EventKind::ItemCreated(ItemCreated {
                    parent: Some(parent),
                    ..
                }) => format!("created the item as part of #{parent}"),
                kind => kind_words(kind.name()),
            },
            reason: reason_of(payload),
            changes,
        }
    }
}

/// The member an event names as its doer, when it names one.
fn member_of<'a>(payload: &Value, named: &'a NamedEvent) -> Option<&'a Handle> {
    ["by", "member"]
        .iter()
        .filter_map(|key| payload.get(key)?.as_u64())
        .find_map(|id| named.members.get(&MemberId(id)))
}

/// The reason an event gives: written plain, or by the member who lifted a hold.
fn reason_of(payload: &Value) -> Option<String> {
    let reason = payload.get("reason")?;
    reason
        .as_str()
        .or_else(|| reason.get("reason")?.as_str())
        .map(ToOwned::to_owned)
}

/// A stage an event's payload names under `key`.
fn stage_of(payload: &Value, key: &str) -> Option<Stage> {
    serde_json::from_value(payload.get(key)?.clone()).ok()
}

/// A field's name as the page shows it.
const fn field_words(field: ItemField) -> &'static str {
    match field {
        ItemField::Title => "Title",
        ItemField::Priority => "Priority",
        ItemField::Severity => "Severity",
        ItemField::Module => "Module",
        ItemField::Environment => "Environment",
        ItemField::WorkType => "Work type",
        ItemField::Summary => "Summary",
        ItemField::AreasHint => "Areas",
        ItemField::Parent => "Part of",
    }
}

/// What the doer of an event of this kind did, after their name. A kind the page has no wording
/// for is its own name with spaces.
fn kind_words(kind: &str) -> String {
    let words = match kind {
        "item_created" => "created the item",
        "item_updated" => "updated it from the tracker",
        "item_changed" => "changed its fields",
        "item_moved" => "moved it in the queue",
        "hold_set" => "put a hold on it",
        "hold_lifted" => "lifted a hold",
        "note_added" => "wrote a note",
        "linked" => "linked it to another item",
        "unlinked" => "took a link to another item back",
        "item_dropped" => "dropped it",
        "stage_changed" => "moved its stage",
        "evidence_given" => "gave evidence",
        "item_published" => "published it",
        "dependency_added" => "added a dependency",
        "dependency_removed" => "removed a dependency",
        "claimed" => "claimed it",
        "released" => "released the claim",
        "completed" => "completed it",
        "completed_by_merge" => "completed it by merging its pull request",
        "completed_by_close" => "completed it: the tracker closed it",
        "review_started" => "started a review",
        "review_ended" => "ended the review",
        "item_reopened" => "reopened it",
        "taken_over" => "took over the claim",
        "force_released" => "released the claim by force",
        "released_stale" => "released the claim, which had gone silent",
        "areas_handed_on" => "handed its areas on",
        other => return other.replace('_', " "),
    };
    words.to_owned()
}
