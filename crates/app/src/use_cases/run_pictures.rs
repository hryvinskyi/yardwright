//! The pictures that the stories of managed runs name: how something looked before a change and how it
//! looks after it. The machine of the run's member sends each once its report was taken, and whoever
//! reads the story reads its pictures.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_domain::event::{EventKind, RunMoved};
use yw_domain::item::{FileRefused, FileRoom};
use yw_domain::run::story::Story;
use yw_domain::run::view::{Picture, PictureDigest, PngSize};
use yw_domain::run::{KeptRun, RunKey};

use super::run_steps::own_run;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, RunPictureRefused};
use crate::evidence::sha256 as sha256_of;
use crate::ports::{Clock, EventNotifier, PictureStand, PictureStands, Store};
use crate::work::Work;

/// What the server does with a picture before its bytes are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureAnnounced {
    /// It takes the bytes.
    Awaited,
    /// It has no use for them: they are kept, or went at their date.
    Settled,
}

/// Keeps the pictures of runs' stories, and reads them back. They share the room of the project's
/// files.
pub struct RunPictures {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
    limit: u64,
}

/// A picture the story of the caller's run names, as it stands when they send it.
struct Named {
    run: KeptRun,
    picture: Picture,
    stands: PictureStands,
    /// Whether the project has room for it.
    room: Result<(), FileRefused>,
}

impl Named {
    fn stand(&self) -> Option<PictureStand> {
        self.stands.get(self.picture.sha256()).copied()
    }

    /// What the server does with the bytes, when there is room for them.
    fn announced(&self) -> PictureAnnounced {
        match self.stand() {
            Some(PictureStand::Kept | PictureStand::Old) => PictureAnnounced::Settled,
            Some(PictureStand::NoRoom) | None => PictureAnnounced::Awaited,
        }
    }
}

