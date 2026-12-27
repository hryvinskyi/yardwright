//! The rows the store keeps of the pictures that the stories of managed runs name.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::ProjectId;
use yw_domain::run::RunKey;
use yw_domain::run::view::{Picture, PictureDigest};

use super::store::StoreResult;

/// What became of a picture that a story names. One the store has no row of did not come yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureStand {
    /// Its bytes are kept.
    Kept,
    /// The project had no room for its bytes.
    NoRoom,
    /// Its bytes were kept, and went at their date.
    Old,
}

/// How the pictures of one run stand.
pub type PictureStands = BTreeMap<PictureDigest, PictureStand>;

/// The pictures of the runs of the project's members, one of a digest for each run. The steps of a
/// run take the bytes of its pictures along when they go
/// ([`RunRows::delete_old_run_steps`](super::RunRows::delete_old_run_steps)), and the bytes that are
/// kept count among those of the project's files
/// ([`FileRows::files_size`](super::FileRows::files_size)).
#[async_trait]
pub trait RunPictureRows: Send {
    /// How the pictures of each of `runs` stand. A run the store has no picture of is left out.
    async fn run_pictures(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<RunKey>,
    ) -> StoreResult<BTreeMap<RunKey, PictureStands>>;
    /// What a picture of a run holds; `None` when its bytes are not kept.
    async fn run_picture_content(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        sha256: &PictureDigest,
    ) -> StoreResult<Option<Vec<u8>>>;
    /// Keeps a picture of a run that is kept, in place of what was kept of it before: with what it
    /// holds, or, without that, as one there was no room for.
    async fn save_run_picture(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        picture: &Picture,
        content: Option<Vec<u8>>,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Deletes these pictures of a run, those there are.
    async fn delete_run_pictures(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        gone: &BTreeSet<PictureDigest>,
    ) -> StoreResult<()>;
}
