//! What every change of a document does alike: who may make it, how it is stored, and what is told of it.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::document::{
    ConflictState, Document, DocumentAuthor, DocumentConflict, DocumentPath, DocumentVersion,
    VersionCause,
};
use yw_domain::event::{DocumentChanged, EventKind};
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{CheckId, ConflictId, DocumentId, ProjectId, VersionId};
use yw_domain::repo::RepoId;
use yw_domain::run::RunKey;
use yw_domain::settings::KnowledgeSettings;

use super::content::{Content, Made};
use super::meaning::Meant;
use super::sending::Request;
use super::{ChangeOutcome, DocumentChange};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::named::Names;
use crate::ports::{
    Clock, EventNotifier, HistoryPacking, IdGen, JointTexts, Offload, Store, StoreResult, aside,
};
use crate::records::{DocumentSending, LiveDue, VersionContent};
use crate::use_cases::run_steps::own_run;
use crate::work::Work;

/// How often a change is worked out anew because others changed the document meanwhile.
pub(super) const MOST_TRIES: u32 = 5;

/// Whoever changes a document: a person, or the agent of a run of theirs.
#[derive(Debug, Clone, Copy)]
pub(super) struct Hand<'a> {
    pub(super) actor: &'a Actor,
    pub(super) run: Option<&'a RunKey>,
}

impl Hand<'_> {
    pub(super) fn author(self) -> DocumentAuthor {
        DocumentAuthor::Member(self.actor.member)
    }

    /// A version that they make.
    pub(super) fn version(
        self,
        path: DocumentPath,
        cause: VersionCause,
        content: Content,
    ) -> NewVersion {
        NewVersion {
            path,
            authors: vec![self.author()],
            run: self.run.cloned(),
            cause,
            content,
        }
    }

    /// That they did something for this cause; `None` when the document got no version.
    pub(super) fn told(self, cause: Option<VersionCause>) -> Told {
        Told {
            was: None,
            cause,
            authors: vec![self.author()],
            run: self.run.cloned(),
            opened: Vec::new(),
            settled: Vec::new(),
        }
    }
}

/// A version to put behind the latest one of a document.
pub(super) struct NewVersion {
    pub(super) path: DocumentPath,
    pub(super) authors: Vec<DocumentAuthor>,
    pub(super) run: Option<RunKey>,
    pub(super) cause: VersionCause,
    pub(super) content: Content,
}

/// What a change did to a document, to be told.
pub(super) struct Told {
    /// Where the document lay before, when it moved.
    pub(super) was: Option<DocumentPath>,
    pub(super) cause: Option<VersionCause>,
    pub(super) authors: Vec<DocumentAuthor>,
    pub(super) run: Option<RunKey>,
    pub(super) opened: Vec<ConflictId>,
    pub(super) settled: Vec<ConflictId>,
}

/// Where documents are changed.
pub(super) struct Desk {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    hot_rules: Arc<HotRuleRegistry>,
    offload: Arc<dyn Offload>,
    packing: Arc<dyn HistoryPacking>,
    pub(super) joint_texts: Arc<dyn JointTexts>,
    files_limit: u64,
    is_offered: bool,
}

