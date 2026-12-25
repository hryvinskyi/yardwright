//! The board's rows: a row yw never saw is taken as it stands, its values filling the fields the
//! item lacks, and a claimed item it shows ready for QA moves there; a row someone moved out of
//! the column yw wrote is put back, and each person who moved one is told, once a pass, that the
//! board follows yw.

use std::collections::BTreeMap;

use async_trait::async_trait;

use yw_domain::event::{EventKind, ItemUpdated};
use yw_domain::ids::{ItemId, MemberId, NoteId};
use yw_domain::item::{ChangeReason, EnvironmentName, ItemState, ModuleName, NoteText, WorkType};
use yw_domain::message::{Author, Importance, Recipients};
use yw_domain::settings::{ItemLists, ListKind};
use yw_domain::tracker::{
    ActionKind, ActionOn, ActionPayload, BoardFieldName, ColumnName, NewAction, RowProjection,
    RowSeen, RowVerdict, WrittenRow, adopted_stage, listed_name, row_verdict, shown_severity,
};

use super::Ingest;
use crate::error::AppError;
use crate::named::ItemName;
use crate::outbox;
use crate::ports::{BoardRow, IssueAt};
use crate::records::SourceKey;
use crate::use_cases::reader_pass::logins::Logins;
use crate::use_cases::reader_pass::{PassRun, PassStep, StepResult};
use crate::use_cases::writing::{Posted, SystemPost, titled_body};
use crate::work::Work;

/// Why an adopted row moves its item to ready for QA, as the item's history shows it.
const READY_ON_THE_BOARD: &str = "the board showed it ready for QA when yw first read its row";

/// A row someone moved, and the item it shows.
struct Moved {
    item: ItemName,
    shown: String,
    written: Option<String>,
}

/// Reads the board's rows.
pub(super) struct BoardStep<'a> {
    ingest: &'a Ingest,
}

impl<'a> BoardStep<'a> {
    pub(super) const fn new(ingest: &'a Ingest) -> Self {
        Self { ingest }
    }

    /// Takes `row`, which yw never saw, as it stands for `item`, in its own transaction.
    async fn adopt(&self, run: &PassRun<'_>, item: ItemId, row: &BoardRow) -> Result<(), AppError> {
        let ingest = self.ingest;
        let now = ingest.clock.now();
        let mut work = Work::begin_unattended(&*ingest.store, run.project).await?;
        let mut aggregate = work.aggregate(item).await?;
        let fields = run.tracker.fields();
        let written = RowProjection {
            column: row
                .column()
                .and_then(|column| ColumnName::parse(column).ok()),
            fields: [
                &fields.severity,
                &fields.module,
                &fields.environment,
                &fields.work_type,
            ]
            .into_iter()
            .flatten()
            .map(|name| (name.clone(), row.value(name.as_str()).map(str::to_owned)))
            .collect(),
        };
        work.put_tracker_row(
            run.project,
            &WrittenRow {
                item,
                row: written,
                at: now,
                adopted: true,
            },
        )
        .await?;
        let mut state = aggregate.state().clone();
        let unlisted = fill_fields(&mut state, row, run);
        if state != *aggregate.state() {
            work.save_item_state(run.project, &state).await?;
            work.record(
                now,
                EventKind::ItemUpdated(ItemUpdated {
                    item,
                    by: run.reader.id,
                    from_tracker: true,
                }),
            )
            .await?;
            aggregate = work.aggregate(item).await?;
        }
        for (field, value) in unlisted {
            let text = format!(
                "The board shows {field} \"{value}\" for this item, which the project does not list, so yw left the item's {field} empty."
            );
            if let Ok(text) = NoteText::parse(&text) {
                let id = NoteId(ingest.ids.next());
                let (note, events) =
                    aggregate.record_tracker_note(id, text, None, run.reader.id, now);
                let key = SourceKey::of_board_value(item, field);
                work.insert_note(run.project, &note, Some(&key)).await?;
                for event in events {
                    work.record(now, event).await?;
                }
            }
        }
        if let Some(target) =
            adopted_stage(row.column(), run.tracker.columns(), aggregate.state().stage)
            && let Ok(reason) = ChangeReason::parse(READY_ON_THE_BOARD)
        {
            let events = aggregate.adopt_stage(target, run.reader.id, reason, now)?;
            work.save_item(&aggregate, now, events).await?;
        }
        work.commit(&*ingest.notifier).await
    }

