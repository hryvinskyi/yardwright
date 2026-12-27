//! The pictures of the managed runs of the in-memory store.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::ProjectId;
use yw_domain::run::RunKey;
use yw_domain::run::view::{Picture, PictureDigest};

use super::MemoryTx;
use crate::ports::{PictureStand, PictureStands, RunPictureRows, StoreResult};

/// What is kept of one picture.
#[derive(Debug, Clone)]
enum KeptPicture {
    Bytes(Vec<u8>),
    NoRoom,
    Old,
}

impl KeptPicture {
    const fn stand(&self) -> PictureStand {
        match self {
            Self::Bytes(_) => PictureStand::Kept,
            Self::NoRoom => PictureStand::NoRoom,
            Self::Old => PictureStand::Old,
        }
    }

    const fn bytes(&self) -> Option<&Vec<u8>> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            Self::NoRoom | Self::Old => None,
        }
    }
}

/// The pictures of every project's runs.
#[derive(Debug, Clone, Default)]
pub(super) struct PicturesState {
    of_runs: BTreeMap<(ProjectId, RunKey), BTreeMap<PictureDigest, KeptPicture>>,
}

impl PicturesState {
    /// Every run a picture is kept of.
    pub(super) fn runs(&self) -> impl Iterator<Item = &(ProjectId, RunKey)> + '_ {
        self.of_runs.keys()
    }

    /// How many bytes the pictures of a project hold.
    pub(super) fn size(&self, project: ProjectId) -> u64 {
        let of_project = self.of_runs.iter().filter(|((p, _), _)| *p == project);
        of_project
            .flat_map(|(_, pictures)| pictures.values().filter_map(KeptPicture::bytes))
            .map(|bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX))
            .sum()
    }

    /// Whether the bytes of a picture of the run are kept.
    pub(super) fn has_bytes(&self, run: &(ProjectId, RunKey)) -> bool {
        let mut pictures = self.of_runs.get(run).into_iter().flat_map(BTreeMap::values);
        pictures.any(|picture| picture.bytes().is_some())
    }

    /// Lets the bytes of the run's pictures go at their date.
    pub(super) fn let_bytes_go(&mut self, run: &(ProjectId, RunKey)) {
        let pictures = self.of_runs.get_mut(run).into_iter();
        for picture in pictures.flat_map(BTreeMap::values_mut) {
            if picture.bytes().is_some() {
                *picture = KeptPicture::Old;
            }
        }
    }

    /// Deletes the pictures of every run that `stays` does not keep.
    pub(super) fn retain(&mut self, stays: impl Fn(&(ProjectId, RunKey)) -> bool) {
        self.of_runs.retain(|run, _| stays(run));
    }
}

#[async_trait]
impl RunPictureRows for MemoryTx {
    async fn run_pictures(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<RunKey>,
    ) -> StoreResult<BTreeMap<RunKey, PictureStands>> {
        let kept = self.work.runs.pictures.of_runs.iter();
        let asked = kept.filter(|((p, run), _)| *p == project && runs.contains(run));
        let stands = |pictures: &BTreeMap<PictureDigest, KeptPicture>| {
            let stands = pictures.iter();
            stands
                .map(|(sha256, kept)| (sha256.clone(), kept.stand()))
                .collect()
        };
        Ok(asked
            .map(|((_, run), pictures)| (run.clone(), stands(pictures)))
            .collect())
    }

    async fn run_picture_content(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        sha256: &PictureDigest,
    ) -> StoreResult<Option<Vec<u8>>> {
        let pictures = self.work.runs.pictures.of_runs.get(&(project, run.clone()));
        let picture = pictures.and_then(|pictures| pictures.get(sha256));
        Ok(picture.and_then(KeptPicture::bytes).cloned())
    }

    async fn save_run_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        picture: &Picture,
        content: Option<Vec<u8>>,
        _at: OffsetDateTime,
    ) -> StoreResult<()> {
        let pictures = &mut self.work.runs.pictures.of_runs;
        let of_run = pictures.entry((project, run.clone())).or_default();
        let kept = content.map_or(KeptPicture::NoRoom, KeptPicture::Bytes);
        of_run.insert(picture.sha256().clone(), kept);
        Ok(())
    }

    async fn delete_run_pictures(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        gone: &BTreeSet<PictureDigest>,
    ) -> StoreResult<()> {
        let pictures = &mut self.work.runs.pictures.of_runs;
        let key = (project, run.clone());
        if let Some(of_run) = pictures.get_mut(&key) {
            of_run.retain(|sha256, _| !gone.contains(sha256));
            if of_run.is_empty() {
                pictures.remove(&key);
            }
        }
        Ok(())
    }
}