impl RunPictures {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
            limit: deps.files_limit,
        }
    }

    /// Decides whether the server takes a picture of the caller's run before anybody reads what it
    /// holds. One there is no room for is marked so.
    ///
    /// # Errors
    /// As [`RunPictures::keep`], apart from what only the bytes tell.
    pub async fn announce(
        &self,
        actor: &Actor,
        run: RunKey,
        sha256: &PictureDigest,
    ) -> Result<PictureAnnounced, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        work.require_here().await?;
        let named = self.named(&mut work, actor, run.clone(), sha256).await?;
        let is_kept_out = named.announced() == PictureAnnounced::Awaited && named.room.is_err();
        if !is_kept_out {
            return Ok(named.announced());
        }
        drop(work);
        // Room may have come since, so that is judged once more where the mark is written.
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let named = self.named(&mut work, actor, run, sha256).await?;
        match (named.announced(), named.room.clone()) {
            (PictureAnnounced::Awaited, Err(full)) => self.keep_out(work, named, full).await,
            (announced, _) => Ok(announced),
        }
    }

    /// Keeps a picture that the story of the caller's run names now, with what it holds. The project
    /// hears of it once no picture of the story is awaited any more. A picture kept already, or gone
    /// at its date, stays as it is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::RunPicture`] when the story does
    /// not name the picture, and for bytes that are no picture or not the one it names;
    /// [`AppError::File`] when the project has no room for them, which is marked;
    /// [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when the project takes no changes;
    /// [`AppError::Store`] when the store fails.
    pub async fn keep(
        &self,
        actor: &Actor,
        run: RunKey,
        sha256: &PictureDigest,
        content: Vec<u8>,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        // The whole of it is read here, so that no other writer waits for that.
        let sent = Sent::of(&content);
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let named = self.named(&mut work, actor, run, sha256).await?;
        if named.announced() == PictureAnnounced::Settled {
            return Ok(());
        }
        sent.is(&named.picture)?;
        if let Err(full) = named.room.clone() {
            return self.keep_out(work, named, full).await;
        }
        self.settle(work, named, Some(content)).await
    }

    /// Whether the caller reads this picture.
    ///
    /// # Errors
    /// [`AppError::NotFound`], in the same words, for a run nobody reported, for one whose story the
    /// caller does not read, for a picture that story does not name now, and for one whose bytes are
    /// not kept; [`AppError::Store`] when the store fails.
    pub async fn find(
        &self,
        actor: &Actor,
        run: &RunKey,
        sha256: &PictureDigest,
    ) -> Result<(), AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        shown(&mut work, actor, run, sha256).await
    }

    /// What the picture holds.
    ///
    /// # Errors
    /// As [`RunPictures::find`].
    pub async fn read(
        &self,
        actor: &Actor,
        run: &RunKey,
        sha256: &PictureDigest,
    ) -> Result<Vec<u8>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        shown(&mut work, actor, run, sha256).await?;
        work.run_picture_content(actor.project, run, sha256)
            .await?
            .ok_or_else(|| missing(sha256))
    }

    /// The picture as the story of the caller's run names it now.
    async fn named(
        &self,
        work: &mut Work,
        actor: &Actor,
        run: RunKey,
        sha256: &PictureDigest,
    ) -> Result<Named, AppError> {
        let run = own_run(work, actor, run).await?;
        let picture = story_of(&run)
            .and_then(|story| named_by(story, sha256))
            .ok_or(RunPictureRefused::NotNamed)?;
        let stands = stands_of(work, &run.run).await?;
        let room = FileRoom {
            beside: 0,
            used: work.files_size(actor.project).await?,
            limit: self.limit,
        };
        Ok(Named {
            room: room.admit(false, picture.bytes()),
            picture,
            stands,
            run,
        })
    }

    /// Marks that there was no room for the picture, unless that is known, and refuses it.
    async fn keep_out<T>(
        &self,
        work: Work,
        named: Named,
        full: FileRefused,
    ) -> Result<T, AppError> {
        if named.stand() != Some(PictureStand::NoRoom) {
            self.settle(work, named, None).await?;
        }
        Err(full.into())
    }

    /// Stores what became of the picture. The project hears of the last one that was awaited, and of
    /// each that changes later, so that a board reads the story again once and not for every picture.
    async fn settle(
        &self,
        mut work: Work,
        named: Named,
        content: Option<Vec<u8>>,
    ) -> Result<(), AppError> {
        let now = self.clock.now();
        let Named {
            run,
            picture,
            mut stands,
            ..
        } = named;
        let stand = match content {
            Some(_) => PictureStand::Kept,
            None => PictureStand::NoRoom,
        };
        let project = work.project_id();
        work.save_run_picture(project, &run.run, &picture, content, now)
            .await?;
        stands.insert(picture.sha256().clone(), stand);
        if awaited(story_of(&run), &stands).is_empty() {
            work.record(now, EventKind::RunMoved(RunMoved::of(&run)))
                .await?;
        }
        work.commit(&*self.notifier).await
    }
}

/// What the bytes that came are.
struct Sent {
    sha256: String,
    size: Option<PngSize>,
    bytes: Option<u64>,
}

impl Sent {
    fn of(content: &[u8]) -> Self {
        Self {
            sha256: sha256_of(content),
            size: PngSize::read(content),
            bytes: u64::try_from(content.len()).ok(),
        }
    }

    /// Refuses them unless they are `picture`.
    fn is(&self, picture: &Picture) -> Result<(), RunPictureRefused> {
        let size = self.size.ok_or(RunPictureRefused::NotAPicture)?;
        let is_same = size == picture.size()
            && self.bytes == Some(picture.bytes())
            && self.sha256 == picture.sha256().as_str();
        is_same.then_some(()).ok_or(RunPictureRefused::Mismatch)
    }
}

