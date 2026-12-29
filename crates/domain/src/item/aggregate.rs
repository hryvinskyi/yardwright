//! The item aggregate: an item's fields, order, stage and holds, and every change made to them.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::error::ItemError;
use super::hold::{Fact, Hold, HoldKind, LiftReason, NeedsPerson, UntilItem};
use super::link::LinkKind;
use super::note::{Note, NoteText};
use super::qa::{QaOutcome, QaReport};
use super::rank::Rank;
use super::stage::Stage;
use super::values::{
    ChangeReason, DropReason, EnvironmentName, Evidence, EvidenceDigest, HoldText, ModuleName,
    Severity, Summary, WorkType,
};
use super::{ExternalRef, ItemRepository, ItemStatus, Priority, SourceId, SourceStatus, Title};
use crate::area::QualifiedArea;
use crate::event::{
    EventKind, EvidenceGiven, HoldLifted, HoldSet, ItemChanged, ItemDropped, ItemMoved, Linked,
    QaTold, StageChanged,
};
use crate::ids::{HoldId, ItemId, MemberId, NoteId};
use crate::label::LabelName;
use crate::member::ExternalLogin;
use crate::review::PrRef;

/// Everything an item holds, as it is stored. [`Item::restore`] checks it before any change is
/// made to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemState {
    /// Its local id.
    pub id: ItemId,
    /// Its reference in an outside tracker; unique within the project.
    pub external_ref: Option<ExternalRef>,
    /// Its title.
    pub title: Title,
    /// Its claim state.
    pub status: ItemStatus,
    /// The repository it belongs to, as its reference said when it was created.
    pub repository: ItemRepository,
    /// The areas the work will probably touch.
    pub areas_hint: BTreeSet<QualifiedArea>,
    /// How soon it should be done; it decides where a new item is placed, and nothing after.
    pub priority: Priority,
    /// The outside tracker's own state of it.
    pub source_status: Option<SourceStatus>,
    /// Whether the outside tracker closed it.
    pub closed: bool,
    /// The source an importer listed it from.
    pub source: Option<SourceId>,
    /// Who created it.
    pub created_by: MemberId,
    /// The login its issue was opened under on the tracker, when it was made from an issue that
    /// someone who is no member opened: it is then created by the tracker's reader.
    pub tracker_author: Option<ExternalLogin>,
    /// When it was created.
    pub created_at: OffsetDateTime,
    /// How severe the problem is.
    pub severity: Option<Severity>,
    /// The module it belongs to.
    pub module: Option<ModuleName>,
    /// Where its symptom was reported.
    pub environment: Option<EnvironmentName>,
    /// The kind of work it is.
    pub work_type: Option<WorkType>,
    /// What it is about.
    pub summary: Summary,
    /// The item it is part of.
    pub parent: Option<ItemId>,
    /// Its labels.
    pub labels: BTreeSet<LabelName>,
    /// Its place in the queue.
    pub rank: Rank,
    /// Why it is not ready, in the order the holds were set.
    pub holds: Vec<Hold>,
    /// How far its work got.
    pub stage: Stage,
    /// The digests of the evidence given on it.
    pub evidence: BTreeSet<EvidenceDigest>,
    /// What the last check of its work came to.
    pub qa: Option<QaOutcome>,
}

/// A field of an item a member may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemField {
    /// The title.
    Title,
    /// The priority.
    Priority,
    /// The severity.
    Severity,
    /// The module.
    Module,
    /// The environment.
    Environment,
    /// The work type.
    WorkType,
    /// The summary.
    Summary,
    /// The areas hint.
    AreasHint,
    /// The item it is part of, written `#40`.
    Parent,
    /// The labels, by name, written `bug, needs design`.
    Labels,
}

/// One field of a change: its value before and after, in text, `None` for no value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldChange {
    /// The field.
    pub field: ItemField,
    /// Its value before.
    pub before: Option<String>,
    /// Its value after.
    pub after: Option<String>,
}

impl FieldChange {
    /// The change as it is shown: of a summary, which may be long, the start of each text; of any
    /// other field, both values whole.
    #[must_use]
    pub fn shown(self) -> Self {
        let start = |text: String| Summary::start_of(&text).into_owned();
        match self.field {
            ItemField::Summary => Self {
                field: self.field,
                before: self.before.map(start),
                after: self.after.map(start),
            },
            ItemField::Title
            | ItemField::Priority
            | ItemField::Severity
            | ItemField::Module
            | ItemField::Environment
            | ItemField::WorkType
            | ItemField::AreasHint
            | ItemField::Parent
            | ItemField::Labels => self,
        }
    }
}