    /// Files, in its own transaction, the write that puts `item`'s row back as yw shows it, made
    /// under the reader's token.
    async fn write_back(&self, run: &PassRun<'_>, item: ItemId) -> Result<(), AppError> {
        let ingest = self.ingest;
        let mut work = Work::begin_unattended(&*ingest.store, run.project).await?;
        let action = NewAction {
            on: ActionOn::Item(item),
            key: None,
            author: None,
            payload: ActionPayload::SetFields,
            login: None,
            held: false,
            at: ingest.clock.now(),
        };
        outbox::enqueue(&mut *work, run.project, &action).await?;
        work.commit(&*ingest.notifier).await
    }

    /// Tells each member who moved rows that the board follows yw: in the item's conversation
    /// for one row, in one message listing them for several.
    async fn tell_movers(
        &self,
        run: &PassRun<'_>,
        moved: BTreeMap<MemberId, Vec<Moved>>,
    ) -> Result<(), AppError> {
        if moved.is_empty() {
            return Ok(());
        }
        let ingest = self.ingest;
        let now = ingest.clock.now();
        let mut work = Work::begin_unattended(&*ingest.store, run.project).await?;
        for (member, rows) in moved {
            let (item, lead) = match rows.as_slice() {
                [one] => (Some(one.item.id), one_moved(one)),
                _ => (None, several_moved(&rows)),
            };
            SystemPost {
                ids: Posted::next(&*ingest.ids),
                subject: "The board follows yw".to_owned(),
                item,
                on_behalf_of: Author::System,
                to: Recipients::Members([member].into()),
                body: titled_body(&lead, None)?,
                importance: Importance::Normal,
                ack_required: false,
            }
            .send(&mut work, now)
            .await?;
        }
        work.commit(&*ingest.notifier).await
    }
}

/// Fills, in `state`, each field the item lacks with the board's value for it, and answers each
/// field whose value names nothing the project lists, with that value.
fn fill_fields(
    state: &mut ItemState,
    row: &BoardRow,
    run: &PassRun<'_>,
) -> Vec<(&'static str, String)> {
    let fields = run.tracker.fields();
    let lists = run.settings.lists();
    let shown = |name: &Option<BoardFieldName>| {
        name.as_ref()
            .and_then(|name| row.value(name.as_str()))
            .map(str::to_owned)
    };
    let mut unlisted = Vec::new();
    if state.severity.is_none()
        && let Some(value) = shown(&fields.severity)
    {
        match shown_severity(&value) {
            Some(severity) => state.severity = Some(severity),
            None => unlisted.push(("severity", value)),
        }
    }
    if state.module.is_none()
        && let Some(value) = shown(&fields.module)
    {
        match listed(lists, ListKind::Modules, &value, ModuleName::parse) {
            Some(module) => state.module = Some(module),
            None => unlisted.push(("module", value)),
        }
    }
    if state.environment.is_none()
        && let Some(value) = shown(&fields.environment)
    {
        match listed(
            lists,
            ListKind::Environments,
            &value,
            EnvironmentName::parse,
        ) {
            Some(environment) => state.environment = Some(environment),
            None => unlisted.push(("environment", value)),
        }
    }
    if state.work_type.is_none()
        && let Some(value) = shown(&fields.work_type)
    {
        match listed(lists, ListKind::WorkTypes, &value, WorkType::parse) {
            Some(work_type) => state.work_type = Some(work_type),
            None => unlisted.push(("work type", value)),
        }
    }
    unlisted
}

/// The name of `list` the board's `value` names, parsed.
fn listed<T, E>(
    lists: &ItemLists,
    list: ListKind,
    value: &str,
    parse: impl FnOnce(&str, &ItemLists) -> Result<T, E>,
) -> Option<T> {
    let name = listed_name(lists.names(list), value)?;
    parse(name, lists).ok()
}

