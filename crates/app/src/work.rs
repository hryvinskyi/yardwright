//! One use case's transaction inside one project: the events it appends go into the same
//! transaction as its writes, with the writes to the outside tracker they ask for, and followers
//! are woken only once the whole of it committed.

use std::ops::{Deref, DerefMut};

use time::OffsetDateTime;

use yw_domain::event::EventKind;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{EventId, ItemId, MemberId, ProjectId};
use yw_domain::item::{Fact, Item, returns_work, stage_after};
use yw_domain::member::Role;
use yw_domain::review::PrRef;
use yw_domain::settings::ProjectSettings;

use crate::actor::Actor;
use crate::authority::AdminAuthority;
use crate::error::{AppError, Missing};
use crate::outbox;
use crate::ports::{EventNotifier, Store, StoreError, Tx};
use crate::records::{Closed, MemberRecord, Moved, ProjectRecord, ToldClosed};

/// A transaction scoped to one project that remembers the events it appended and the person, if
/// any, whose change they record.
pub(crate) struct Work {
    tx: Box<dyn Tx>,
    project: ProjectId,
    last_event: Option<EventId>,
    author: Option<MemberId>,
    recorded: Vec<(OffsetDateTime, EventKind)>,
}

impl Work {
    /// Opens a transaction for a member's request, in their project. A member removed since their
    /// request was signed in is refused as signed out: whatever they ask is decided in the same
    /// order as their removal, before it or not at all, so nothing is ever done in a removed
    /// member's name. The same holds for an admin who is none any more: what they asked as an admin
    /// is refused, and their next request is a member's.
    ///
    /// # Errors
    /// [`AppError::Unauthorized`] when the member is no longer in the project;
    /// [`AppError::Forbidden`] when they are no admin any more; [`AppError::Store`] when the store
    /// fails.
    pub(crate) async fn begin_for(store: &dyn Store, actor: &Actor) -> Result<Self, AppError> {
        let work = Self::over(store.begin().await?, actor.project, Some(actor.member));
        let mut work = work.present(actor.member, actor.role).await?;
        if !actor.role.is_person() {
            work.author = None;
        }
        Ok(work)
    }

    /// Opens a transaction that only reads, for a member's request in their project, refusing whom
    /// [`Work::begin_for`] refuses. It takes no write lock and is never committed: dropping it ends
    /// it.
    ///
    /// # Errors
    /// [`AppError::Unauthorized`] when the member is no longer in the project;
    /// [`AppError::Forbidden`] when they are no admin any more; [`AppError::Store`] when the store
    /// fails.
    pub(crate) async fn begin_reading_for(
        store: &dyn Store,
        actor: &Actor,
    ) -> Result<Self, AppError> {
        let work = Self::over(store.read().await?, actor.project, None);
        work.present(actor.member, actor.role).await
    }

    /// Opens a transaction for whoever administers a project: an admin, who must still be one as
    /// [`Work::begin_for`] requires, or the operator of the service.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` may administer a project, or when they may no more;
    /// [`AppError::Unauthorized`] when the admin is no longer in it; [`AppError::Store`] when the
    /// store fails.
    pub(crate) async fn begin_administering(
        store: &dyn Store,
        by: &impl AdminAuthority,
    ) -> Result<Self, AppError> {
        let project = by.administered_project()?;
        let work = Self::over(store.begin().await?, project, by.acting_member());
        work.administered(by).await
    }

    /// Opens a transaction that only reads, for whoever administers a project, refusing whom
    /// [`Work::begin_administering`] refuses. It is never committed.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` may administer a project, or when they may no more;
    /// [`AppError::Unauthorized`] when the admin is no longer in it; [`AppError::Store`] when the
    /// store fails.
    pub(crate) async fn begin_reading_administered(
        store: &dyn Store,
        by: &impl AdminAuthority,
    ) -> Result<Self, AppError> {
        let project = by.administered_project()?;
        let work = Self::over(store.read().await?, project, None);
        work.administered(by).await
    }

