//! Sending a snapshot.

use serde::{Deserialize, Serialize};

use yw_app::Actor;
use yw_code_model::digest::Digest;
use yw_code_model::publication::{
    AnnouncementRefused, ArchiveError, AskedKind, Faults, Moment, NewPublication, Pack, PackKind,
    Publication, PublicationState, PublisherId, Receipt, Target,
};
use yw_code_model::reader::Page;
use yw_code_model::snapshot::{Revision, Shelf};
use yw_domain::handle::Handle;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;

use crate::access::CodeAccess;
use crate::blocking::{Lane, done};
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::project::{ProjectView, publisher};

/// The most digests of one page of what is missing.
const MOST_MISSING: usize = 1000;

/// A publication as its publisher and the readers of the repository see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicationView {
    /// What its further steps name it by.
    pub id: Digest,
    /// Who publishes; none when nothing is known of them any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Handle>,
    /// What is published.
    pub target: Target,
    /// The revision it is of.
    pub revision: Revision,
    /// How far it is.
    pub state: PublicationState,
    /// What was found when it was turned down.
    pub faults: Faults,
    /// When it was begun.
    pub begun: Moment,
    /// When its publisher last did something for it.
    pub touched: Moment,
}

impl PublicationView {
    pub(crate) fn of(publication: Publication, view: &ProjectView) -> Self {
        Self {
            id: publication.id.name,
            by: view.handle_of(&publication.by),
            target: publication.target,
            revision: publication.revision,
            state: publication.state,
            faults: publication.faults,
            begun: publication.begun,
            touched: publication.touched,
        }
    }
}

/// One step of a publication, for which the right to publish is asked anew.
pub(crate) struct Step {
    /// The moment of the step.
    pub now: Moment,
    pub deps: Dependencies,
    pub view: ProjectView,
    access: CodeAccess,
    repo: RepoId,
    pub shelf: Shelf,
    /// The caller, as the archive names them.
    pub by: PublisherId,
}

impl Step {
    /// Finds out what the caller may publish. Whoever may publish nothing of the repository gets no
    /// further.
    pub async fn begin(
        deps: &Dependencies,
        actor: &Actor,
        repo: &RepoId,
    ) -> Result<Self, CodeError> {
        let view = ProjectView::now(deps, actor.project).await?;
        let access = view.access(actor.member)?;
        let shelf = view.shelf(access.require_publisher(repo)?);
        view.require_served()?;
        Ok(Self {
            now: view.moment(),
            deps: deps.clone(),
            view,
            access,
            repo: repo.clone(),
            shelf,
            by: publisher(actor.member),
        })
    }

    /// Refuses a target that the caller may not publish.
    pub fn require(&self, target: &Target) -> Result<(), CodeError> {
        self.access.require_publish(&self.repo, target).map(drop)
    }

    /// Refuses texts that the settings do not admit now.
    pub fn require_texts(&self) -> Result<(), CodeError> {
        if self.view.has_texts(&self.repo) {
            Ok(())
        } else {
            Err(CodeError::TextsOff)
        }
    }

    /// The caller's publication of this name, if they may publish its target still. One of somebody
    /// else is as none.
    pub fn find(&self, name: Digest) -> Result<Publication, CodeError> {
        let publications = self.deps.archive.publications(&self.shelf)?;
        let mut publications = publications.into_iter();
        let found = publications.find(|one| one.id.name == name && one.by == self.by);
        let found = found.ok_or(ArchiveError::NoPublication)?;
        self.require(&found.target)?;
        Ok(found)
    }
}

/// Announces a snapshot of a branch, or of the revision at which a branch left its base.
pub struct BeginPublication {
    deps: Dependencies,
}

impl BeginPublication {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Begins a publication, or finds the same one again.
    ///
    /// # Errors
    /// [`CodeError::MayNotPublish`], or [`CodeError::NoRepository`] for whoever does not read the
    /// repository either; [`CodeError::TextsOff`] when the snapshot has texts and the settings do not
    /// admit them; [`CodeError::Archive`] when it cannot be announced so.
    pub async fn execute(
        &self,
        actor: &Actor,
        repo: &RepoId,
        new: NewPublication,
    ) -> Result<PublicationView, CodeError> {
        let step = Step::begin(&self.deps, actor, repo).await?;
        step.require(&new.target)?;
        let (Target::Branch(branch) | Target::BaseOf(branch)) = &new.target;
        BranchName::parse(branch)
            .map_err(|_| ArchiveError::Announced(AnnouncementRefused::Target))?;
        if new.manifest.texts {
            step.require_texts()?;
        }
        let begin = move || {
            let archive = &step.deps.archive;
            let begun = archive.begin(&step.shelf, &step.by, &new, step.now)?;
            Ok(PublicationView::of(begun, &step.view))
        };
        done(&*self.deps.blocking, Lane::Write, begin).await
    }
}

/// Takes a pack of a publication.
pub struct SendPack {
    deps: Dependencies,
}

impl SendPack {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Takes a pack. The same pack twice is one.
    ///
    /// # Errors
    /// [`CodeError::MayNotPublish`] and [`CodeError::NoRepository`] when the caller has not the right
    /// any more; [`CodeError::TextsOff`]; [`CodeError::Archive`] when there is no such publication of
    /// theirs or the pack is not taken.
    pub async fn execute(
        &self,
        actor: &Actor,
        repo: &RepoId,
        publication: Digest,
        pack: Pack,
    ) -> Result<Receipt, CodeError> {
        let step = Step::begin(&self.deps, actor, repo).await?;
        if pack.rows.kind() == PackKind::Texts {
            step.require_texts()?;
        }
        let receive = move || {
            let found = step.find(publication)?;
            Ok(step.deps.archive.receive(&found.id, &pack, step.now)?)
        };
        done(&*self.deps.blocking, Lane::Write, receive).await
    }
}

/// Tells which facts or texts of a publication are to be sent.
pub struct MissingFacts {
    deps: Dependencies,
}

impl MissingFacts {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// The next digests behind `after` of what the publication names and the archive does not hold.
    ///
    /// # Errors
    /// As [`SendPack::execute`].
    pub async fn execute(
        &self,
        actor: &Actor,
        repo: &RepoId,
        publication: Digest,
        kind: AskedKind,
        after: Option<Digest>,
    ) -> Result<Page<Digest>, CodeError> {
        let step = Step::begin(&self.deps, actor, repo).await?;
        match kind {
            AskedKind::Facts => {}
            AskedKind::Texts => step.require_texts()?,
        }
        let missing = move || {
            let id = step.find(publication)?.id;
            let archive = &step.deps.archive;
            Ok(archive.missing(&id, kind, after.as_ref(), MOST_MISSING)?)
        };
        done(&*self.deps.blocking, Lane::Read, missing).await
    }
}

/// Gives a publication up.
pub struct Abandon {
    deps: Dependencies,
}

impl Abandon {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Gives a publication up. One that was given up before stays so.
    ///
    /// # Errors
    /// [`CodeError`] when the caller has not the right any more, or there is no such publication of
    /// theirs that is open.
    pub async fn execute(
        &self,
        actor: &Actor,
        repo: &RepoId,
        publication: Digest,
    ) -> Result<(), CodeError> {
        let step = Step::begin(&self.deps, actor, repo).await?;
        let abandon = move || {
            let id = step.find(publication)?.id;
            Ok(step.deps.archive.abandon(&id, step.now)?)
        };
        done(&*self.deps.blocking, Lane::Write, abandon).await
    }
}
