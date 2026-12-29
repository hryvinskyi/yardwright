//! What a member says to the agent of a run of theirs while the run is under way. It waits here until
//! the process at the run's work asks for it between two pieces of work and has written it down. To
//! everybody else, an admin included, none of it exists.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::item::SendingKey;
use yw_domain::run::wishes::{TakesWithWords, WishKinds};
use yw_domain::run::words::{
    KeptWords, PictureKeys, RunWords, SaidToRun, WordPictures, WordsStand, decide_giving,
    decide_taking_back, decide_words, may_name_picture,
};
use yw_domain::run::{KeptRun, RunKey};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, RunWordsRefused, WordPictureRefused};
use crate::ports::{Clock, EventNotifier, Store, StoreError};
use crate::use_cases::run_steps::own_run;
use crate::work::Work;

/// What a member says to a run of theirs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saying {
    /// The key of this sending: sent again under it, the words are kept once.
    pub key: SendingKey,
    /// The words.
    pub text: RunWords,
    /// The pictures that go with them, sent ahead; `None` leaves those of the words they replace.
    pub pictures: Option<PictureKeys>,
    /// The key of the words they replace.
    pub instead_of: Option<SendingKey>,
}

/// Keeps what is said to runs until they have it.
pub struct RunWordsKept {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl RunWordsKept {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Keeps what the caller says to their run, in place of the words it names. The same sending
    /// repeated after a lost answer changes nothing. Words that replace others and tell of no pictures
    /// go with those of the others: who adds to words that wait may know nothing of their pictures.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::RunWords`] when the run is over,
    /// waits for an answer, has not heard what was said before, or has heard what was to be
    /// replaced; [`AppError::WordPicture`] naming the pictures that are not there to go with these
    /// words; [`AppError::ProjectMoved`] when the project moved to another server;
    /// [`AppError::Store`] when the store fails.
    pub async fn say(&self, actor: &Actor, run: RunKey, saying: Saying) -> Result<(), AppError> {
        let Saying {
            key,
            text,
            pictures,
            instead_of,
        } = saying;
        let (mut work, kept) = self.own_run(actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        let state = kept.report.standing.state;
        let now = self.clock.now();
        let is_new = decide_words(state, last.as_ref(), &key, instead_of.as_ref(), now)
            .map_err(|refused| RunWordsRefused::of(refused, kept.run.clone()))?;
        if !is_new {
            return Ok(());
        }
        let replaced = last
            .map(|last| last.said)
            .filter(|last| instead_of.as_ref() == Some(&last.key));
        let pictures = pictures_for(&mut work, &kept.run, pictures, replaced.as_ref()).await?;
        let words = KeptWords {
            said: SaidToRun {
                key,
                text,
                pictures,
                wish: None,
            },
            said_at: now,
            stand: WordsStand::Waiting,
            too_old_came_at: None,
        };
        work.save_run_words(actor.project, &kept.run, &words)
            .await?;
        if let Some(replaced) = replaced {
            // Those that went over are named by the new words by now.
            work.delete_pictures_of_words(actor.project, &kept.run, &replaced.key)
                .await?;
        }
        work.commit(&*self.notifier).await
    }

    /// Takes back what the caller said under `key`, unless the run has it. Taken back again, it
    /// changes nothing.
    ///
    /// # Errors
    /// Those of [`Self::say`]; [`RunWordsRefused::Taken`] when the run has it.
    pub async fn take_back(
        &self,
        actor: &Actor,
        run: RunKey,
        key: &SendingKey,
    ) -> Result<(), AppError> {
        let (mut work, kept) = self.own_run(actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        let state = kept.report.standing.state;
        let is_there = decide_taking_back(state, last.as_ref(), key, self.clock.now())
            .map_err(|refused| RunWordsRefused::of(refused, kept.run.clone()))?;
        if is_there {
            work.delete_run_words(actor.project, &kept.run).await?;
            work.commit(&*self.notifier).await?;
        }
        Ok(())
    }

    /// What waits to be heard by the caller's run, for a `yw` that `takes_pictures` or does not. It
    /// stays the caller's to change and to take back. Words with pictures are answered to one that
    /// takes them alone; to any other nothing waits, which is noted
    /// ([`KeptWords::too_old_came_at`]).
    ///
    /// # Errors
    /// Those of [`Self::hand_over`].
    pub async fn waiting(
        &self,
        actor: &Actor,
        run: RunKey,
        takes_pictures: bool,
    ) -> Result<Option<SaidToRun>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let kept = own_run(&mut work, actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        let Some(words) = last.filter(KeptWords::wait) else {
            return Ok(None);
        };
        let answer = decide_giving(&words, &takes(takes_pictures), self.clock.now());
        if answer.too_old_came_at != words.too_old_came_at {
            drop(work);
            self.note_coming(actor, kept.run, takes_pictures).await?;
        }
        Ok(answer.are_given.then_some(words.said))
    }

    /// Gives what waits to the process at the work of the caller's run, which alone asks for it and
    /// `takes_pictures` or does not. Until that says it has the words, it is given the same again.
    /// Words that are kept from it, as in [`Self::waiting`], stay as free as they were.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::ProjectMoved`] when there is something
    /// to give and the project moved to another server; [`AppError::Store`] when the store fails.
    pub async fn hand_over(
        &self,
        actor: &Actor,
        run: RunKey,
        takes_pictures: bool,
    ) -> Result<Option<SaidToRun>, AppError> {
        let (mut work, kept) = self.own_run(actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        let Some(mut words) = last.filter(KeptWords::wait) else {
            return Ok(None);
        };
        let now = self.clock.now();
        let answer = decide_giving(&words, &takes(takes_pictures), now);
        if !answer.are_given {
            self.save_coming(work, &kept.run, words, answer.too_old_came_at)
                .await?;
            return Ok(None);
        }
        words.stand = WordsStand::Asked(now);
        words.too_old_came_at = answer.too_old_came_at;
        work.save_run_words(actor.project, &kept.run, &words)
            .await?;
        work.commit(&*self.notifier).await?;
        Ok(Some(words.said))
    }

    /// Notes that the run has written down the words under `key`. Said again, it changes nothing.
    ///
    /// # Errors
    /// Those of [`Self::hand_over`].
    pub async fn heard(
        &self,
        actor: &Actor,
        run: RunKey,
        key: &SendingKey,
    ) -> Result<(), AppError> {
        let (mut work, kept) = self.own_run(actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        if let Some(mut words) = last.filter(|words| words.wait() && words.said.key == *key) {
            words.stand = WordsStand::Heard(self.clock.now());
            work.save_run_words(actor.project, &kept.run, &words)
                .await?;
            work.commit(&*self.notifier).await?;
        }
        Ok(())
    }

    /// Notes what the coming of a `yw` changed, judged once more by the words that wait where the note
    /// is written.
    async fn note_coming(
        &self,
        actor: &Actor,
        run: RunKey,
        takes_pictures: bool,
    ) -> Result<(), AppError> {
        let (mut work, kept) = self.own_run(actor, run).await?;
        let last = work.run_words(actor.project, &kept.run).await?;
        let Some(words) = last.filter(KeptWords::wait) else {
            return Ok(());
        };
        let answer = decide_giving(&words, &takes(takes_pictures), self.clock.now());
        self.save_coming(work, &kept.run, words, answer.too_old_came_at)
            .await
    }

    /// Saves since when a `yw` that does not take all that goes with `words` comes for them, when that
    /// is another moment than the one noted. In a project that moved away it stays as it was, which is no
    /// refusal.
    async fn save_coming(
        &self,
        mut work: Work,
        run: &RunKey,
        mut words: KeptWords,
        too_old_came_at: Option<OffsetDateTime>,
    ) -> Result<(), AppError> {
        if words.too_old_came_at == too_old_came_at {
            return Ok(());
        }
        words.too_old_came_at = too_old_came_at;
        let project = work.project_id();
        work.save_run_words(project, run, &words).await?;
        work.commit_reading(&*self.notifier).await
    }

    /// The run of that key, when it is the caller's, in a transaction that can change what is said
    /// to it.
    async fn own_run(&self, actor: &Actor, run: RunKey) -> Result<(Work, KeptRun), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let kept = own_run(&mut work, actor, run).await?;
        Ok((work, kept))
    }
}

/// What a `yw` takes with words that `takes_pictures` or does not: no wish, as none can say so.
fn takes(takes_pictures: bool) -> TakesWithWords {
    TakesWithWords {
        pictures: takes_pictures,
        wishes: WishKinds::default(),
    }
}

/// The pictures of new words to a run: those they name, or without any named those of the words they
/// replace.
async fn pictures_for(
    work: &mut Work,
    run: &RunKey,
    named: Option<PictureKeys>,
    replaced: Option<&SaidToRun>,
) -> Result<WordPictures, AppError> {
    let Some(named) = named else {
        return Ok(replaced
            .map(|said| said.pictures.clone())
            .unwrap_or_default());
    };
    let project = work.project_id();
    let replaced = replaced.map(|said| &said.key);
    let (mut pictures, mut gone) = (Vec::new(), Vec::new());
    for key in named.all() {
        match work.word_picture(project, run, key).await? {
            Some(kept) if may_name_picture(kept.words.as_ref(), replaced) => {
                pictures.push(kept.picture);
            }
            Some(_) | None => gone.push(key.clone()),
        }
    }
    if !gone.is_empty() {
        return Err(WordPictureRefused::Gone { pictures: gone }.into());
    }
    WordPictures::new(pictures).map_err(|error| {
        AppError::Store(StoreError::Corrupt {
            what: format!("the pictures of run {run}: {error}"),
        })
    })
}