impl Desk {
    pub(super) fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            hot_rules: deps.hot_rules.clone(),
            offload: deps.offload.clone(),
            packing: deps.packing.clone(),
            joint_texts: deps.joint_texts.clone(),
            files_limit: deps.files_limit,
            is_offered: deps.trial_knowledge,
        }
    }

    pub(super) fn now(&self) -> OffsetDateTime {
        self.clock.now()
    }

    /// Looks at the documents for a change that is worked out before it is stored.
    ///
    /// # Errors
    /// As [`Self::look_to_read`]; [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when the project takes no
    /// changes any more.
    pub(super) async fn look(&self, hand: Hand<'_>) -> Result<Work, AppError> {
        let mut work = self.look_to_read(hand).await?;
        work.require_here().await?;
        Ok(work)
    }

    /// Looks at the documents, also in a project that takes no changes any more.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`DocumentRefused::Off`] without a knowledge base;
    /// [`AppError::NotFound`] for a run that is not the member's.
    pub(super) async fn look_to_read(&self, hand: Hand<'_>) -> Result<Work, AppError> {
        hand.actor.require_person()?;
        let work = Work::begin_reading_for(&*self.store, hand.actor).await?;
        self.opened_by(work, hand).await
    }

    /// Opens the transaction that stores a change.
    ///
    /// # Errors
    /// As [`Self::look`].
    pub(super) async fn begin(&self, hand: Hand<'_>) -> Result<Work, AppError> {
        hand.actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, hand.actor).await?;
        work.require_here().await?;
        self.opened_by(work, hand).await
    }

    /// Opens the transaction that stores what only an admin may do.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for anybody else; [`DocumentRefused::Off`] without a knowledge base.
    pub(super) async fn begin_administering(&self, actor: &Actor) -> Result<Work, AppError> {
        let mut work = Work::begin_administering(&*self.store, actor).await?;
        work.require_here().await?;
        self.opened(work).await
    }

    /// Looks at the documents of a project for what yw does in them by itself.
    ///
    /// # Errors
    /// [`DocumentRefused::Off`] without a knowledge base.
    pub(super) async fn look_unattended(&self, project: ProjectId) -> Result<Work, AppError> {
        let mut work = Work::adopt(self.store.read().await?, project);
        work.require_here().await?;
        self.opened(work).await
    }

    /// Opens the transaction that stores what yw does by itself.
    ///
    /// # Errors
    /// As [`Self::look_unattended`].
    pub(super) async fn begin_unattended(&self, project: ProjectId) -> Result<Work, AppError> {
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        work.require_here().await?;
        self.opened(work).await
    }

    /// Whether projects may have a knowledge base here.
    pub(super) const fn is_offered(&self) -> bool {
        self.is_offered
    }

    /// The projects with links that are still to be rewritten.
    pub(super) async fn rewriting_projects(&self) -> StoreResult<Vec<ProjectId>> {
        if !self.is_offered {
            return Ok(Vec::new());
        }
        self.store.read().await?.rewriting_projects().await
    }

    /// The documents in which what was written live has waited long enough.
    pub(super) async fn live_documents_due(
        &self,
        due: LiveDue,
    ) -> StoreResult<Vec<(ProjectId, DocumentId)>> {
        if !self.is_offered {
            return Ok(Vec::new());
        }
        self.store.read().await?.live_documents_due(due).await
    }

    async fn opened_by(&self, work: Work, hand: Hand<'_>) -> Result<Work, AppError> {
        let mut work = self.opened(work).await?;
        if let Some(run) = hand.run {
            own_run(&mut work, hand.actor, run.clone()).await?;
        }
        Ok(work)
    }

    async fn opened(&self, mut work: Work) -> Result<Work, AppError> {
        if !self.is_offered || !self.settings(&mut work).await?.enabled {
            return Err(DocumentRefused::Off.into());
        }
        Ok(work)
    }

    /// What the project says of its knowledge base.
    pub(super) async fn settings(&self, work: &mut Work) -> Result<KnowledgeSettings, AppError> {
        let settings = work.project_settings(&self.hot_rules).await?;
        Ok(settings.knowledge().clone())
    }

    /// The repositories whose code graphs are open to this member.
    pub(super) async fn readable_repos(
        &self,
        work: &mut Work,
        actor: &Actor,
    ) -> Result<BTreeSet<RepoId>, AppError> {
        let settings = work.project_settings(&self.hot_rules).await?;
        let names = Names::load(work).await?;
        let handle = names.handle(actor.member)?;
        let repos = settings.repos().iter();
        let open = repos.filter(|repo| repo.code.is_read_by(&handle));
        Ok(open.map(|repo| repo.id.clone()).collect())
    }

    /// The id of the next check, which is above `last`, that of the latest one in the project.
    pub(super) fn next_check(&self, last: Option<CheckId>) -> CheckId {
        let after_last = last.map_or(0, |last| last.0.saturating_add(1));
        CheckId(self.ids.next().max(after_last))
    }

    /// What `work` comes to, away from the threads that answer requests.
    pub(super) async fn aside<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> StoreResult<T> {
        aside(&*self.offload, work).await
    }

    /// Stores what a change that goes out from the version `from` made of `document`; `None` when the document,
    /// or what the links in it were found to mean, is not any more what the change was worked out for.
    pub(super) async fn keep(
        &self,
        request: Request<'_>,
        document: &Document,
        from: VersionId,
        (made, meant): (Made, Option<Meant>),
        cause: VersionCause,
    ) -> Result<Option<DocumentChange>, AppError> {
        let hand = request.hand;
        let mut work = self.begin(hand).await?;
        if let Some(done) = request.done_before(&mut work).await? {
            return Ok(Some(done));
        }
        let project = work.project_id();
        if work.document(project, document.id).await?.as_ref() != Some(document) {
            return Ok(None);
        }
        if let Some(meant) = meant
            && !meant.still_holds(&mut work).await?
        {
            return Ok(None);
        }
        require_kept(&mut work, from).await?;
        let now = self.now();
        let against = document.head;
        let mut document = document.clone();
        let is_written = made.content.is_some();
        if let Some(content) = made.content {
            let version = hand.version(document.path.clone(), cause.clone(), content);
            self.follow(&mut work, &mut document, version, now).await?;
        }
        if let Some(beside) = made.beside {
            self.require_room(&mut work, &beside).await?;
            if let VersionContent::File(file) = beside.holds {
                work.keep_document_file(project, &beside.digest, file)
                    .await?;
            }
        }
        let mut conflicts = Vec::with_capacity(made.conflicts.len());
        for editions in made.conflicts {
            let conflict = DocumentConflict {
                id: ConflictId(self.ids.next()),
                document: document.id,
                from,
                against,
                authors: vec![hand.author()],
                run: hand.run.cloned(),
                at: now,
                state: ConflictState::Open(editions),
            };
            work.insert_conflict(project, &conflict).await?;
            conflicts.push(conflict);
        }
        let opened: Vec<ConflictId> = conflicts.iter().map(|conflict| conflict.id).collect();
        self.remember(&mut work, request, &document, &opened)
            .await?;
        if is_written || !opened.is_empty() {
            let told = Told {
                opened,
                ..hand.told(is_written.then_some(cause))
            };
            self.tell(&mut work, &document, told, now).await?;
        }
        self.finish(work, &document, is_written).await?;
        Ok(Some(DocumentChange {
            version: document.head,
            document,
            outcome: outcome(is_written),
            conflicts,
            naming: None,
            left_name: None,
        }))
    }

    /// Puts a version behind the latest one of `document`.
    pub(super) async fn follow(
        &self,
        work: &mut Work,
        document: &mut Document,
        new: NewVersion,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        self.require_room(work, &new.content).await?;
        let project = work.project_id();
        let previous = Some(document.head);
        document.head = self.next_version(work).await?;
        document.path = new.path.clone();
        let (version, holds) = version_of(document, previous, new, now);
        work.insert_version(project, &version, holds).await?;
        work.update_document(project, document).await?;
        Ok(())
    }

    /// Stores a new document with its first version, and answers it.
    pub(super) async fn insert(
        &self,
        work: &mut Work,
        new: NewVersion,
        now: OffsetDateTime,
    ) -> Result<Document, AppError> {
        self.require_room(work, &new.content).await?;
        let project = work.project_id();
        let document = Document {
            id: DocumentId(self.ids.next()),
            path: new.path.clone(),
            head: self.next_version(work).await?,
            removed_at: None,
        };
        work.insert_document(project, &document).await?;
        let (version, holds) = version_of(&document, None, new, now);
        work.insert_version(project, &version, holds).await?;
        Ok(document)
    }

    /// The id of the next version, which is above that of every other one in the project: whoever goes through
    /// what was changed goes by it.
    async fn next_version(&self, work: &mut Work) -> Result<VersionId, AppError> {
        let project = work.project_id();
        let last = work.last_version(project).await?;
        let after_last = last.map_or(0, |last| last.0.saturating_add(1));
        Ok(VersionId(self.ids.next().max(after_last)))
    }

    /// Refuses a file for which the project has no room. A file that it holds already takes none.
    async fn require_room(&self, work: &mut Work, content: &Content) -> Result<(), AppError> {
        match content.holds {
            VersionContent::Text(_) | VersionContent::AsBefore => return Ok(()),
            VersionContent::File(_) => {}
        }
        let project = work.project_id();
        let used = work.files_size(project).await?;
        let fits = used.saturating_add(content.size) <= self.files_limit;
        if fits
            || work
                .document_file(project, &content.digest)
                .await?
                .is_some()
        {
            return Ok(());
        }
        let limit = self.files_limit;
        Err(DocumentRefused::FilesFull { limit, used }.into())
    }

    /// Keeps what the request did, so that it does nothing when it comes again.
    pub(super) async fn remember(
        &self,
        work: &mut Work,
        request: Request<'_>,
        document: &Document,
        conflicts: &[ConflictId],
    ) -> Result<(), AppError> {
        let project = work.project_id();
        let sending = DocumentSending {
            by: request.hand.actor.member,
            key: request.key.clone(),
            asked: request.asked.clone(),
            document: document.id,
            version: document.head,
            conflicts: conflicts.to_vec(),
        };
        work.insert_sending(project, &sending).await?;
        Ok(())
    }

    /// Records what was done to `document`.
    pub(super) async fn tell(
        &self,
        work: &mut Work,
        document: &Document,
        told: Told,
        now: OffsetDateTime,
    ) -> Result<(), AppError> {
        let changed = DocumentChanged {
            document: document.id,
            path: document.path.clone(),
            was: told.was,
            version: document.head,
            cause: told.cause,
            authors: told.authors,
            run: told.run,
            opened: told.opened,
            settled: told.settled,
        };
        work.record(now, EventKind::DocumentChanged(changed))
            .await?;
        Ok(())
    }

    /// Commits, and makes the version before a new one small.
    pub(super) async fn finish(
        &self,
        work: Work,
        document: &Document,
        is_written: bool,
    ) -> Result<(), AppError> {
        let written = is_written.then_some(document.id);
        self.finish_all(work, written).await
    }

    /// Commits, and makes the version before the new one of each of these documents small.
    pub(super) async fn finish_all(
        &self,
        work: Work,
        written: impl IntoIterator<Item = DocumentId>,
    ) -> Result<(), AppError> {
        let project = work.project_id();
        work.commit(&*self.notifier).await?;
        for document in written {
            if let Err(error) = self.packing.pack_history(project, document).await {
                tracing::warn!(%project, %document, %error, "a text stays unpacked");
            }
        }
        Ok(())
    }
}