/// Lets go of the pictures that a report leaves behind: those its story does not name, and, when it
/// tells another story than `before`, the marks of those there was no room for, so that they are
/// asked for once more. Answers the pictures of the story the server lacks. The caller has stored
/// `kept` in this transaction.
pub(super) async fn follow_story(
    work: &mut Work,
    before: Option<&KeptRun>,
    kept: &KeptRun,
) -> Result<Vec<PictureDigest>, AppError> {
    let (told, story) = (before.and_then(story_of), story_of(kept));
    if [told, story].into_iter().flatten().all(names_none) {
        return Ok(Vec::new());
    }
    let project = work.project_id();
    let mut stands = stands_of(work, &kept.run).await?;
    let gone = outlived(&stands, told, story);
    if !gone.is_empty() {
        work.delete_run_pictures(project, &kept.run, &gone).await?;
        stands.retain(|sha256, _| !gone.contains(sha256));
    }
    Ok(awaited(story, &stands))
}

/// How the pictures stand that each of these runs names in its story, given the runs as their reader
/// may read them.
pub(super) async fn stands_named_by(
    work: &mut Work,
    runs: &[KeptRun],
) -> Result<BTreeMap<RunKey, PictureStands>, AppError> {
    let shown = |run: &&KeptRun| story_of(run).is_some_and(|story| !names_none(story));
    let named: BTreeSet<RunKey> = runs.iter().filter(shown).map(|r| r.run.clone()).collect();
    if named.is_empty() {
        return Ok(BTreeMap::new());
    }
    let project = work.project_id();
    Ok(work.run_pictures(project, &named).await?)
}

/// The pictures of `stands` that a run goes on without, once it tells `story` in place of `before`.
fn outlived(
    stands: &PictureStands,
    before: Option<&Story>,
    story: Option<&Story>,
) -> BTreeSet<PictureDigest> {
    let is_another = before != story;
    let is_outlived = |sha256: &PictureDigest, stand: PictureStand| {
        let is_named = story.is_some_and(|story| named_by(story, sha256).is_some());
        !is_named || (is_another && stand == PictureStand::NoRoom)
    };
    stands
        .iter()
        .filter(|(sha256, stand)| is_outlived(sha256, **stand))
        .map(|(sha256, _)| sha256.clone())
        .collect()
}

/// The pictures `story` names that nothing is known of, in its order.
fn awaited(story: Option<&Story>, stands: &PictureStands) -> Vec<PictureDigest> {
    let named = story.map(Story::pictures).unwrap_or_default();
    named
        .into_iter()
        .map(Picture::sha256)
        .filter(|sha256| !stands.contains_key(*sha256))
        .cloned()
        .collect()
}

/// Whether the caller reads the picture: they read the story of the run, it names the picture now,
/// and the bytes are kept.
async fn shown(
    work: &mut Work,
    actor: &Actor,
    run: &RunKey,
    sha256: &PictureDigest,
) -> Result<(), AppError> {
    let kept = work.reported_run(actor.project, run).await?;
    let read = kept.map(|kept| kept.as_read_by(actor.member));
    let story = read.as_ref().and_then(story_of);
    if story.is_none_or(|story| named_by(story, sha256).is_none()) {
        return Err(missing(sha256));
    }
    match stands_of(work, run).await?.get(sha256) {
        Some(PictureStand::Kept) => Ok(()),
        Some(PictureStand::NoRoom | PictureStand::Old) | None => Err(missing(sha256)),
    }
}

fn missing(sha256: &PictureDigest) -> AppError {
    AppError::NotFound(Missing::RunPicture(sha256.clone()))
}

fn story_of(run: &KeptRun) -> Option<&Story> {
    run.report.story.as_ref().map(|published| &published.story)
}

fn names_none(story: &Story) -> bool {
    story.pictures().is_empty()
}

fn named_by(story: &Story, sha256: &PictureDigest) -> Option<Picture> {
    let mut named = story.pictures().into_iter();
    named.find(|picture| picture.sha256() == sha256).cloned()
}

async fn stands_of(work: &mut Work, run: &RunKey) -> Result<PictureStands, AppError> {
    let project = work.project_id();
    let asked = BTreeSet::from([run.clone()]);
    let mut found = work.run_pictures(project, &asked).await?;
    Ok(found.remove(run).unwrap_or_default())
}
