//! The rows the store keeps of what claims' branches change, and of where they overlap.

use async_trait::async_trait;
use std::collections::BTreeSet;

use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::paths::RelPath;
use yw_domain::radar::{Footprint, FootprintDigest, FootprintEntry, Overlap, OverlapKey};
use yw_domain::repo::RepoId;

use super::store::StoreResult;

/// What claims' branches change against their base, and the overlaps found between them.
#[async_trait]
pub trait RadarRows: Send {
    /// Every footprint, without its paths, ordered by item and repository.
    async fn footprints(&mut self, project: ProjectId) -> StoreResult<Vec<Footprint>>;
    /// The footprint of the item's claim in the repository, with its paths.
    async fn footprint(
        &mut self,
        project: ProjectId,
        item: ItemId,
        repo: &RepoId,
    ) -> StoreResult<Option<(Footprint, BTreeSet<RelPath>)>>;
    /// Stores the footprint with these paths, replacing the item's footprint of that repository
    /// and every path it had.
    async fn save_footprint(
        &mut self,
        project: ProjectId,
        footprint: &Footprint,
        paths: &BTreeSet<RelPath>,
    ) -> StoreResult<()>;
    /// Replaces what the radar reads of a stored footprint's paths, leaving the paths as they are;
    /// a footprint that does not exist is left alone.
    async fn set_footprint_digest(
        &mut self,
        project: ProjectId,
        item: ItemId,
        repo: &RepoId,
        digest: &FootprintDigest,
    ) -> StoreResult<()>;
    /// Removes the item's footprint of the repository, with its paths, if there is one.
    async fn delete_footprint(
        &mut self,
        project: ProjectId,
        item: ItemId,
        repo: &RepoId,
    ) -> StoreResult<()>;
    /// Removes every footprint of the item, with its paths.
    async fn delete_footprints(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()>;
    /// The paths of the repository's footprints, of any item, that are among `paths`, ordered by
    /// item and path. The cost follows how many are asked for, not how many are stored.
    async fn footprint_entries(
        &mut self,
        project: ProjectId,
        repo: &RepoId,
        paths: &BTreeSet<RelPath>,
    ) -> StoreResult<Vec<FootprintEntry>>;
    /// Every overlap stored, ordered by key.
    async fn overlaps(&mut self, project: ProjectId) -> StoreResult<Vec<Overlap>>;
    /// Stores the overlap with its order, replacing the one of the same key, order included.
    async fn save_overlap(&mut self, project: ProjectId, overlap: &Overlap) -> StoreResult<()>;
    /// Removes the overlap of this key, if there is one.
    async fn delete_overlap(&mut self, project: ProjectId, key: &OverlapKey) -> StoreResult<()>;
    /// Removes every overlap that names the item.
    async fn delete_overlaps_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<()>;
}
