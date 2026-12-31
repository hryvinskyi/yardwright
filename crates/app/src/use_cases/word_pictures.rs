//! The pictures a member adds to what they say to the agent of a run of theirs. Each is sent ahead of
//! the words, which name it. To everybody else, an admin included, none of them exists.

use std::sync::Arc;

use yw_domain::item::{FileKind, FileName, FileRefused, FileRoom, SendingKey};
use yw_domain::run::words::{WordPicture, WordPictures};
use yw_domain::run::{KeptRun, RunKey};

use super::run_steps::own_run;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, RunWordsRefused, WordPictureRefused};
use crate::ports::{Clock, EventNotifier, KeptWordPicture, Store, StoreError};
use crate::work::Work;

/// The picture a member sends, without what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWordPicture {
    /// The run whose agent it is for.
    pub run: RunKey,
    /// The key of this sending, which names the picture in its run: sent again under it, it is the
    /// picture already kept.
    pub key: SendingKey,
    /// What it is called.
    pub name: FileName,
}

/// The picture kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordPictureMade {
    /// The picture.
    pub picture: WordPicture,
    /// Whether it was already kept.
    pub existing: bool,
}

/// What is known of a sending before it is kept.
enum Sending {
    /// It is kept already.
    Kept(WordPicture),
    /// A picture of its key and its name is kept. How long this one is, which nobody said, tells
    /// whether it is the same.
    Unmeasured,
    /// It is new, and there is room for it.
    New,
}

/// Keeps the pictures for the agents of runs, and reads them back to their own member. They share the
/// room of the project's files.
pub struct WordPicturesKept {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
    limit: u64,
}