/// What to do with a field that may have no value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldEdit<T> {
    /// Give it this value.
    Set(T),
    /// Take its value away.
    Clear,
}

impl<T> FieldEdit<T> {
    fn into_value(self) -> Option<T> {
        match self {
            Self::Set(value) => Some(value),
            Self::Clear => None,
        }
    }
}

/// The fields a member asks to change; a field left `None` is not touched. An empty summary takes
/// the summary away.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemChanges {
    /// The title.
    pub title: Option<Title>,
    /// The priority.
    pub priority: Option<Priority>,
    /// The severity.
    pub severity: Option<FieldEdit<Severity>>,
    /// The module.
    pub module: Option<FieldEdit<ModuleName>>,
    /// The environment.
    pub environment: Option<FieldEdit<EnvironmentName>>,
    /// The work type.
    pub work_type: Option<FieldEdit<WorkType>>,
    /// The summary.
    pub summary: Option<Summary>,
    /// The summary the change was made from, empty for none: an item that has another by now is not
    /// changed at all, unless that is already the one the change asks for.
    pub only_from_summary: Option<Summary>,
    /// The areas hint.
    pub areas_hint: Option<BTreeSet<QualifiedArea>>,
    /// The item it is part of, which [`may_be_part`](super::may_be_part) decided it may be.
    pub parent: Option<FieldEdit<ItemId>>,
    /// All the labels it is to have, which [`labelled`](crate::label::labelled) decided it may.
    pub labels: Option<BTreeSet<LabelName>>,
}

/// An open item as the queue holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Queued<'a> {
    /// How soon it should be done.
    pub priority: Priority,
    /// Its place.
    pub rank: &'a Rank,
}

/// The neighbours a new item of `priority` goes between, given the project's open items in queue
/// order: after the last of them whose priority is the same or higher (a lower number), and
/// before the one after it. With none such it goes first; an empty queue gives no neighbours.
/// The queue's order is followed as it is, even where members moved items out of priority order.
pub fn placement<'a>(
    priority: Priority,
    queue: &[Queued<'a>],
) -> (Option<&'a Rank>, Option<&'a Rank>) {
    match queue.iter().rposition(|queued| queued.priority <= priority) {
        Some(last) => (
            Some(queue[last].rank),
            queue.get(last + 1).map(|queued| queued.rank),
        ),
        None => (None, queue.first().map(|queued| queued.rank)),
    }
}

/// A work item. Every change goes through a method that checks it, applies it whole or not at
/// all, and returns the events it causes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    state: ItemState,
}

impl Item {
    /// The item, from its stored state.
    ///
    /// # Errors
    /// [`ItemError::StageMismatch`] when its stage does not go with its claim state.
    pub fn restore(state: ItemState) -> Result<Self, ItemError> {
        if state.stage.admits(state.status) {
            Ok(Self { state })
        } else {
            Err(ItemError::StageMismatch {
                stage: state.stage,
                status: state.status,
            })
        }
    }

    /// What it holds.
    pub fn state(&self) -> &ItemState {
        &self.state
    }

    /// What it holds, to store.
    pub fn into_state(self) -> ItemState {
        self.state
    }

    /// Its id.
    pub fn id(&self) -> ItemId {
        self.state.id
    }