/// Refuses what was made of a version that an admin erased meanwhile: stored, it would bring back what is to be
/// gone.
///
/// # Errors
/// [`DocumentRefused::TextErased`] when the version holds nothing any more.
pub(super) async fn require_kept(work: &mut Work, version: VersionId) -> Result<(), AppError> {
    let project = work.project_id();
    let stored = work.version(project, version).await?;
    if stored.is_some_and(|stored| stored.content.is_none()) {
        return Err(DocumentRefused::TextErased { version }.into());
    }
    Ok(())
}

pub(super) const fn outcome(is_written: bool) -> ChangeOutcome {
    if is_written {
        ChangeOutcome::Written
    } else {
        ChangeOutcome::Unchanged
    }
}

/// The latest version of `document`, and what it holds.
fn version_of(
    document: &Document,
    previous: Option<VersionId>,
    new: NewVersion,
    now: OffsetDateTime,
) -> (DocumentVersion, VersionContent) {
    let version = DocumentVersion {
        id: document.head,
        document: document.id,
        previous,
        path: new.path,
        authors: new.authors,
        run: new.run,
        cause: new.cause,
        at: now,
        content: Some(new.content.digest),
        size: new.content.size,
        was_straightened: new.content.was_straightened,
    };
    (version, new.content.holds)
}
