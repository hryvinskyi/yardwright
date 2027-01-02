//! The ports and registries a composition root hands to the use cases.

use std::sync::Arc;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ref_scheme::RefSchemeRegistry;

use crate::ports::{
    BoardCatalog, ChannelRegistry, Clock, EventNotifier, HistoryPacking, IdGen, ItemSimilarity,
    JointTexts, LinkInbox, Mailer, Offload, Pacer, ProjectErasing, ReviewReader, Store,
    TokenGenerator, TokenHasher, Tracker, TrackerCredentials, TrackerForge, TrackerIngest,
    TrackerTokens,
};
use crate::public_url::PublicUrl;
use crate::use_cases::StoredCredentials;

/// Everything a use case may be built from. Each use case keeps only the parts it uses.
#[derive(Clone)]
pub struct Dependencies {
    /// The store.
    pub store: Arc<dyn Store>,
    /// Erases the projects whose time ran out.
    pub erasing: Arc<dyn ProjectErasing>,
    /// Finds the items similar to an item or a text, which creation and the claim ask before
    /// their transaction opens.
    pub similarity: Arc<dyn ItemSimilarity>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// The id generator.
    pub ids: Arc<dyn IdGen>,
    /// The secret generator.
    pub tokens: Arc<dyn TokenGenerator>,
    /// The secret hasher.
    pub hasher: Arc<dyn TokenHasher>,
    /// Wakes the followers of a project's event log after a commit.
    pub notifier: Arc<dyn EventNotifier>,
    /// The hot-file rule kinds settings may use.
    pub hot_rules: Arc<HotRuleRegistry>,
    /// The reference schemes whose values name a repository.
    pub ref_schemes: Arc<RefSchemeRegistry>,
    /// The outside channels members may be told through; empty when the server sends on none.
    pub channels: Arc<ChannelRegistry>,
    /// The inbox the server's bot reads the messages that link a chat from; `None` when no bot
    /// links chats.
    pub link_inbox: Option<Arc<dyn LinkInbox>>,
    /// Sends invitations and links to sign in by mail; `None` when the server sends no mail.
    pub mailer: Option<Arc<dyn Mailer>>,
    /// Whether the operator has the members who allow it sign in by a link sent to their address.
    pub mail_sign_in: bool,
    /// The address members open yw at, which every notice and every mail links below; `None` when no
    /// channel is configured.
    pub public_url: Option<PublicUrl>,
    /// Whether members' tokens for the outside tracker are kept, and the cipher and tracker they
    /// are kept with.
    pub tracker_tokens: TrackerTokens,
    /// The outside tracker yw writes items to; `None` when the server cannot write to one, so no
    /// project may turn its tracker on.
    pub tracker: Option<Arc<dyn Tracker>>,
    /// Reads the outside tracker's boards, to check a project's tracker settings against its
    /// board; `None` when the server cannot read one.
    pub board_catalog: Option<Arc<dyn BoardCatalog>>,
    /// Reads what changed in the outside tracker, for the ingest that brings it into yw; `None`
    /// when the server cannot read one, so nothing is read.
    pub tracker_ingest: Option<Arc<dyn TrackerIngest>>,
    /// Reads the outside tracker's pull requests, for the forge that brings them into yw; `None`
    /// when the server cannot read one, so nothing is read.
    pub tracker_forge: Option<Arc<dyn TrackerForge>>,
    /// Reads what the reviewers of a pull request say; `None` when the server cannot read the
    /// outside tracker.
    pub review_reader: Option<Arc<dyn ReviewReader>>,
    /// Waits between two writes to the tracker under one token, and between two parts of a project
    /// that is erased.
    pub pacer: Arc<dyn Pacer>,
    /// The most bytes the files of one project and the pictures of its runs hold together; `0` when the
    /// server takes neither.
    pub files_limit: u64,
    /// Where what takes the processor for long is run.
    pub offload: Arc<dyn Offload>,
    /// What makes the earlier texts of documents small.
    pub packing: Arc<dyn HistoryPacking>,
    /// What several people wrote into one document at the same time, put together.
    pub joint_texts: Arc<dyn JointTexts>,
    /// Whether projects may have a knowledge base here.
    pub trial_knowledge: bool,
}

impl Dependencies {
    /// The members' tokens for the outside tracker, as the rest of yw reads and marks them.
    pub fn credentials(&self) -> Arc<dyn TrackerCredentials> {
        Arc::new(StoredCredentials::new(self))
    }
}