    /// Opens a transaction the service starts for nobody: creating a project, a sweep, the
    /// retention.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn begin_unattended(
        store: &dyn Store,
        project: ProjectId,
    ) -> Result<Self, AppError> {
        Ok(Self::over(store.begin().await?, project, None))
    }

    /// Opens a transaction the service starts to finish a write `author` asked for earlier, or
    /// that nobody's change asked for: the changes it records are theirs, so the writes to the
    /// tracker those ask for are made under their token. Whether they are still in the project
    /// is not checked here; their writes end when they leave.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn begin_finishing(
        store: &dyn Store,
        project: ProjectId,
        author: Option<MemberId>,
    ) -> Result<Self, AppError> {
        Ok(Self::over(store.begin().await?, project, author))
    }

    /// The transaction, once the admin `by` acts as is found still to be one. The operator is no
    /// member, so there is nobody to look for.
    async fn administered(self, by: &impl AdminAuthority) -> Result<Self, AppError> {
        match by.acting_member() {
            Some(admin) => self.present(admin, Role::Admin).await,
            None => Ok(self),
        }
    }

    /// The transaction, once `member` is found still in its project, and still an admin when they
    /// came as one.
    async fn present(mut self, member: MemberId, came_as: Role) -> Result<Self, AppError> {
        let member = self.tx.member(self.project, member).await?;
        let member = member
            .filter(MemberRecord::is_present)
            .ok_or(AppError::Unauthorized)?;
        if came_as.is_admin() && !member.role.is_admin() {
            return Err(AppError::Forbidden);
        }
        Ok(self)
    }

    /// Scopes a transaction opened before its project was known (while authenticating) to that
    /// project.
    pub(crate) fn adopt(tx: Box<dyn Tx>, project: ProjectId) -> Self {
        Self::over(tx, project, None)
    }

    /// The same transaction acting in `project` from now on, for a change that begins in one project
    /// and is made in another. It has recorded nothing yet, and what it records is nobody's.
    pub(crate) fn turned_to(self, project: ProjectId) -> Self {
        Self::adopt(self.tx, project)
    }

    /// The unit over `tx`, recording `author`'s changes.
    fn over(tx: Box<dyn Tx>, project: ProjectId, author: Option<MemberId>) -> Self {
        Self {
            tx,
            project,
            last_event: None,
            author,
            recorded: Vec::new(),
        }
    }

    /// The project the transaction acts in.
    pub(crate) fn project_id(&self) -> ProjectId {
        self.project
    }

    /// Appends an event to the project's log inside the transaction, with what follows from it in
    /// the same transaction: the item the event is about moves to the stage the event takes it to,
    /// and the holds a completion, a merge or a member's drop it records meets are lifted. Every
    /// use case records through here, so no change of an item leaves its stage or its holds behind.
    pub(crate) async fn record(
        &mut self,
        at: OffsetDateTime,
        kind: EventKind,
    ) -> Result<EventId, AppError> {
        let id = self.append(at, &kind).await?;
        if let Some(item) = kind.items().first().copied() {
            self.move_stage(item, &kind).await?;
        }
        if let Some(met) = Met::of(&kind) {
            self.lift_holds(at, &met).await?;
        }
        Ok(id)
    }

    async fn append(&mut self, at: OffsetDateTime, kind: &EventKind) -> Result<EventId, AppError> {
        let id = self.tx.append_event(self.project, at, kind).await?;
        self.last_event = Some(id);
        self.recorded.push((at, kind.clone()));
        Ok(id)
    }

    /// Stores the stage `kind` takes the item to, when it moves it, and marks the outcome of its last
    /// check when `kind` puts it back to work. The mark asks nothing of the stage stored: an item
    /// saved with its change is at the new one already when the change is recorded.
    async fn move_stage(&mut self, item: ItemId, kind: &EventKind) -> Result<(), AppError> {
        let Some(stage) = self.tx.item_stage(self.project, item).await? else {
            return Ok(());
        };
        let next = stage_after(stage, kind);
        if next != stage {
            self.tx.set_item_stage(self.project, item, next).await?;
        }
        if returns_work(kind) {
            self.tx.mark_qa_went_back(self.project, item).await?;
        }
        Ok(())
    }

    /// Lifts every hold that waits for the item `met` is about and that it meets.
    async fn lift_holds(&mut self, at: OffsetDateTime, met: &Met) -> Result<(), AppError> {
        for held in self.tx.items_waiting_for(self.project, met.item()).await? {
            let mut item = self.aggregate(held).await?;
            let lifted = item.apply_fact(&met.fact());
            if lifted.is_empty() {
                continue;
            }
            self.tx.save_item_state(self.project, item.state()).await?;
            for event in lifted {
                self.append(at, &event).await?;
            }
        }
        Ok(())
    }

    /// The item of this id as its aggregate, read for a change.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for an id the project has no item of; [`AppError::Store`] when the
    /// store fails or holds an item whose stage does not go with its claim state.
    pub(crate) async fn aggregate(&mut self, id: ItemId) -> Result<Item, AppError> {
        let state = self
            .tx
            .item_state(self.project, id)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(id)))?;
        Item::restore(state).map_err(|error| {
            AppError::Store(StoreError::Corrupt {
                what: format!("item {id}: {error}"),
            })
        })
    }

    /// Stores the item's state and records the events its change caused, in order.
    pub(crate) async fn save_item(
        &mut self,
        item: &Item,
        at: OffsetDateTime,
        events: Vec<EventKind>,
    ) -> Result<(), AppError> {
        self.tx.save_item_state(self.project, item.state()).await?;
        for event in events {
            self.record(at, event).await?;
        }
        Ok(())
    }

    /// The project's settings: the stored document, or the defaults when none was ever applied.
    pub(crate) async fn project_settings(
        &mut self,
        hot_rules: &HotRuleRegistry,
    ) -> Result<ProjectSettings, AppError> {
        let document = self.tx.settings(self.project).await?.unwrap_or_default();
        ProjectSettings::parse(&document, hot_rules).map_err(AppError::StoredSettings)
    }

    /// The project the transaction acts in, as it is stored.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails or has no such project.
    pub(crate) async fn its_project(&mut self) -> Result<ProjectRecord, AppError> {
        let project = self.tx.project(self.project).await?;
        project.ok_or_else(|| {
            AppError::Store(StoreError::Corrupt {
                what: format!("the project {} of a transaction", self.project),
            })
        })
    }

    /// Refuses a change of a project that takes none, for whoever asks before they make it: one that
    /// moved to another server, or is to be deleted. Every commit of a change asks this again.
    ///
    /// # Errors
    /// [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when it takes none; [`AppError::Store`]
    /// when the store fails.
    pub(crate) async fn require_here(&mut self) -> Result<(), AppError> {
        let Some(project) = self.tx.project(self.project).await? else {
            return Ok(());
        };
        match self.closed(&project).await? {
            None => Ok(()),
            Some(ToldClosed::Moved(Moved { to, .. })) => Err(AppError::ProjectMoved { to }),
            Some(ToldClosed::Ends { at, by }) => Err(AppError::ProjectEnds { at, by }),
        }
    }

    /// Whether the project takes changes, for whoever would note something on the way to an answer.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn takes_changes(&mut self) -> Result<bool, AppError> {
        let project = self.tx.project(self.project).await?;
        Ok(project.is_some_and(|project| project.closed().is_none()))
    }

    /// Why `project`, the one the transaction acts in, takes no changes; `None` while it takes them.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn closed(
        &mut self,
        project: &ProjectRecord,
    ) -> Result<Option<ToldClosed>, AppError> {
        let ends = match project.closed() {
            None => return Ok(None),
            Some(Closed::Moved(moved)) => return Ok(Some(ToldClosed::Moved(moved.clone()))),
            Some(Closed::Ends(ends)) => *ends,
        };
        let asked = match ends.by {
            Some(admin) => self.tx.member(self.project, admin).await?,
            None => None,
        };
        Ok(Some(ToldClosed::Ends {
            at: ends.at,
            by: asked.map(|admin| admin.handle),
        }))
    }

    /// Commits a transaction that changes nothing the event log records (tokens, sessions,
    /// read marks, heartbeats), so there is nobody to wake.
    ///
    /// # Errors
    /// [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`], with nothing stored, when the project
    /// takes no changes; [`AppError::Store`] when the store fails.
    pub(crate) async fn commit_quietly(self) -> Result<(), AppError> {
        self.store_change().await
    }

    /// Commits, then wakes the project's followers when events were appended.
    ///
    /// # Errors
    /// [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`], with nothing stored and nobody woken,
    /// when the project takes no changes; [`AppError::Store`] when the store fails.
    pub(crate) async fn commit(self, notifier: &dyn EventNotifier) -> Result<(), AppError> {
        let followers = self.followers();
        self.store_change().await?;
        followers.wake(notifier);
        Ok(())
    }

    /// Commits what was found changed on the way to an answer (a hold whose time is over, a
    /// message now read) as [`Work::commit`] does. A project that takes no changes keeps what it has,
    /// and the question is answered all the same.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn commit_reading(self, notifier: &dyn EventNotifier) -> Result<(), AppError> {
        unless_closed(self.commit(notifier).await)
    }

    /// Commits what was found changed on the way to an answer as [`Work::commit_reading`] does,
    /// waking nobody.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn commit_reading_quietly(self) -> Result<(), AppError> {
        unless_closed(self.commit_quietly().await)
    }

    /// Commits a change that a project which moved to another server, or is to be deleted, takes all
    /// the same. Two kinds of change may use it, and everything else goes through the commits that
    /// refuse:
    ///
    /// - a change of what belongs to this server and never moves: browser sessions, so members go
    ///   on signing in to the pages and out of them, what became of a notice that was sent, the
    ///   steps of managed runs, the pictures added to what is said to them, the address an invitation
    ///   was mailed to and the record of one long closed, which go at their date, and the end of what
    ///   was asked of a member's machine or of its listening;
    /// - a member taking back what they gave this server: the token or the address they stored.
    ///
    /// The change records no event, so nobody is woken and nothing is written to the tracker.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn commit_despite_move(self) -> Result<(), AppError> {
        self.tx.commit().await?;
        Ok(())
    }

    /// Commits that the project is to be deleted, or is kept after all, and wakes its followers. No
    /// other change may use it: a project that is to be deleted takes this one alone, and so does one
    /// that moved to another server. Nothing is written to the tracker for it.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub(crate) async fn commit_ending(self, notifier: &dyn EventNotifier) -> Result<(), AppError> {
        let followers = self.followers();
        self.tx.commit().await?;
        followers.wake(notifier);
        Ok(())
    }

    /// Whoever follows the project, to be woken once the transaction is committed.
    fn followers(&self) -> Followers {
        Followers {
            project: self.project,
            last_event: self.last_event,
        }
    }
}