/// What the person who moved one row is told.
fn one_moved(moved: &Moved) -> String {
    format!(
        "You moved work item {label} \"{title}\" to \"{shown}\" on the board. The board follows yw, so yw put it back{back}. To move the work, change its stage in yw: yw stage {key} <stage> --reason <why>.",
        label = moved.item.label(),
        title = moved.item.title,
        shown = moved.shown,
        back = back_to(moved.written.as_deref()),
        key = moved.item.key(),
    )
}

/// What the person who moved several rows is told.
fn several_moved(rows: &[Moved]) -> String {
    let lines: Vec<String> = rows
        .iter()
        .map(|moved| {
            format!(
                "- {label} \"{title}\": moved to \"{shown}\", put back{back}",
                label = moved.item.label(),
                title = moved.item.title,
                shown = moved.shown,
                back = back_to(moved.written.as_deref()),
            )
        })
        .collect();
    format!(
        "You moved {count} work items on the board. The board follows yw, so yw put them back:\n{lines}\nTo move the work, change its stage in yw: yw stage <item> <stage> --reason <why>.",
        count = rows.len(),
        lines = lines.join("\n"),
    )
}

/// Where a row was put back, as a message says it.
fn back_to(written: Option<&str>) -> String {
    written.map_or_else(String::new, |column| format!(" in \"{column}\""))
}

#[async_trait]
impl PassStep for BoardStep<'_> {
    fn name(&self) -> String {
        "board".to_owned()
    }

    async fn run(&self, run: &mut PassRun<'_>) -> StepResult {
        let ingest = self.ingest;
        let board = run.tracker.board().clone();
        let read = ingest.reads.board_rows(&run.token, &board).await?;
        run.spent(read.allowance);
        let tracked: Vec<_> = run
            .tracker
            .repos()
            .iter()
            .map(|tracked| tracked.repo.clone())
            .collect();
        let mut to_adopt = Vec::new();
        let mut to_write: Vec<(ItemName, &BoardRow, Option<String>)> = Vec::new();
        let mut look = ingest.store.read().await?;
        for row in &read.value {
            if !tracked.contains(&row.repo) {
                continue;
            }
            let Some(record) = look
                .item_by_ref(run.project, &row.repo.issue(row.number))
                .await?
            else {
                continue;
            };
            let Some(stage) = look.item_stage(run.project, record.id).await? else {
                continue;
            };
            let written = look.tracker_row(run.project, record.id).await?;
            let waiting = look
                .tracker_actions_of(run.project, record.id)
                .await?
                .iter()
                .any(|action| {
                    action.payload.kind() == ActionKind::SetFields && !action.state.is_finished()
                });
            let column = written
                .as_ref()
                .map(|written| written.row.column.as_ref().map(ColumnName::as_str));
            let seen = RowSeen {
                written: column,
                shown: row.column(),
                stage,
                closed: row.closed,
                fields_waiting: waiting,
            };
            match row_verdict(&seen, run.tracker.columns()) {
                RowVerdict::Adopt => to_adopt.push((record.id, row)),
                RowVerdict::WriteBack => {
                    let back = column.flatten().map(str::to_owned);
                    to_write.push((ItemName::of(&record, &ingest.schemes), row, back));
                }
                RowVerdict::Leave => {}
            }
        }
        drop(look);
        for (item, row) in to_adopt {
            self.adopt(run, item, row).await?;
        }
        let logins = {
            let mut look = ingest.store.read().await?;
            Logins::of(&look.members(run.project).await?)
        };
        let mut movers = Vec::with_capacity(to_write.len());
        for (_, row, _) in &to_write {
            let issue = IssueAt {
                repo: row.repo.clone(),
                number: row.number,
            };
            let actor = ingest
                .reads
                .status_actor(&run.token, &board, &issue)
                .await?;
            run.spent(actor.allowance);
            movers.push(actor.value);
        }
        for (item, _, _) in &to_write {
            self.write_back(run, item.id).await?;
        }
        let mut moved: BTreeMap<MemberId, Vec<Moved>> = BTreeMap::new();
        for ((item, row, written), login) in to_write.into_iter().zip(movers) {
            let mover = login.and_then(|login| logins.member(&login));
            if let Some(mover) = mover {
                moved.entry(mover).or_default().push(Moved {
                    item,
                    shown: row.column().unwrap_or_default().to_owned(),
                    written,
                });
            }
        }
        self.tell_movers(run, moved).await?;
        Ok(())
    }
}