    /// Changes the fields `changes` names to the values it gives. Every field whose value
    /// differs is recorded in one change, with its value before and after; a change that alters
    /// nothing records nothing.
    ///
    /// # Errors
    /// [`ItemError::SummaryEditedMeanwhile`] when the item's summary is neither the one the change
    /// was made from nor already the one it asks for.
    pub fn edit(
        &mut self,
        changes: ItemChanges,
        by: MemberId,
        reason: ChangeReason,
    ) -> Result<Vec<EventKind>, ItemError> {
        let state = &mut self.state;
        if let Some(read) = &changes.only_from_summary
            && *read != state.summary
            && changes.summary.as_ref() != Some(&state.summary)
        {
            return Err(ItemError::SummaryEditedMeanwhile);
        }
        let mut recorded = Vec::new();
        if let Some(title) = changes.title {
            swap(
                &mut recorded,
                ItemField::Title,
                &mut state.title,
                title,
                |t| Some(t.to_string()),
            );
        }
        if let Some(priority) = changes.priority {
            swap(
                &mut recorded,
                ItemField::Priority,
                &mut state.priority,
                priority,
                |p| Some(p.to_string()),
            );
        }
        if let Some(edit) = changes.severity {
            swap(
                &mut recorded,
                ItemField::Severity,
                &mut state.severity,
                edit.into_value(),
                |s| s.map(|s| s.to_string()),
            );
        }
        if let Some(edit) = changes.module {
            swap(
                &mut recorded,
                ItemField::Module,
                &mut state.module,
                edit.into_value(),
                |m| m.as_ref().map(ToString::to_string),
            );
        }
        if let Some(edit) = changes.environment {
            swap(
                &mut recorded,
                ItemField::Environment,
                &mut state.environment,
                edit.into_value(),
                |e| e.as_ref().map(ToString::to_string),
            );
        }
        if let Some(edit) = changes.work_type {
            swap(
                &mut recorded,
                ItemField::WorkType,
                &mut state.work_type,
                edit.into_value(),
                |w| w.as_ref().map(ToString::to_string),
            );
        }
        if let Some(summary) = changes.summary {
            swap(
                &mut recorded,
                ItemField::Summary,
                &mut state.summary,
                summary,
                |s| (!s.is_none()).then(|| s.to_string()),
            );
        }
        if let Some(edit) = changes.parent {
            swap(
                &mut recorded,
                ItemField::Parent,
                &mut state.parent,
                edit.into_value(),
                |parent| parent.map(|parent| format!("#{parent}")),
            );
        }
        if let Some(labels) = changes.labels {
            swap(
                &mut recorded,
                ItemField::Labels,
                &mut state.labels,
                labels,
                |labels| listed(labels, ", "),
            );
        }
        if let Some(areas) = changes.areas_hint {
            swap(
                &mut recorded,
                ItemField::AreasHint,
                &mut state.areas_hint,
                areas,
                |areas| listed(areas, " "),
            );
        }
        if recorded.is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![EventKind::ItemChanged(ItemChanged {
            item: state.id,
            by,
            reason,
            changes: recorded,
        })])
    }

    /// Moves the item between two neighbours of the queue. Only its own rank changes.
    ///
    /// # Errors
    /// [`ItemError::RanksOutOfOrder`] when `lower` does not come before `upper`.
    pub fn move_between(
        &mut self,
        lower: Option<&Rank>,
        upper: Option<&Rank>,
        by: MemberId,
        reason: ChangeReason,
        _now: OffsetDateTime,
    ) -> Result<Vec<EventKind>, ItemError> {
        let after = Rank::between(lower, upper)?;
        let before = std::mem::replace(&mut self.state.rank, after.clone());
        Ok(vec![EventKind::ItemMoved(ItemMoved {
            item: self.state.id,
            by,
            reason,
            before,
            after,
        })])
    }

    /// Holds the item until what `kind` waits for happens, or a member lifts the hold.
    pub fn hold(
        &mut self,
        id: HoldId,
        kind: HoldKind,
        text: HoldText,
        by: MemberId,
        now: OffsetDateTime,
    ) -> Vec<EventKind> {
        self.state.holds.push(Hold {
            id,
            kind: kind.clone(),
            text: text.clone(),
            set_by: by,
            set_at: now,
        });
        vec![EventKind::HoldSet(HoldSet {
            item: self.state.id,
            hold: id,
            kind,
            text,
            by,
        })]
    }

    /// A member lifts a hold, of whatever kind.
    ///
    /// # Errors
    /// [`ItemError::HoldNotFound`] when the item holds no such hold.
    pub fn lift(
        &mut self,
        hold: HoldId,
        by: MemberId,
        reason: ChangeReason,
        _now: OffsetDateTime,
    ) -> Result<Vec<EventKind>, ItemError> {
        let at = self
            .state
            .holds
            .iter()
            .position(|held| held.id == hold)
            .ok_or(ItemError::HoldNotFound { hold })?;
        self.state.holds.remove(at);
        Ok(vec![EventKind::HoldLifted(HoldLifted {
            item: self.state.id,
            hold,
            by: Some(by),
            reason: LiftReason::Member { reason },
        })])
    }

    /// Lifts every hold `fact` meets, each with the fact as its reason. A hold that needs a
    /// person is met by no fact.
    pub fn apply_fact(&mut self, fact: &Fact<'_>) -> Vec<EventKind> {
        let item = self.state.id;
        let (lifted, kept): (Vec<Hold>, Vec<Hold>) = std::mem::take(&mut self.state.holds)
            .into_iter()
            .partition(|hold| hold.kind.lifted_by(fact));
        self.state.holds = kept;
        lifted
            .into_iter()
            .map(|hold| {
                EventKind::HoldLifted(HoldLifted {
                    item,
                    hold: hold.id,
                    by: None,
                    reason: fact.reason(),
                })
            })
            .collect()
    }

    /// Hands the holds that wait for `dropped`, an item dropped into `into`, to `into`: each now
    /// waits for `into` to reach the same point, as set again by `by`, and keeps its id, its text
    /// and its place. One that would make the item wait for itself, that waits as another of its
    /// holds already does, or that `into` already met — by `into_status` and the pull requests of
    /// it reported merged, `into_merged`, as [`UntilItem::already_met`] judges — is lifted
    /// instead, with the drop as its reason, since no fact still to come would lift it.
    pub fn hand_holds_over(
        &mut self,
        dropped: ItemId,
        into: ItemId,
        into_status: ItemStatus,
        into_merged: &[PrRef],
        by: MemberId,
    ) -> Vec<EventKind> {
        let item = self.state.id;
        let waits_for_dropped =
            |kind: &HoldKind| matches!(kind, HoldKind::UntilItem(until) if until.item == dropped);
        let mut waits: Vec<HoldKind> = self
            .state
            .holds
            .iter()
            .filter(|hold| !waits_for_dropped(&hold.kind))
            .map(|hold| hold.kind.clone())
            .collect();
        let mut events = Vec::new();
        let mut kept = Vec::with_capacity(self.state.holds.len());
        for mut hold in std::mem::take(&mut self.state.holds) {
            let HoldKind::UntilItem(until) = &hold.kind else {
                kept.push(hold);
                continue;
            };
            if until.item != dropped {
                kept.push(hold);
                continue;
            }
            let handed = UntilItem {
                item: into,
                reaches: until.reaches.clone(),
            };
            let met = handed.already_met(into_status, into_merged);
            let handed = HoldKind::UntilItem(handed);
            if item == into || met || waits.contains(&handed) {
                events.push(EventKind::HoldLifted(HoldLifted {
                    item,
                    hold: hold.id,
                    by: None,
                    reason: LiftReason::ItemDropped { item: dropped },
                }));
                continue;
            }
            waits.push(handed.clone());
            hold.kind = handed.clone();
            events.push(EventKind::HoldSet(HoldSet {
                item,
                hold: hold.id,
                kind: handed,
                text: hold.text.clone(),
                by,
            }));
            kept.push(hold);
        }
        self.state.holds = kept;
        events
    }

    /// Writes a note on the item.
    pub fn add_note(
        &self,
        id: NoteId,
        text: NoteText,
        publish: bool,
        by: MemberId,
        now: OffsetDateTime,
    ) -> (Note, Vec<EventKind>) {
        let note = Note {
            id,
            item: self.state.id,
            text,
            by,
            at: now,
            edited_at: None,
            publish,
            tracker_author: None,
        };
        let added = note.added(false);
        (note, vec![added])
    }

    /// Records a note that no member wrote: `reader` found it in the tracker, a comment made under
    /// the login `author`, or a word about what the tracker's board shows, which is nobody's.
    pub fn record_tracker_note(
        &self,
        id: NoteId,
        text: NoteText,
        author: Option<ExternalLogin>,
        reader: MemberId,
        at: OffsetDateTime,
    ) -> (Note, Vec<EventKind>) {
        let note = Note {
            id,
            item: self.state.id,
            text,
            by: reader,
            at,
            edited_at: None,
            publish: false,
            tracker_author: author,
        };
        let added = note.added(true);
        (note, vec![added])
    }

    /// Links the item to `other`. A `same` link drops the newer of the two (the one created
    /// later, or with the higher id when both were created at once) into the older, unless the
    /// newer is already closed; it is refused while the newer is claimed, so no claim stands on
    /// a dropped item.
    ///
    /// # Errors
    /// [`ItemError::LinkToItself`] for a link from an item to itself;
    /// [`ItemError::ClaimedItemCannotBeDropped`] for a `same` link whose newer item is claimed.
    pub fn link(
        &mut self,
        other: &mut Self,
        kind: LinkKind,
        by: MemberId,
        _now: OffsetDateTime,
    ) -> Result<Vec<EventKind>, ItemError> {
        if self.id() == other.id() {
            return Err(ItemError::LinkToItself);
        }
        let linked = EventKind::Linked(Linked {
            from: self.id(),
            to: other.id(),
            kind,
            by,
        });
        if !kind.drops_newer() {
            return Ok(vec![linked]);
        }
        let self_newer = self.is_newer_than(other);
        let older = if self_newer { other.id() } else { self.id() };
        let newer: &mut Self = if self_newer { self } else { other };
        match newer.state.status {
            ItemStatus::Claimed => Err(ItemError::ClaimedItemCannotBeDropped),
            ItemStatus::Done | ItemStatus::Dropped => Ok(vec![linked]),
            ItemStatus::Open => {
                newer.close_as_dropped();
                Ok(vec![
                    linked,
                    EventKind::ItemDropped(ItemDropped {
                        item: newer.id(),
                        by,
                        into: Some(older),
                        reason: None,
                    }),
                ])
            }
        }
    }

    /// A member drops an open item, giving a reason.
    ///
    /// # Errors
    /// [`ItemError::ClaimedItemCannotBeDropped`] for a claimed item, whose holder releases it
    /// first; [`ItemError::ItemNotOpen`] for one already done or dropped.
    pub fn drop_item(
        &mut self,
        reason: DropReason,
        by: MemberId,
        _now: OffsetDateTime,
    ) -> Result<Vec<EventKind>, ItemError> {
        match self.state.status {
            ItemStatus::Claimed => Err(ItemError::ClaimedItemCannotBeDropped),
            status @ (ItemStatus::Done | ItemStatus::Dropped) => {
                Err(ItemError::ItemNotOpen { status })
            }
            ItemStatus::Open => {
                self.close_as_dropped();
                Ok(vec![EventKind::ItemDropped(ItemDropped {
                    item: self.state.id,
                    by,
                    into: None,
                    reason: Some(reason),
                })])
            }
        }
    }

    /// A member moves a claimed item's stage to `ready_for_qa` or back to `claimed`. With
    /// `only_from`, an item at any other stage is left as it is and nothing is refused, so asking
    /// again is harmless; moving to the stage the item is at changes nothing.
    ///
    /// # Errors
    /// [`ItemError::InvalidStageMove`] for another target, or for an item nobody claims.
    pub fn set_stage(
        &mut self,
        target: Stage,
        only_from: Option<&[Stage]>,
        by: MemberId,
        reason: ChangeReason,
        _now: OffsetDateTime,
    ) -> Result<Vec<EventKind>, ItemError> {
        self.move_stage(target, only_from, |item, from| StageChanged {
            item,
            by,
            reason,
            from,
            to: target,
            from_tracker: false,
        })
    }

    /// Takes the stage the tracker's board shows for a claimed item, read there with `reader`'s
    /// token. Only an item at `claimed` or `in_review` moves; any other is left as it is.
    ///
    /// # Errors
    /// As [`Self::set_stage`].
    pub fn adopt_stage(
        &mut self,
        target: Stage,
        reader: MemberId,
        reason: ChangeReason,
        _now: OffsetDateTime,
    ) -> Result<Vec<EventKind>, ItemError> {
        let taken_from = [Stage::Claimed, Stage::InReview];
        self.move_stage(target, Some(&taken_from), |item, from| StageChanged {
            item,
            by: reader,
            reason,
            from,
            to: target,
            from_tracker: true,
        })
    }

    fn move_stage(
        &mut self,
        target: Stage,
        only_from: Option<&[Stage]>,
        moved: impl FnOnce(ItemId, Stage) -> StageChanged,
    ) -> Result<Vec<EventKind>, ItemError> {
        let from = self.state.stage;
        let refused = ItemError::InvalidStageMove { from, to: target };
        if !target.is_member_target() {
            return Err(refused);
        }
        if only_from.is_some_and(|stages| !stages.contains(&from)) {
            return Ok(Vec::new());
        }
        if self.state.status != ItemStatus::Claimed {
            return Err(refused);
        }
        if from == target {
            return Ok(Vec::new());
        }
        self.state.stage = target;
        Ok(vec![EventKind::StageChanged(moved(self.state.id, from))])
    }

    /// Takes evidence, known by `digest`, on a claimed item as it is completed, or on a done item
    /// whose work was completed before it was checked. Evidence whose digest the item already
    /// holds is taken once.
    ///
    /// # Errors
    /// [`ItemError::EvidenceNotAccepted`] for an open or dropped item.
    pub fn add_evidence(
        &mut self,
        _evidence: &Evidence,
        digest: EvidenceDigest,
        by: MemberId,
        _now: OffsetDateTime,
    ) -> Result<Vec<EventKind>, ItemError> {
        self.record_evidence(digest, by, false)
    }

    /// Records a run's check report as item evidence without making it tracker QA evidence.
    ///
    /// # Errors
    /// An error for an open or dropped item.
    pub fn add_run_checks(
        &mut self,
        digest: EvidenceDigest,
        by: MemberId,
    ) -> Result<Vec<EventKind>, ItemError> {
        self.record_evidence(digest, by, true)
    }

    fn record_evidence(
        &mut self,
        digest: EvidenceDigest,
        by: MemberId,
        run_checks: bool,
    ) -> Result<Vec<EventKind>, ItemError> {
        match self.state.status {
            ItemStatus::Claimed | ItemStatus::Done => {}
            status @ (ItemStatus::Open | ItemStatus::Dropped) => {
                return Err(ItemError::EvidenceNotAccepted { status });
            }
        }
        if !self.state.evidence.insert(digest.clone()) {
            return Ok(Vec::new());
        }
        Ok(vec![EventKind::EvidenceGiven(EvidenceGiven {
            item: self.state.id,
            by,
            digest,
            run_checks,
        })])
    }

    /// Keeps what a check of the item's work came to, in place of what the one before it did. When a
    /// person has to decide something, the item is held for them under `hold`. A hold the outcome
    /// before put on the item goes with that outcome; no other hold is touched, and no stage moves.
    ///
    /// The outcome the item keeps, told again by the same member, changes nothing: that is one check
    /// told twice. Once the work went back, or the hold was lifted, it is another check.
    ///
    /// # Errors
    /// [`ItemError::QaNotAccepted`] for an open or dropped item.
    pub fn tell_qa(
        &mut self,
        report: QaReport,
        hold: HoldId,
        by: MemberId,
        now: OffsetDateTime,
    ) -> Result<Vec<EventKind>, ItemError> {
        let state = &mut self.state;
        match state.status {
            ItemStatus::Claimed | ItemStatus::Done => {}
            status @ (ItemStatus::Open | ItemStatus::Dropped) => {
                return Err(ItemError::QaNotAccepted { status });
            }
        }
        if state
            .qa
            .as_ref()
            .is_some_and(|last| last.is_told_again(&report, by, &state.holds))
        {
            return Ok(Vec::new());
        }
        let last_hold = state.qa.take().and_then(|last| last.hold);
        let lifted = state
            .holds
            .iter()
            .position(|held| Some(held.id) == last_hold)
            .map(|at| state.holds.remove(at).id);
        let set = report.needs_person.as_ref().map(|text| Hold {
            id: hold,
            kind: HoldKind::NeedsPerson(NeedsPerson {}),
            text: text.clone(),
            set_by: by,
            set_at: now,
        });
        let hold = set.as_ref().map(|set| set.id);
        state.holds.extend(set);
        let told = QaTold {
            item: state.id,
            by,
            result: report.result,
            commit: report.commit.clone(),
            summary: report.summary.clone(),
            needs_person: report.needs_person.clone(),
            hold,
            lifted,
        };
        state.qa = Some(QaOutcome {
            report,
            hold,
            by,
            at: now,
            went_back: false,
        });
        Ok(vec![EventKind::QaTold(told)])
    }

    fn is_newer_than(&self, other: &Self) -> bool {
        (self.state.created_at, self.state.id) > (other.state.created_at, other.state.id)
    }

    fn close_as_dropped(&mut self) {
        self.state.status = ItemStatus::Dropped;
        self.state.stage = Stage::Closed;
    }
}

/// The values of a set in a row with `between` them, or nothing for an empty set.
fn listed<T: ToString>(values: &BTreeSet<T>, between: &str) -> Option<String> {
    let values: Vec<String> = values.iter().map(ToString::to_string).collect();
    (!values.is_empty()).then(|| values.join(between))
}

/// Puts `value` into `field`, recording the change when the value differs.
fn swap<T: PartialEq>(
    recorded: &mut Vec<FieldChange>,
    name: ItemField,
    field: &mut T,
    value: T,
    text: impl Fn(&T) -> Option<String>,
) {
    if *field == value {
        return;
    }
    let before = text(field);
    let after = text(&value);
    *field = value;
    recorded.push(FieldChange {
        field: name,
        before,
        after,
    });
}