/// The followers of a project a transaction acts in.
struct Followers {
    project: ProjectId,
    last_event: Option<EventId>,
}

impl Followers {
    /// Tells them of the last event the transaction appended, when it appended any.
    fn wake(self, notifier: &dyn EventNotifier) {
        if let Some(last) = self.last_event {
            notifier.notify(self.project, last);
        }
    }
}

/// What a commit came to for a question: that the project takes no changes is no failure of it.
fn unless_closed(committed: Result<(), AppError>) -> Result<(), AppError> {
    match committed {
        Err(error) if error.takes_no_changes() => Ok(()),
        other => other,
    }
}

impl Work {
    /// Commits the change with the writes to the outside tracker it asks for, unless the project takes
    /// no changes. That is read in the transaction itself, so a change is decided before the project
    /// moves or is to be deleted, or refused.
    async fn store_change(mut self) -> Result<(), AppError> {
        self.require_here().await?;
        self.file_tracker_writes().await?;
        self.tx.commit().await?;
        Ok(())
    }

    /// Files the writes to the outside tracker the recorded events ask for, in the transaction, so
    /// that they commit with the change or not at all.
    async fn file_tracker_writes(&mut self) -> Result<(), AppError> {
        let recorded = std::mem::take(&mut self.recorded);
        outbox::project_changes(&mut *self.tx, self.project, self.author, &recorded).await
    }
}

