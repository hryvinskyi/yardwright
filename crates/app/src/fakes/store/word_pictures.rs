//! The pictures for the agents of managed runs, of the in-memory store.

use std::collections::BTreeMap;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::ProjectId;
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_domain::run::words::{SaidToRun, WordPicture, WordPictures};

use super::MemoryTx;
use crate::ports::{KeptWordPicture, StoreError, StoreResult, WordPictureRows};

/// A picture with what it holds.
#[derive(Debug, Clone)]
struct StoredPicture {
    picture: WordPicture,
    added_at: OffsetDateTime,
    content: Vec<u8>,
    /// The key of the words that name it, and its place among their pictures.
    named: Option<(SendingKey, usize)>,
}

impl StoredPicture {
    fn words(&self) -> Option<&SendingKey> {
        self.named.as_ref().map(|(words, _)| words)
    }
}

/// The pictures for the runs of every project.
#[derive(Debug, Clone, Default)]
pub(super) struct WordPicturesState {
    pictures: BTreeMap<((ProjectId, RunKey), SendingKey), StoredPicture>,
}

impl WordPicturesState {
    /// Every run with a picture.
    pub(super) fn runs(&self) -> impl Iterator<Item = &(ProjectId, RunKey)> + '_ {
        self.pictures.keys().map(|(run, _)| run)
    }

    /// How many bytes the pictures of a project hold.
    pub(super) fn size(&self, project: ProjectId) -> u64 {
        let of_project = self
            .pictures
            .iter()
            .filter(|(((p, _), _), _)| *p == project);
        of_project.map(|(_, stored)| stored.picture.size).sum()
    }

    fn of_run<'a>(
        &'a self,
        run: &'a (ProjectId, RunKey),
    ) -> impl Iterator<Item = (&'a SendingKey, &'a StoredPicture)> + 'a {
        let of_run = self.pictures.iter().filter(move |((of, _), _)| of == run);
        of_run.map(|((_, key), stored)| (key, stored))
    }

    /// The pictures of a run that the words under the key `words` name.
    pub(super) fn of_words(
        &self,
        run: &(ProjectId, RunKey),
        words: &SendingKey,
    ) -> StoreResult<WordPictures> {
        let mut named: Vec<(usize, WordPicture)> = self
            .of_run(run)
            .filter_map(|(_, stored)| match &stored.named {
                Some((by, place)) if by == words => Some((*place, stored.picture.clone())),
                Some(_) | None => None,
            })
            .collect();
        named.sort_by_key(|(place, _)| *place);
        let pictures = named.into_iter().map(|(_, picture)| picture).collect();
        WordPictures::new(pictures).map_err(|error| StoreError::Corrupt {
            what: format!("the pictures of words: {error}"),
        })
    }

    /// Has the words said to a run name their pictures.
    pub(super) fn name(&mut self, run: &(ProjectId, RunKey), said: &SaidToRun) -> StoreResult<()> {
        for (place, picture) in said.pictures.all().iter().enumerate() {
            let stored = self.pictures.get_mut(&(run.clone(), picture.key.clone()));
            let stored = stored.ok_or_else(|| StoreError::Corrupt {
                what: "a picture that words name could not be found".to_owned(),
            })?;
            stored.named = Some((said.key.clone(), place));
        }
        Ok(())
    }

    /// Deletes the pictures of a run that the words under the key `words` name.
    pub(super) fn delete_of_words(&mut self, run: &(ProjectId, RunKey), words: &SendingKey) {
        self.pictures
            .retain(|(of, _), stored| of != run || stored.words() != Some(words));
    }

    /// The keys of the pictures that go with the steps of a run past its date: all of them once it is
    /// over; before that those of any words but `stay`, which are kept, and those added before
    /// `silent` that no words name.
    pub(super) fn past(
        &self,
        run: &(ProjectId, RunKey),
        is_over: bool,
        stay: Option<&SendingKey>,
        silent: OffsetDateTime,
    ) -> Vec<SendingKey> {
        let is_past = |stored: &StoredPicture| match stored.words() {
            _ if is_over => true,
            Some(words) => Some(words) != stay,
            None => stored.added_at < silent,
        };
        let past = self.of_run(run).filter(|(_, stored)| is_past(stored));
        past.map(|(key, _)| key.clone()).collect()
    }

    /// Deletes these pictures of a run.
    pub(super) fn delete(&mut self, run: &(ProjectId, RunKey), gone: &[SendingKey]) {
        self.pictures
            .retain(|(of, key), _| of != run || !gone.contains(key));
    }

    /// Deletes the pictures of every run that `stays` does not keep.
    pub(super) fn retain(&mut self, stays: impl Fn(&(ProjectId, RunKey)) -> bool) {
        self.pictures.retain(|(run, _), _| stays(run));
    }
}

#[async_trait]
impl WordPictureRows for MemoryTx {
    async fn insert_word_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        picture: &WordPicture,
        at: OffsetDateTime,
        content: Vec<u8>,
    ) -> StoreResult<()> {
        let key = ((project, run.clone()), picture.key.clone());
        let pictures = &mut self.work.runs.word_pictures.pictures;
        if pictures.contains_key(&key) {
            return Err(StoreError::Duplicate);
        }
        let stored = StoredPicture {
            picture: picture.clone(),
            added_at: at,
            content,
            named: None,
        };
        pictures.insert(key, stored);
        Ok(())
    }

    async fn word_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        key: &SendingKey,
    ) -> StoreResult<Option<KeptWordPicture>> {
        let key = ((project, run.clone()), key.clone());
        let stored = self.work.runs.word_pictures.pictures.get(&key);
        Ok(stored.map(|stored| KeptWordPicture {
            picture: stored.picture.clone(),
            words: stored.words().cloned(),
            added_at: stored.added_at,
        }))
    }

    async fn word_picture_content(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        key: &SendingKey,
    ) -> StoreResult<Option<Vec<u8>>> {
        let key = ((project, run.clone()), key.clone());
        let stored = self.work.runs.word_pictures.pictures.get(&key);
        Ok(stored.map(|stored| stored.content.clone()))
    }

    async fn count_word_pictures(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<usize> {
        let run = (project, run.clone());
        Ok(self.work.runs.word_pictures.of_run(&run).count())
    }

    async fn delete_word_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        key: &SendingKey,
    ) -> StoreResult<bool> {
        let key = ((project, run.clone()), key.clone());
        let pictures = &mut self.work.runs.word_pictures.pictures;
        let is_free = pictures
            .get(&key)
            .is_some_and(|stored| stored.named.is_none());
        Ok(is_free && pictures.remove(&key).is_some())
    }

    async fn delete_pictures_of_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        words: &SendingKey,
    ) -> StoreResult<()> {
        let run = (project, run.clone());
        self.work.runs.word_pictures.delete_of_words(&run, words);
        Ok(())
    }

    async fn delete_old_word_pictures(
        &mut self,
        project: ProjectId,
        before: OffsetDateTime,
        most: u32,
    ) -> StoreResult<u64> {
        let pictures = &mut self.work.runs.word_pictures.pictures;
        let mut old: Vec<_> = pictures
            .iter()
            .filter(|(((p, _), _), stored)| {
                *p == project && stored.named.is_none() && stored.added_at < before
            })
            .map(|(key, stored)| (stored.added_at, key.clone()))
            .collect();
        old.sort();
        old.truncate(usize::try_from(most).unwrap_or(usize::MAX));
        for (_, key) in &old {
            pictures.remove(key);
        }
        Ok(u64::try_from(old.len()).unwrap_or(u64::MAX))
    }
}
