//! Where published snapshots are kept.

use std::error::Error;

use thiserror::Error;

use super::{
    AnnouncementRefused, AskedKind, Checked, Manifest, Moment, NewPublication, Pack, PackError,
    PackKind, Pointer, PointerMoved, Publication, PublicationId, Published, PublisherId, Receipt,
    Retention, SnapshotRef, StateRefused, Swept, Target, TargetState,
};
use crate::digest::Digest;
use crate::names::RelativePath;
use crate::reader::{Budget, GraphReader, Page};
use crate::snapshot::Shelf;

/// The most publications of one repository that a publisher may have open at one time.
pub const MOST_OPEN: u32 = 2;

type Cause = Box<dyn Error + Send + Sync>;

/// Why an archive did not do what it was asked for. Nothing of it was done.
#[derive(Debug, Error)]
pub enum ArchiveError {
    /// What was announced cannot be published.
    #[error(transparent)]
    Announced(#[from] AnnouncementRefused),
    /// The publisher has [`MOST_OPEN`] publications of the repository open.
    #[error("you have {MOST_OPEN} publications of this repository open; finish or abandon one")]
    TooManyOpen,
    /// There is no such publication on the shelf.
    #[error("there is no such publication")]
    NoPublication,
    /// There is no such snapshot on the shelf, or it was swept.
    #[error("there is no such snapshot any more")]
    NoSnapshot,
    /// The target has no such generation, or it was swept.
    #[error("the target has no such generation")]
    NoGeneration,
    /// The publication is not at the point where this can be done.
    #[error(transparent)]
    State(#[from] StateRefused),
    /// The pack is not one.
    #[error(transparent)]
    Pack(#[from] PackError),
    /// The pack is behind the last one that was announced, or has more rows than were.
    #[error("pack {place} of the {} was not announced", .kind.name())]
    NotAnnounced {
        /// What its rows are.
        kind: PackKind,
        /// Its place.
        place: u32,
    },
    /// Another pack arrived for the same place before.
    #[error("another pack {place} of the {} is there already", .kind.name())]
    PlaceTaken {
        /// What its rows are.
        kind: PackKind,
        /// Its place.
        place: u32,
    },
    /// No file of the publication that has arrived has these facts or this text.
    #[error("no file of the publication has {digest}")]
    NotAsked {
        /// The digest of the facts or of the text.
        digest: Digest,
    },
    /// The parts do not give the facts that they name.
    #[error("what was sent as the facts {digest} are not these facts")]
    Facts {
        /// The digest of the facts.
        digest: Digest,
    },
    /// The parts do not give the text that they name.
    #[error("what was sent as the text {digest} is not this text")]
    Text {
        /// The digest of the text.
        digest: Digest,
    },
    /// With this pack the publication would be larger than one may be.
    #[error("the publication is larger than one may be")]
    TooLarge,
    /// The target stands elsewhere than was expected.
    #[error("the target was published again meanwhile")]
    Moved {
        /// Where it stands now.
        now: Option<Pointer>,
    },
    /// The place to go on from is none among these packs.
    #[error("the packs cannot be gone on with from there")]
    Cursor,
    /// Others write; it can be tried again.
    #[error("the archive is in use; try again")]
    Busy,
    /// The archive cannot be read or written.
    #[error("the archive cannot be used")]
    Unavailable(#[source] Cause),
    /// What is kept cannot be understood.
    #[error("the archive is damaged")]
    Damaged(#[source] Cause),
}

impl From<PointerMoved> for ArchiveError {
    fn from(PointerMoved { now }: PointerMoved) -> Self {
        Self::Moved { now }
    }
}

/// Snapshots on shelves, and how others come to stand beside them. Nothing of one shelf is found or
/// told of through another.
pub trait SnapshotArchive: Send + Sync {
    /// Begins a publication. The same one of the same publisher is found again while it is open or
    /// once it was published.
    ///
    /// # Errors
    /// [`ArchiveError::Announced`], [`ArchiveError::TooManyOpen`], and others when the archive cannot
    /// be used.
    fn begin(
        &self,
        shelf: &Shelf,
        by: &PublisherId,
        new: &NewPublication,
        now: Moment,
    ) -> Result<Publication, ArchiveError>;

    /// Takes a pack. The packs of a publication may come in any order, but for facts and texts, which
    /// come after the files that name them. The same pack twice is one.
    ///
    /// # Errors
    /// [`ArchiveError`] with what is wrong with the pack, of which nothing is kept then. When the last
    /// part of facts or of a text shows that one of the parts is false, all its parts go and it is
    /// missing again.
    fn receive(
        &self,
        id: &PublicationId,
        pack: &Pack,
        now: Moment,
    ) -> Result<Receipt, ArchiveError>;

    /// The first `most` digests behind `after`, in their order, of what the files that arrived name and
    /// the shelf does not hold: facts by their own digest, texts by that of the file.
    ///
    /// # Errors
    /// [`ArchiveError`] when there is no such publication, or it has ended.
    fn missing(
        &self,
        id: &PublicationId,
        kind: AskedKind,
        after: Option<&Digest>,
        most: usize,
    ) -> Result<Page<Digest>, ArchiveError>;

    /// Checks that the snapshot is whole and holds together. From the first check on no pack is taken,
    /// and a snapshot with a fault is turned down for good.
    ///
    /// # Errors
    /// [`ArchiveError`] when there is no such publication, or it was given up.
    fn check(&self, id: &PublicationId, budget: &dyn Budget) -> Result<Checked, ArchiveError>;

    /// Makes the target name the snapshot, if it stands where the publisher expected it. When it names
    /// the same snapshot already, it stays.
    ///
    /// # Errors
    /// [`ArchiveError::Moved`] when the target stands elsewhere, which ends the publication, and
    /// [`ArchiveError::State`] when the snapshot was not found whole.
    fn publish(&self, id: &PublicationId, now: Moment) -> Result<Published, ArchiveError>;

    /// Gives a publication up. One that was given up before stays so.
    ///
    /// # Errors
    /// [`ArchiveError`] when there is no such publication, or it ended otherwise.
    fn abandon(&self, id: &PublicationId, now: Moment) -> Result<(), ArchiveError>;

    /// The publications of a shelf, the last one begun first. Those that ended go with a later sweep.
    ///
    /// # Errors
    /// [`ArchiveError`] when the archive cannot be read.
    fn publications(&self, shelf: &Shelf) -> Result<Vec<Publication>, ArchiveError>;

    /// The targets of a shelf in their order.
    ///
    /// # Errors
    /// [`ArchiveError`] when the archive cannot be read.
    fn targets(&self, shelf: &Shelf) -> Result<Vec<TargetState>, ArchiveError>;

    /// Makes the target name a generation that is there still.
    ///
    /// # Errors
    /// [`ArchiveError::Moved`] when the target stands elsewhere than expected, and
    /// [`ArchiveError::NoGeneration`].
    fn go_back(
        &self,
        shelf: &Shelf,
        target: &Target,
        by: &PublisherId,
        expected: &Pointer,
        to: u64,
        now: Moment,
    ) -> Result<Pointer, ArchiveError>;

    /// Deletes what nothing holds any more, step by step, so that others can write meanwhile. Of each
    /// target the newest generations stay, the one it names, and those with a lease. A branch that
    /// nobody published to for the time of the policy goes whole, but for what has a lease, unless a
    /// publication of it is open. The base of a branch goes when the branch is not there and nobody
    /// published the base for a day. Facts and texts stay as long as a generation or an open
    /// publication names them.
    ///
    /// `now` has to be read before the shelves of the policy are listed: a shelf that was used since
    /// may be one that the list does not have yet, and stays.
    ///
    /// # Errors
    /// [`ArchiveError`] when the archive cannot be written. What was deleted before stays deleted.
    fn sweep(&self, policy: &Retention, now: Moment) -> Result<Swept, ArchiveError>;

    /// Keeps a snapshot at least until a moment. A longer lease stays.
    ///
    /// # Errors
    /// [`ArchiveError::NoSnapshot`] when it is gone.
    fn lease(&self, snapshot: &SnapshotRef, until: Moment) -> Result<(), ArchiveError>;
}

/// Reading what an archive holds.
pub trait SnapshotReads: Send + Sync {
    /// Opens a snapshot. What is read stays the same until the reader ends, even when the snapshot is
    /// swept meanwhile.
    ///
    /// # Errors
    /// [`ArchiveError::NoSnapshot`] when it is gone.
    fn reader(&self, snapshot: &SnapshotRef) -> Result<Box<dyn GraphReader + Send>, ArchiveError>;

    /// What a snapshot consists of, so that it can be taken from its packs elsewhere.
    ///
    /// # Errors
    /// [`ArchiveError::NoSnapshot`] when it is gone.
    fn manifest(&self, snapshot: &SnapshotRef) -> Result<Manifest, ArchiveError>;

    /// The pack behind the text of a [`super::PackCursor`]; none when there are no more.
    ///
    /// # Errors
    /// [`ArchiveError::NoSnapshot`] when it is gone, and [`ArchiveError::Cursor`].
    fn export(
        &self,
        snapshot: &SnapshotRef,
        kind: PackKind,
        after: Option<&str>,
    ) -> Result<Option<Pack>, ArchiveError>;

    /// The text of a file as it was read, byte by byte; none when the snapshot has no such file, or was
    /// published without its texts. Whether the reader may see it is for the caller to know.
    ///
    /// # Errors
    /// [`ArchiveError::NoSnapshot`] when it is gone.
    fn text(
        &self,
        snapshot: &SnapshotRef,
        path: &RelativePath,
    ) -> Result<Option<Vec<u8>>, ArchiveError>;
}