impl Deref for Work {
    type Target = dyn Tx;

    fn deref(&self) -> &Self::Target {
        &*self.tx
    }
}

impl DerefMut for Work {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.tx
    }
}

/// What an event records that may lift holds: an item's completion, however its claim was
/// completed, the merge of one of its pull requests, or a member's drop of it. A drop into an older
/// item lifts nothing: the work goes on in that item, which takes over what waited for this one.
enum Met {
    /// The item was completed.
    Completed(ItemId),
    /// A pull request of the item was merged.
    Merged(ItemId, PrRef),
    /// A member dropped the item.
    Dropped(ItemId),
}

impl Met {
    /// What `kind` records that may lift holds; other events record nothing.
    fn of(kind: &EventKind) -> Option<Self> {
        if let Some((item, _)) = kind.completion() {
            return Some(Self::Completed(item));
        }
        if let EventKind::PrMerged(merged) = kind {
            return Some(Self::Merged(merged.item, merged.pr.clone()));
        }
        if let EventKind::ItemDropped(dropped) = kind
            && dropped.into.is_none()
        {
            return Some(Self::Dropped(dropped.item));
        }
        None
    }

    /// The item it is about.
    fn item(&self) -> ItemId {
        match self {
            Self::Completed(item) | Self::Merged(item, _) | Self::Dropped(item) => *item,
        }
    }

    /// It as the fact an item's holds are checked against.
    fn fact(&self) -> Fact<'static> {
        match self {
            Self::Completed(item) => Fact::ItemCompleted { item: *item },
            Self::Merged(item, pr) => Fact::PrMerged {
                item: *item,
                pr: pr.clone(),
            },
            Self::Dropped(item) => Fact::ItemDropped { item: *item },
        }
    }
}

#[cfg(test)]
mod tests;
