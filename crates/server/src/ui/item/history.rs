//! An item's history as the page lists it, newest first: who did what, the reason they gave and
//! each field that changed.

use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;

use yw_app::named::NamedEvent;
use yw_app::use_cases::HistoryPage;
use yw_domain::event::EventKind;
use yw_domain::ids::ItemId;
use yw_domain::item::{FieldChange, ItemField, Stage};

use crate::percent::query_value;
use crate::ui::item::view::stage_words;
use crate::ui::language::event_words;
use crate::ui::links::PersonView;
use crate::ui::moments::{Moment, moment};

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

/// A field an event changed, in text; of a summary, the start.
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
            .map(FieldChange::shown)
            .map(|change| ChangeRow {
                field: field_words(change.field),
                before: change.before.unwrap_or_else(|| tr!("not set").to_owned()),
                after: change.after.unwrap_or_else(|| tr!("not set").to_owned()),
            })
            .collect::<Vec<_>>();
        if let (Some(from), Some(to)) = (stage_of(payload, "from"), stage_of(payload, "to")) {
            changes.push(ChangeRow {
                field: tr!("Stage"),
                before: stage_words(from).to_owned(),
                after: stage_words(to).to_owned(),
            });
        }
        Self {
            at: moment(named.event.at, now),
            who: (named.event.kind.done_by())
                .and_then(|member| named.members.get(&member))
                .map(PersonView::of),
            label: label_of(named),
            reason: reason_of(payload),
            changes,
        }
    }
}

/// What an event did, in words. What a check found is part of it: the words alone say only how it ended.
fn label_of(named: &NamedEvent) -> String {
    let words = event_words(&named.event.kind, &named.members);
    if let EventKind::QaTold(told) = &named.event.kind {
        format!("{words}: {}", told.summary)
    } else {
        words
    }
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
fn field_words(field: ItemField) -> &'static str {
    match field {
        ItemField::Title => tr!("Title"),
        ItemField::Priority => tr!("Priority"),
        ItemField::Severity => tr!("Severity"),
        ItemField::Module => tr!("Module"),
        ItemField::Environment => tr!("Environment"),
        ItemField::WorkType => tr!("Work type"),
        ItemField::Summary => tr!("Description"),
        ItemField::AreasHint => tr!("Areas"),
        ItemField::Parent => tr!("Part of"),
        ItemField::Labels => tr!("Labels"),
    }
}