impl WordPicturesKept {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
            limit: deps.files_limit,
        }
    }

    /// Decides whether the picture may be kept before anybody reads what it holds, `size` bytes as its
    /// sender says, if they do. Answers the picture when this sending is kept already: then there is
    /// nothing left to read.
    ///
    /// # Errors
    /// As [`WordPicturesKept::keep`], apart from what only the bytes tell.
    pub async fn announce(
        &self,
        actor: &Actor,
        sent: &NewWordPicture,
        size: Option<u64>,
    ) -> Result<Option<WordPicture>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        match self.judge(&mut work, actor, sent, size).await? {
            Sending::Kept(picture) => Ok(Some(picture)),
            Sending::Unmeasured | Sending::New => Ok(None),
        }
    }

    /// Keeps the picture until words name it. What it is, is told from what it holds.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::File`] for a key given to another
    /// picture, an empty one, one that is too large and one there is no room for;
    /// [`AppError::RunWords`] when the run is over; [`AppError::WordPicture`] when the run has as
    /// many as it may, and for bytes that are no picture; [`AppError::ProjectMoved`] or
    /// [`AppError::ProjectEnds`] when the project takes no changes; [`AppError::Store`] when the
    /// store fails.
    pub async fn keep(
        &self,
        actor: &Actor,
        sent: NewWordPicture,
        content: Vec<u8>,
    ) -> Result<WordPictureMade, AppError> {
        actor.require_person()?;
        let kind = FileKind::of(&content);
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let judged = self.judge(&mut work, actor, &sent, Some(size)).await?;
        if let Sending::Kept(picture) = judged {
            return Ok(WordPictureMade {
                picture,
                existing: true,
            });
        }
        if !kind.is_picture() {
            return Err(WordPictureRefused::NotAPicture.into());
        }
        let picture = WordPicture {
            key: sent.key.clone(),
            name: sent.name.clone(),
            kind,
            size,
        };
        let now = self.clock.now();
        let inserted = work.insert_word_picture(actor.project, &sent.run, &picture, now, content);
        match inserted.await {
            Ok(()) => work.commit(&*self.notifier).await?,
            Err(StoreError::Duplicate) => {
                drop(work);
                return self.kept_meanwhile(actor, &sent, size).await;
            }
            Err(error) => return Err(error.into()),
        }
        Ok(WordPictureMade {
            picture,
            existing: false,
        })
    }

    /// The picture, without what it holds.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words, and for a picture the run does not have;
    /// [`AppError::Store`] when the store fails.
    pub async fn find(
        &self,
        actor: &Actor,
        run: &RunKey,
        key: &SendingKey,
    ) -> Result<KeptWordPicture, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        own_run(&mut work, actor, run.clone()).await?;
        let kept = work.word_picture(actor.project, run, key).await?;
        kept.ok_or_else(|| missing(key))
    }

    /// What the picture holds.
    ///
    /// # Errors
    /// As [`WordPicturesKept::find`].
    pub async fn read(
        &self,
        actor: &Actor,
        run: &RunKey,
        key: &SendingKey,
    ) -> Result<Vec<u8>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        own_run(&mut work, actor, run.clone()).await?;
        let content = work.word_picture_content(actor.project, run, key).await?;
        content.ok_or_else(|| missing(key))
    }

    /// Removes a picture that no words name, and answers whether there was one. One that words name
    /// stays: its sender may not know that they were kept, when the answer was lost.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::ProjectMoved`] or
    /// [`AppError::ProjectEnds`] when the project takes no changes; [`AppError::Store`] when the
    /// store fails.
    pub async fn remove(
        &self,
        actor: &Actor,
        run: &RunKey,
        key: &SendingKey,
    ) -> Result<bool, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        own_run(&mut work, actor, run.clone()).await?;
        let removed = work.delete_word_picture(actor.project, run, key).await?;
        if removed {
            work.commit(&*self.notifier).await?;
        }
        Ok(removed)
    }

    /// What this sending is to the caller's run. One that is kept is known first: the answer that was
    /// lost stays true when the run ended since, or others took the room.
    async fn judge(
        &self,
        work: &mut Work,
        actor: &Actor,
        sent: &NewWordPicture,
        size: Option<u64>,
    ) -> Result<Sending, AppError> {
        let run = own_run(work, actor, sent.run.clone()).await?;
        if let Some(kept) = work
            .word_picture(actor.project, &run.run, &sent.key)
            .await?
        {
            let picture = kept.picture;
            let is_another =
                picture.name != sent.name || size.is_some_and(|size| size != picture.size);
            return match size {
                _ if is_another => Err(FileRefused::KeyTaken.into()),
                Some(_) => Ok(Sending::Kept(picture)),
                None => Ok(Sending::Unmeasured),
            };
        }
        work.require_here().await?;
        self.admit(work, &run, size).await?;
        Ok(Sending::New)
    }

    /// Lets a new picture of `size` bytes in for the run.
    async fn admit(
        &self,
        work: &mut Work,
        run: &KeptRun,
        size: Option<u64>,
    ) -> Result<(), AppError> {
        let project = work.project_id();
        if run.report.standing.state.is_over() {
            let run = run.run.clone();
            return Err(RunWordsRefused::Over { run }.into());
        }
        if work.count_word_pictures(project, &run.run).await? >= WordPictures::MOST_OF_RUN {
            return Err(WordPictureRefused::TooMany.into());
        }
        let room = FileRoom {
            beside: 0,
            used: work.files_size(project).await?,
            limit: self.limit,
        };
        // A sender who does not say how much is coming sends one byte at least.
        room.admit(false, size.unwrap_or(1))?;
        Ok(())
    }

    /// The picture that the same sending, on its way twice at once, kept first.
    async fn kept_meanwhile(
        &self,
        actor: &Actor,
        sent: &NewWordPicture,
        size: u64,
    ) -> Result<WordPictureMade, AppError> {
        let kept = self.announce(actor, sent, Some(size)).await?;
        let picture = kept.ok_or(StoreError::Duplicate)?;
        Ok(WordPictureMade {
            picture,
            existing: true,
        })
    }
}

fn missing(key: &SendingKey) -> AppError {
    AppError::NotFound(Missing::WordPicture(key.clone()))
}
