//! A project's settings: timing, edit policy, and per repository its areas and hot-file rules.

mod code;
mod document;
mod duration;
mod knowledge;
mod lists;
mod older_clients;
mod radar;
mod recipients;
mod repositories;
mod review;
mod slots;
mod tracker;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Duration;

pub use code::CodeSettings;
pub use document::{
    AreaDocument, BoardDocument, CloseDocument, CodeDocument, ColumnsDocument, CommandDocument,
    ContractDocument, FieldsDocument, HotRuleDocument, KnowledgeDocument, KnowledgeRoleDocument,
    KnowledgeSupersededDocument, ListsDocument, PrStatusDocument, ProtectedRefDocument,
    PublishDocument, RecipientDocument, RepoDocument, SettingsDocument, SlotDocument,
    TrackerDocument,
};
pub use duration::{DurationError, format_duration, parse_duration};
pub use knowledge::KnowledgeSettings;
pub(crate) use lists::is_list_name;
pub use lists::{ItemLists, ListKind};
pub use recipients::{RecipientRule, Recipients, RecipientsError, UnknownRecipient};
pub use repositories::RepoSpec;
use repositories::{RepoInput, parse_repo};
pub use slots::SlotError;
pub use tracker::{
    Board, BoardOwnerType, CloseOn, Columns, MappedFields, PublishRule, PublishWhen, TrackedRepo,
    TrackerSettings, TrackerSettingsError,
};

use crate::area::{Area, AreaName, AreaNameError, QualifiedArea};
use crate::document::RoleRuleError;
use crate::handle::Handle;
use crate::hot_rule::{HotRuleRefused, HotRuleRegistry, NoteError, RecipeError};
use crate::item::{SourceStatus, SourceStatusError};
use crate::paths::{PathGlobError, RepoPath};
use crate::protection::{ProtectedTarget, ProtectedTargetError};
use crate::radar::BranchNameError;
use crate::repo::{RemoteUrl, RemoteUrlError, RepoId, RepoIdError};
use crate::review::PrRef;
use crate::slot::SlotCatalog;

/// Whether a governed path needs a live claim.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EditPolicy {
    /// A member with no live claim gets `needs-claim` on a governed path.
    #[default]
    RequireClaim,
    /// A member with no live claim may edit governed paths nobody holds.
    Advise,
}

/// A project's validated settings. Built only by [`ProjectSettings::parse`], so every value in it
/// holds the rules stated there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSettings {
    stale_after: Duration,
    release_after: Duration,
    idle_area_after: Duration,
    free_areas_at: Vec<SourceStatus>,
    grant_after: Duration,
    heartbeat_every: Duration,
    yield_escalates_after: Duration,
    edit_policy: EditPolicy,
    raised_per_hour: u32,
    lists_repositories: bool,
    repos: Vec<RepoSpec>,
    slots: SlotCatalog,
    arbiters: BTreeSet<Handle>,
    recipients: Recipients,
    lists: ItemLists,
    tracker: Option<TrackerSettings>,
    knowledge: KnowledgeSettings,
}

/// Why a settings document is refused. Each message names the setting at fault.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SettingsError {
    /// The `[tracker]` table is refused.
    #[error(transparent)]
    Tracker(TrackerSettingsError),
    /// The recipients are refused.
    #[error(transparent)]
    Recipients(RecipientsError),
    /// `stale_after` is not a duration.
    #[error("stale_after: {0}")]
    StaleAfter(DurationError),
    /// `stale_after` is outside 1 hour to 30 days.
    #[error("stale_after is between 1 hour and 30 days")]
    StaleAfterOutOfRange,
    /// `release_after` is not a duration.
    #[error("release_after: {0}")]
    ReleaseAfter(DurationError),
    /// `release_after` is outside 1 to 90 days.
    #[error("release_after is between 1 and 90 days")]
    ReleaseAfterOutOfRange,
    /// `release_after` is not longer than `stale_after`, so a claim would be released before it
    /// went stale.
    #[error("release_after is longer than stale_after")]
    ReleaseAfterNotPastStale,
    /// `idle_area_after` is not a duration.
    #[error("idle_area_after: {0}")]
    IdleAreaAfter(DurationError),
    /// `idle_area_after` is outside 1 to 90 days.
    #[error("idle_area_after is between 1 and 90 days")]
    IdleAreaAfterOutOfRange,
    /// `grant_after` is not a duration.
    #[error("grant_after: {0}")]
    GrantAfter(DurationError),
    /// `grant_after` is outside 1 minute to 1 day.
    #[error("grant_after is between 1 minute and 1 day")]
    GrantAfterOutOfRange,
    /// A state of `free_areas_at` is not a tracker state.
    #[error("free_areas_at: '{text}': {error}")]
    FreeAreasAt {
        /// The state as written.
        text: String,
        /// What is wrong with it.
        #[source]
        error: SourceStatusError,
    },
    /// `free_areas_at` names one state twice.
    #[error("free_areas_at names '{state}' twice")]
    DuplicateFreeAreasAt {
        /// The state.
        state: SourceStatus,
    },
    /// `heartbeat_every` is not a duration.
    #[error("heartbeat_every: {0}")]
    HeartbeatEvery(DurationError),
    /// `heartbeat_every` is outside 1 to 15 minutes.
    #[error("heartbeat_every is between 1 and 15 minutes")]
    HeartbeatEveryOutOfRange,
    /// `yield_escalates_after` is not a duration.
    #[error("yield_escalates_after: {0}")]
    YieldEscalatesAfter(DurationError),
    /// `yield_escalates_after` is outside 5 minutes to 24 hours.
    #[error("yield_escalates_after is between 5 minutes and 24 hours")]
    YieldEscalatesAfterOutOfRange,
    /// `raised_per_hour` is outside 1 to 1000.
    #[error("raised_per_hour is between 1 and 1000")]
    RaisedPerHourOutOfRange,
    /// Top-level areas, hot rules, protected refs, a pull-request status, contracts, area
    /// dependencies or a code graph sit beside a `repos` list.
    #[error(
        "areas, hot rules, protected refs, pr_status, contracts, area_deps and code are declared either at the top level, for a project with one repository, or inside each entry of repos, never both"
    )]
    MixedLayout,
    /// A reader of a repository's code graph is no handle.
    #[error("code of repository '{repo}': reader '{text}' is not a member's handle")]
    CodeReader {
        /// The repository.
        repo: RepoId,
        /// The reader as written.
        text: String,
    },
    /// `keep` of a repository's code graph is outside 1 to 50.
    #[error("code of repository '{repo}': keep is between 1 and 50")]
    CodeKeepOutOfRange {
        /// The repository.
        repo: RepoId,
    },
    /// The default branch of a repository's code graph is no branch name.
    #[error("code of repository '{repo}': branch: {error}")]
    CodeBranch {
        /// The repository.
        repo: RepoId,
        /// What is wrong with it.
        #[source]
        error: BranchNameError,
    },
    /// A repository id is invalid.
    #[error("repository '{id}': {error}")]
    RepoId {
        /// The id as written.
        id: String,
        /// What is wrong with it.
        #[source]
        error: RepoIdError,
    },
    /// Two repositories share an id.
    #[error("repository '{repo}' is declared twice")]
    DuplicateRepo {
        /// The id.
        repo: RepoId,
    },
    /// A repository's remote is invalid.
    #[error("repository '{repo}': {error}")]
    Remote {
        /// The repository.
        repo: RepoId,
        /// What is wrong with its remote.
        #[source]
        error: RemoteUrlError,
    },
    /// Two repositories share a remote.
    #[error("two repositories have the remote {remote}")]
    DuplicateRemote {
        /// The remote.
        remote: RemoteUrl,
    },
    /// An area name is invalid.
    #[error("area '{name}' of repository '{repo}': {error}")]
    AreaName {
        /// The repository.
        repo: RepoId,
        /// The name as written.
        name: String,
        /// What is wrong with it.
        #[source]
        error: AreaNameError,
    },
    /// Two areas of one repository share a name.
    #[error("area {area} is declared twice")]
    DuplicateArea {
        /// The area.
        area: QualifiedArea,
    },
    /// An area has no glob.
    #[error("area {area} has no paths")]
    AreaWithoutPaths {
        /// The area.
        area: QualifiedArea,
    },
    /// An area's glob is invalid.
    #[error("area {area}, path '{glob}': {error}")]
    AreaGlob {
        /// The area.
        area: QualifiedArea,
        /// The glob as written.
        glob: String,
        /// What is wrong with it.
        #[source]
        error: PathGlobError,
    },
    /// A hot-file rule has no glob.
    #[error("hot rule {number} of repository '{repo}' has no paths")]
    HotRuleWithoutPaths {
        /// The repository.
        repo: RepoId,
        /// The rule's position, counting from 1.
        number: usize,
    },
    /// A hot-file rule's glob is invalid.
    #[error("hot rule {number} of repository '{repo}', path '{glob}': {error}")]
    HotRuleGlob {
        /// The repository.
        repo: RepoId,
        /// The rule's position, counting from 1.
        number: usize,
        /// The glob as written.
        glob: String,
        /// What is wrong with it.
        #[source]
        error: PathGlobError,
    },
    /// A hot-file rule names an area its repository does not declare.
    #[error(
        "hot rule {number} of repository '{repo}' names the area '{area}', which that repository does not declare"
    )]
    HotRuleArea {
        /// The repository.
        repo: RepoId,
        /// The rule's position, counting from 1.
        number: usize,
        /// The area as written.
        area: String,
    },
    /// A hot-file rule's note is invalid.
    #[error("hot rule {number} of repository '{repo}': {error}")]
    HotRuleNote {
        /// The repository.
        repo: RepoId,
        /// The rule's position, counting from 1.
        number: usize,
        /// What is wrong with the note.
        #[source]
        error: NoteError,
    },
    /// A hot-file rule's recipe is invalid.
    #[error("hot rule {number} of repository '{repo}': {error}")]
    HotRuleRecipe {
        /// The repository.
        repo: RepoId,
        /// The rule's position, counting from 1.
        number: usize,
        /// What is wrong with the recipe.
        #[source]
        error: RecipeError,
    },
    /// A hot-file rule's kind is unknown or refuses its configuration.
    #[error("hot rule {number} of repository '{repo}': {error}")]
    HotRule {
        /// The repository.
        repo: RepoId,
        /// The rule's position, counting from 1.
        number: usize,
        /// Why the rule was refused.
        #[source]
        error: HotRuleRefused,
    },
    /// A slot is refused.
    #[error("slot '{slot}': {error}")]
    Slot {
        /// The slot's name as written.
        slot: String,
        /// What is wrong with it.
        #[source]
        error: SlotError,
    },
    /// A rule of the knowledge base that gives documents a role is none.
    #[error("knowledge role {number}: {error}")]
    KnowledgeRole {
        /// The rule's position, counting from 1.
        number: usize,
        /// What is wrong with it.
        #[source]
        error: RoleRuleError,
    },
    /// What tells that a document of the knowledge base is superseded is no sign.
    #[error("knowledge superseded: {0}")]
    KnowledgeSuperseded(#[source] RoleRuleError),
    /// The knowledge base has more rules of roles than it may.
    #[error("knowledge names more than {most} roles")]
    KnowledgeRoles {
        /// How many it may have.
        most: usize,
    },
    /// A name of a list is not 1 to 40 lowercase letters, digits or dashes.
    #[error("lists.{list}: '{text}' is not 1 to 40 lowercase letters, digits or dashes")]
    ListName {
        /// The list.
        list: ListKind,
        /// The name as written.
        text: String,
    },
    /// A list names one name twice.
    #[error("lists.{list} names '{name}' twice")]
    DuplicateListName {
        /// The list.
        list: ListKind,
        /// The name.
        name: String,
    },
    /// An arbiter is not a handle.
    #[error("arbiters: '{text}' is not a member's handle")]
    Arbiter {
        /// The text as written.
        text: String,
    },
    /// A protected ref names no branches and no tags as its rules allow.
    #[error("protected ref '{text}' of repository '{repo}': {error}")]
    ProtectedRef {
        /// The repository.
        repo: RepoId,
        /// The ref as written.
        text: String,
        /// What is wrong with it.
        #[source]
        error: ProtectedTargetError,
    },
    /// A ref or pattern is protected twice.
    #[error("protected ref '{text}' of repository '{repo}' is declared twice")]
    DuplicateProtectedRef {
        /// The repository.
        repo: RepoId,
        /// The ref as written.
        text: String,
    },
    /// A pusher is not a handle.
    #[error("protected ref '{target}': pusher '{text}' is not a member's handle")]
    Pusher {
        /// The protected ref.
        target: ProtectedTarget,
        /// The text as written.
        text: String,
    },
    /// A pull-request status's context is not one.
    #[error("pr_status of repository '{repo}': {error}")]
    StatusContext {
        /// The repository.
        repo: RepoId,
        /// What is wrong with it.
        #[source]
        error: crate::pr_status::StatusContextError,
    },
    /// A contract has no glob.
    #[error("contract {number} of repository '{repo}' has no paths")]
    ContractWithoutPaths {
        /// The repository.
        repo: RepoId,
        /// The contract's position, counting from 1.
        number: usize,
    },
    /// A contract's glob is invalid.
    #[error("contract {number} of repository '{repo}', path '{glob}': {error}")]
    ContractGlob {
        /// The repository.
        repo: RepoId,
        /// The contract's position, counting from 1.
        number: usize,
        /// The glob as written.
        glob: String,
        /// What is wrong with it.
        #[source]
        error: PathGlobError,
    },
    /// A contract's consumer is malformed or names what the project does not declare.
    #[error(
        "contract {number} of repository '{repo}': the consumer '{text}' is not written 'repo:*', 'repo:area' or 'area', or names a repository or area the project does not declare"
    )]
    ContractConsumer {
        /// The repository.
        repo: RepoId,
        /// The contract's position, counting from 1.
        number: usize,
        /// The consumer as written.
        text: String,
    },
    /// An area dependency is declared for an area the repository does not declare.
    #[error("area_deps of repository '{repo}': '{area}' is not an area of that repository")]
    AreaDepArea {
        /// The repository.
        repo: RepoId,
        /// The area as written.
        area: String,
    },
    /// An area depends on an area that is malformed, not declared, or itself.
    #[error(
        "area_deps of repository '{repo}': area '{area}' depends on '{text}', which is not another area the project declares"
    )]
    AreaDep {
        /// The repository.
        repo: RepoId,
        /// The depending area as written.
        area: String,
        /// The dependency as written.
        text: String,
    },
}

/// Why an area named by a person does not resolve.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AreaLookupError {
    /// The text is neither `repo:area` nor an area name.
    #[error("'{text}' is not an area name")]
    Malformed {
        /// The text as given.
        text: String,
    },
    /// No repository declares such an area.
    #[error("the project declares no area '{text}'")]
    NotFound {
        /// The text as given.
        text: String,
    },
    /// Several repositories declare an area of that name.
    #[error("several repositories declare an area '{text}'; name one of them as repo:area")]
    Ambiguous {
        /// The text as given.
        text: String,
        /// The areas it could mean.
        candidates: Vec<QualifiedArea>,
    },
}

/// Why a checkout cannot be governed by these settings.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CheckoutRefused {
    /// The project lists repositories and the checkout does not say which one it is.
    #[error("this project has several repositories; the checkout's configuration names its repo")]
    RepoRequired,
    /// The checkout names a repository the settings do not list.
    #[error("the project lists no repository '{repo}'")]
    UnknownRepo {
        /// The repository named.
        repo: RepoId,
    },
}

const DEFAULT_STALE_AFTER: Duration = Duration::hours(24);
const DEFAULT_HEARTBEAT_EVERY: Duration = Duration::minutes(1);
const STALE_AFTER_RANGE: (Duration, Duration) = (Duration::hours(1), Duration::days(30));
const DEFAULT_RELEASE_AFTER: Duration = Duration::days(7);
const RELEASE_AFTER_RANGE: (Duration, Duration) = (Duration::days(1), Duration::days(90));
const DEFAULT_IDLE_AREA_AFTER: Duration = Duration::days(7);
const IDLE_AREA_AFTER_RANGE: (Duration, Duration) = (Duration::days(1), Duration::days(90));
const DEFAULT_GRANT_AFTER: Duration = Duration::minutes(10);
const GRANT_AFTER_RANGE: (Duration, Duration) = (Duration::minutes(1), Duration::days(1));
const HEARTBEAT_EVERY_RANGE: (Duration, Duration) = (Duration::minutes(1), Duration::minutes(15));
const DEFAULT_YIELD_ESCALATES_AFTER: Duration = Duration::minutes(30);
const YIELD_ESCALATES_AFTER_RANGE: (Duration, Duration) =
    (Duration::minutes(5), Duration::hours(24));

/// How many high or urgent messages one member may write within an hour, unless the settings say.
pub const DEFAULT_RAISED_PER_HOUR: u32 = 10;

const RAISED_PER_HOUR_RANGE: std::ops::RangeInclusive<u32> = 1..=1000;

impl ProjectSettings {
    /// Validates a settings document.
    ///
    /// The rules: `stale_after` between 1 hour and 30 days (default 24 hours); `release_after`
    /// between 1 and 90 days and longer than `stale_after` (default 7 days, or one day more than
    /// `stale_after` when that is 7 days or longer); `idle_area_after` between 1 and 90 days
    /// (default 7 days); `free_areas_at` a list of tracker states, each 1 to 40 characters with no
    /// control characters and each once (default none); `grant_after` between 1 minute and 1 day
    /// (default 10 minutes); `heartbeat_every`
    /// between 1 and 15 minutes (default 1 minute); `yield_escalates_after` between 5 minutes and
    /// 24 hours (default 30 minutes); `raised_per_hour` between 1 and 1000 (default
    /// 10); either top-level areas and rules or a `repos`
    /// list, never both; repository ids and remotes unique; area names unique within their
    /// repository, each area with at least one glob; each hot rule with at least one glob, a kind
    /// the registry knows, and, for kinds that take one, an area its repository declares; slot
    /// names unique, each slot with `max_hold` between 1 minute and 24 hours, `offer_for` between
    /// 1 minute and 1 hour (default 5 minutes), `max_wait` between 1 minute and 24 hours (default
    /// 2 hours), at most 20 command patterns that compile within their limits, and frozen refs of
    /// declared repositories, each a branch or a prefix of branches; arbiters named by handle, each
    /// once; recipients with names that do not read the same, each with at least one approver named by
    /// handle and, when its publishers are named, at least one of those; per repository, protected refs written `refs/heads/<branch>`, `refs/heads/<prefix>*`,
    /// `refs/tags/<name>` or `refs/tags/<prefix>*`, each once, their pushers named by handle, and a
    /// pull-request status whose context is 1 to 100 characters (off, `dibs` and not describing the
    /// holder by default); per repository, contracts each with at least one valid glob and
    /// consumers that name a listed repository (`repo:*`) or a declared area, and area
    /// dependencies from a declared area of the repository to other declared areas; per repository,
    /// a code graph whose readers are named by handle (every member by default), which keeps between
    /// 1 and 50 generations (default 5) and no texts by default; under `lists`,
    /// the modules, environments and work types items may name, each 1 to 40 lowercase letters,
    /// digits or dashes and each once in its list (default none); under `tracker`, the rules of
    /// [`TrackerSettings`] (default none); under `knowledge`, whether the project keeps documents (default
    /// no) and at most 100 rules of their roles. Whether an arbiter, a pusher, an approver, a reader of a
    /// code graph or the tracker's reader is a member is for the project to say, not the document.
    ///
    /// # Errors
    /// The first [`SettingsError`] found, in document order.
    pub fn parse(
        document: &SettingsDocument,
        hot_rules: &HotRuleRegistry,
    ) -> Result<Self, SettingsError> {
        let stale_after = parse_in_range(
            document.stale_after.as_deref(),
            DEFAULT_STALE_AFTER,
            STALE_AFTER_RANGE,
            SettingsError::StaleAfter,
            SettingsError::StaleAfterOutOfRange,
        )?;
        let release_after = parse_in_range(
            document.release_after.as_deref(),
            default_release_after(stale_after),
            RELEASE_AFTER_RANGE,
            SettingsError::ReleaseAfter,
            SettingsError::ReleaseAfterOutOfRange,
        )?;
        if release_after <= stale_after {
            return Err(SettingsError::ReleaseAfterNotPastStale);
        }
        let idle_area_after = parse_in_range(
            document.idle_area_after.as_deref(),
            DEFAULT_IDLE_AREA_AFTER,
            IDLE_AREA_AFTER_RANGE,
            SettingsError::IdleAreaAfter,
            SettingsError::IdleAreaAfterOutOfRange,
        )?;
        let free_areas_at = parse_free_areas_at(&document.free_areas_at)?;
        let grant_after = parse_in_range(
            document.grant_after.as_deref(),
            DEFAULT_GRANT_AFTER,
            GRANT_AFTER_RANGE,
            SettingsError::GrantAfter,
            SettingsError::GrantAfterOutOfRange,
        )?;
        let heartbeat_every = parse_in_range(
            document.heartbeat_every.as_deref(),
            DEFAULT_HEARTBEAT_EVERY,
            HEARTBEAT_EVERY_RANGE,
            SettingsError::HeartbeatEvery,
            SettingsError::HeartbeatEveryOutOfRange,
        )?;
        let yield_escalates_after = parse_in_range(
            document.yield_escalates_after.as_deref(),
            DEFAULT_YIELD_ESCALATES_AFTER,
            YIELD_ESCALATES_AFTER_RANGE,
            SettingsError::YieldEscalatesAfter,
            SettingsError::YieldEscalatesAfterOutOfRange,
        )?;
        let raised_per_hour = document.raised_per_hour.unwrap_or(DEFAULT_RAISED_PER_HOUR);
        if !RAISED_PER_HOUR_RANGE.contains(&raised_per_hour) {
            return Err(SettingsError::RaisedPerHourOutOfRange);
        }
        let lists_repositories = !document.repos.is_empty();
        let top_level_repo = !document.areas.is_empty()
            || !document.hot.is_empty()
            || !document.protected_refs.is_empty()
            || document.pr_status.is_some()
            || !document.contracts.is_empty()
            || !document.area_deps.is_empty()
            || document.code.is_some();
        if lists_repositories && top_level_repo {
            return Err(SettingsError::MixedLayout);
        }
        let inputs: Vec<RepoInput<'_>> = if lists_repositories {
            document
                .repos
                .iter()
                .map(|repo| RepoInput {
                    id: &repo.id,
                    remote: Some(&repo.remote),
                    areas: &repo.areas,
                    hot: &repo.hot,
                    protected_refs: &repo.protected_refs,
                    pr_status: repo.pr_status.as_ref(),
                    contracts: &repo.contracts,
                    area_deps: &repo.area_deps,
                    code: repo.code.as_ref(),
                })
                .collect()
        } else {
            vec![RepoInput {
                id: RepoId::IMPLICIT,
                remote: None,
                areas: &document.areas,
                hot: &document.hot,
                protected_refs: &document.protected_refs,
                pr_status: document.pr_status.as_ref(),
                contracts: &document.contracts,
                area_deps: &document.area_deps,
                code: document.code.as_ref(),
            }]
        };
        let mut repos: Vec<RepoSpec> = Vec::with_capacity(inputs.len());
        for input in &inputs {
            let repo = parse_repo(input, hot_rules)?;
            if repos.iter().any(|known| known.id == repo.id) {
                return Err(SettingsError::DuplicateRepo { repo: repo.id });
            }
            if let Some(remote) = &repo.remote
                && repos
                    .iter()
                    .any(|known| known.remote.as_ref() == Some(remote))
            {
                return Err(SettingsError::DuplicateRemote {
                    remote: remote.clone(),
                });
            }
            repos.push(repo);
        }
        radar::check_references(&repos)?;
        let slots = slots::parse_slots(&document.slots, &repos, lists_repositories)
            .map_err(|(slot, error)| SettingsError::Slot { slot, error })?;
        let arbiters = document
            .arbiters
            .iter()
            .map(|text| {
                Handle::parse(text).map_err(|_| SettingsError::Arbiter { text: text.clone() })
            })
            .collect::<Result<BTreeSet<Handle>, _>>()?;
        let recipients = recipients::parse_recipients(&document.recipients)
            .map_err(SettingsError::Recipients)?;
        let lists = lists::parse_lists(&document.lists)?;
        let listed: Vec<(RepoId, Option<RemoteUrl>)> = repos
            .iter()
            .map(|repo| (repo.id.clone(), repo.remote.clone()))
            .collect();
        let tracker = tracker::parse_tracker(document.tracker.as_ref(), &listed)
            .map_err(SettingsError::Tracker)?;
        let knowledge = knowledge::parse_knowledge(document.knowledge.as_ref())?;
        Ok(Self {
            stale_after,
            release_after,
            idle_area_after,
            free_areas_at,
            grant_after,
            heartbeat_every,
            yield_escalates_after,
            edit_policy: document.edit_policy.unwrap_or_default(),
            raised_per_hour,
            lists_repositories,
            repos,
            slots,
            arbiters,
            recipients,
            lists,
            tracker,
            knowledge,
        })
    }

    /// What the project says of its knowledge base.
    pub const fn knowledge(&self) -> &KnowledgeSettings {
        &self.knowledge
    }

    /// The outside tracker the project's items are written to, if it names one.
    pub const fn tracker(&self) -> Option<&TrackerSettings> {
        self.tracker.as_ref()
    }

    /// The names the project allows for its items' modules, environments and work types.
    pub fn lists(&self) -> &ItemLists {
        &self.lists
    }

    /// The members who settle what agents do not agree on, by handle.
    pub fn arbiters(&self) -> &BTreeSet<Handle> {
        &self.arbiters
    }

    /// The recipients the project names, each with who decides on it.
    pub const fn recipients(&self) -> &Recipients {
        &self.recipients
    }

    /// How long a claim stays live after the last sign of its own work: an edit made under it, a
    /// push of its branch, claiming it again.
    pub fn stale_after(&self) -> Duration {
        self.stale_after
    }

    /// How long a working claim may go without a sign of its own work before the server releases
    /// it: always longer than [`ProjectSettings::stale_after`], so a claim is stale first.
    pub fn release_after(&self) -> Duration {
        self.release_after
    }

    /// How long an area of a live claim may go with no sign of the claim's work in it — no edit
    /// made there under the claim, no declaration of it, no path of the claim's branch in it —
    /// before the server gives the area back.
    pub fn idle_area_after(&self) -> Duration {
        self.idle_area_after
    }

    /// The tracker states at which a claim gives every area up and keeps its item, in the order
    /// written; none unless the settings name some.
    pub fn free_areas_at(&self) -> &[SourceStatus] {
        &self.free_areas_at
    }

    /// How long a request for a grant, or a wide claim's announcement, waits for the holder of the
    /// area before yw grants it on the holder's behalf when nothing else lets it grant sooner.
    pub fn grant_after(&self) -> Duration {
        self.grant_after
    }

    /// Whether `state` is one of [`ProjectSettings::free_areas_at`], compared exactly as an import
    /// sends it.
    pub fn frees_areas_at(&self, state: &SourceStatus) -> bool {
        self.free_areas_at.contains(state)
    }

    /// How often a session sends a heartbeat.
    pub fn heartbeat_every(&self) -> Duration {
        self.heartbeat_every
    }

    /// How long a request to hand an area over from debt work waits before it is escalated to the
    /// arbiters.
    pub fn yield_escalates_after(&self) -> Duration {
        self.yield_escalates_after
    }

    /// The edit policy.
    pub fn edit_policy(&self) -> EditPolicy {
        self.edit_policy
    }

    /// How many high or urgent messages one member may write within an hour.
    pub fn raised_per_hour(&self) -> u32 {
        self.raised_per_hour
    }

    /// Whether the settings list their repositories, rather than describing one implicit repository.
    pub fn lists_repositories(&self) -> bool {
        self.lists_repositories
    }

    /// The slots, in declaration order.
    pub fn slots(&self) -> &SlotCatalog {
        &self.slots
    }

    /// The repositories, in declaration order; never empty.
    pub fn repos(&self) -> &[RepoSpec] {
        &self.repos
    }

    /// The repository of this id.
    pub fn repo(&self, id: &RepoId) -> Option<&RepoSpec> {
        self.repos.iter().find(|repo| repo.id == *id)
    }

    /// The repository with this remote.
    pub fn repo_by_remote(&self, remote: &RemoteUrl) -> Option<&RepoSpec> {
        self.repos
            .iter()
            .find(|repo| repo.remote.as_ref() == Some(remote))
    }

    /// The repository a pull request belongs to: the one whose remote's path is the pull request's
    /// (`acme/api` for `acme/api#12`), or, in a project that lists no repositories, its one
    /// repository, whatever the pull request names.
    pub fn repo_of_pr(&self, pr: &PrRef) -> Option<&RepoSpec> {
        if !self.lists_repositories {
            return self.repos.first();
        }
        self.repos.iter().find(|repo| {
            repo.remote
                .as_ref()
                .is_some_and(|remote| remote.path() == pr.repo_path())
        })
    }

    /// A repository named as an integration names it: by its id (`api`) or by its remote's path
    /// (`acme/api`).
    pub fn repo_named(&self, text: &str) -> Option<&RepoSpec> {
        let path = text.trim().to_ascii_lowercase();
        self.repos.iter().find(|repo| {
            repo.id.as_str() == path
                || repo
                    .remote
                    .as_ref()
                    .is_some_and(|remote| remote.path() == path)
        })
    }

    /// Whether the area `dependent` is declared as depending on the area `on`.
    pub fn depends(&self, dependent: &QualifiedArea, on: &QualifiedArea) -> bool {
        self.repo(&dependent.repo)
            .and_then(|repo| repo.area_deps.get(&dependent.name))
            .is_some_and(|targets| targets.contains(on))
    }

    /// The declared area.
    pub fn area(&self, area: &QualifiedArea) -> Option<&Area> {
        self.repo(&area.repo).and_then(|repo| repo.area(&area.name))
    }

    /// Resolves an area as a person names it: `repo:area`, or a bare name that exactly one
    /// repository declares.
    ///
    /// # Errors
    /// [`AreaLookupError`] when the text is malformed, names nothing, or is ambiguous.
    pub fn resolve_area(&self, text: &str) -> Result<QualifiedArea, AreaLookupError> {
        let malformed = || AreaLookupError::Malformed {
            text: text.to_owned(),
        };
        let not_found = || AreaLookupError::NotFound {
            text: text.to_owned(),
        };
        if text.contains(':') {
            let area = QualifiedArea::parse(text).map_err(|_| malformed())?;
            return self.area(&area).map(|_| area.clone()).ok_or_else(not_found);
        }
        let name = AreaName::parse(text).map_err(|_| malformed())?;
        let mut candidates: Vec<QualifiedArea> = self
            .repos
            .iter()
            .filter(|repo| repo.area(&name).is_some())
            .map(|repo| repo.qualify(&name))
            .collect();
        match candidates.len() {
            0 => Err(not_found()),
            1 => Ok(candidates.remove(0)),
            _ => Err(AreaLookupError::Ambiguous {
                text: text.to_owned(),
                candidates,
            }),
        }
    }

    /// The repository a checkout governs, given the repository id its configuration names. A project
    /// that lists no repositories has one, which a checkout naming none (or naming it) governs.
    ///
    /// # Errors
    /// [`CheckoutRefused`] when a project with repositories gets no id, or the id is not listed.
    pub fn checkout_repo(&self, repo: Option<&RepoId>) -> Result<&RepoSpec, CheckoutRefused> {
        match repo {
            Some(id) => self
                .repo(id)
                .ok_or_else(|| CheckoutRefused::UnknownRepo { repo: id.clone() }),
            None if self.lists_repositories => Err(CheckoutRefused::RepoRequired),
            None => self.repos.first().ok_or(CheckoutRefused::RepoRequired),
        }
    }

    /// Whether an area or hot-file rule of the path's repository matches it. A path of a repository
    /// the settings do not list is not governed.
    pub fn is_governed(&self, path: &RepoPath) -> bool {
        self.repo(&path.repo)
            .is_some_and(|repo| repo.is_governed(&path.path))
    }

    /// The settings written back as a document that parses to the same settings.
    pub fn to_document(&self) -> SettingsDocument {
        let areas = |repo: &RepoSpec| -> Vec<AreaDocument> {
            repo.areas
                .iter()
                .map(|area| AreaDocument {
                    name: area.name.to_string(),
                    paths: area.paths.iter().map(ToString::to_string).collect(),
                })
                .collect()
        };
        let hot = |repo: &RepoSpec| -> Vec<HotRuleDocument> {
            repo.hot
                .iter()
                .map(|rule| HotRuleDocument {
                    paths: rule.paths().iter().map(ToString::to_string).collect(),
                    kind: rule.kind().to_string(),
                    area: rule.area().map(|area| area.name.to_string()),
                    note: rule.note().map(ToString::to_string),
                    recipe: rule.recipe().map(ToString::to_string),
                })
                .collect()
        };
        let protected = |repo: &RepoSpec| review::protected_documents(&repo.protected_refs);
        let status = |repo: &RepoSpec| review::pr_status_document(&repo.pr_status);
        let contracts = radar::contract_documents;
        let area_deps = radar::area_deps_document;
        let mut document = SettingsDocument {
            stale_after: Some(format_duration(self.stale_after)),
            release_after: (self.release_after != default_release_after(self.stale_after))
                .then(|| format_duration(self.release_after)),
            idle_area_after: (self.idle_area_after != DEFAULT_IDLE_AREA_AFTER)
                .then(|| format_duration(self.idle_area_after)),
            free_areas_at: self.free_areas_at.iter().map(ToString::to_string).collect(),
            grant_after: (self.grant_after != DEFAULT_GRANT_AFTER)
                .then(|| format_duration(self.grant_after)),
            heartbeat_every: Some(format_duration(self.heartbeat_every)),
            yield_escalates_after: (self.yield_escalates_after != DEFAULT_YIELD_ESCALATES_AFTER)
                .then(|| format_duration(self.yield_escalates_after)),
            edit_policy: Some(self.edit_policy),
            raised_per_hour: (self.raised_per_hour != DEFAULT_RAISED_PER_HOUR)
                .then_some(self.raised_per_hour),
            slots: slots::slot_documents(&self.slots),
            arbiters: self.arbiters.iter().map(ToString::to_string).collect(),
            recipients: self.recipients.to_documents(),
            lists: self.lists.to_document(),
            tracker: self.tracker.as_ref().map(TrackerSettings::to_document),
            knowledge: knowledge::knowledge_document(&self.knowledge),
            ..SettingsDocument::default()
        };
        if self.lists_repositories {
            document.repos = self
                .repos
                .iter()
                .map(|repo| RepoDocument {
                    id: repo.id.to_string(),
                    remote: repo
                        .remote
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_default(),
                    areas: areas(repo),
                    hot: hot(repo),
                    protected_refs: protected(repo),
                    pr_status: status(repo),
                    contracts: contracts(repo),
                    area_deps: area_deps(repo),
                    code: code::code_document(&repo.code),
                })
                .collect();
        } else if let Some(repo) = self.repos.first() {
            document.areas = areas(repo);
            document.hot = hot(repo);
            document.protected_refs = protected(repo);
            document.pr_status = status(repo);
            document.contracts = contracts(repo);
            document.area_deps = area_deps(repo);
            document.code = code::code_document(&repo.code);
        }
        document
    }
}

/// The release delay a project gets when its settings name none: seven days, or one day past
/// `stale_after` when that is seven days or longer, so the default is always longer than the
/// project's `stale_after` and settings that name no `release_after` always parse.
fn default_release_after(stale_after: Duration) -> Duration {
    if stale_after >= DEFAULT_RELEASE_AFTER {
        stale_after + Duration::days(1)
    } else {
        DEFAULT_RELEASE_AFTER
    }
}

/// The tracker states of `free_areas_at` as written, each parsed as an import parses an item's
/// state and each once.
fn parse_free_areas_at(texts: &[String]) -> Result<Vec<SourceStatus>, SettingsError> {
    let mut states: Vec<SourceStatus> = Vec::with_capacity(texts.len());
    for text in texts {
        let state = SourceStatus::parse(text).map_err(|error| SettingsError::FreeAreasAt {
            text: text.clone(),
            error,
        })?;
        if states.contains(&state) {
            return Err(SettingsError::DuplicateFreeAreasAt { state });
        }
        states.push(state);
    }
    Ok(states)
}

fn parse_in_range(
    text: Option<&str>,
    default: Duration,
    (min, max): (Duration, Duration),
    malformed: fn(DurationError) -> SettingsError,
    out_of_range: SettingsError,
) -> Result<Duration, SettingsError> {
    let value = match text {
        Some(text) => parse_duration(text).map_err(malformed)?,
        None => default,
    };
    if value < min || value > max {
        return Err(out_of_range);
    }
    Ok(value)
}

#[cfg(test)]
mod code_tests;
#[cfg(test)]
mod knowledge_tests;
#[cfg(test)]
mod lists_tests;
#[cfg(test)]
mod tracker_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{document, settings};

    fn refusal(json: &str) -> SettingsError {
        ProjectSettings::parse(&document(json), &HotRuleRegistry::standard()).unwrap_err()
    }

    #[test]
    fn an_empty_document_gets_the_defaults_and_one_implicit_repository() {
        let parsed = settings("{}");
        assert_eq!(parsed.stale_after(), Duration::hours(24));
        assert_eq!(parsed.heartbeat_every(), Duration::minutes(1));
        assert_eq!(parsed.yield_escalates_after(), Duration::minutes(30));
        assert_eq!(parsed.edit_policy(), EditPolicy::RequireClaim);
        assert!(!parsed.lists_repositories());
        assert_eq!(parsed.repos().len(), 1);
        assert_eq!(parsed.repos()[0].id, RepoId::implicit());
        assert_eq!(parsed.repos()[0].remote, None);
    }

    #[test]
    fn timing_bounds() {
        let cases: &[(&str, Option<SettingsError>)] = &[
            (r#"{"stale_after":"1h"}"#, None),
            (r#"{"stale_after":"30d"}"#, None),
            (
                r#"{"stale_after":"59m"}"#,
                Some(SettingsError::StaleAfterOutOfRange),
            ),
            (
                r#"{"stale_after":"30d1s"}"#,
                Some(SettingsError::StaleAfterOutOfRange),
            ),
            (
                r#"{"stale_after":"a day"}"#,
                Some(SettingsError::StaleAfter(DurationError::Malformed)),
            ),
            (r#"{"heartbeat_every":"1m"}"#, None),
            (r#"{"heartbeat_every":"15m"}"#, None),
            (
                r#"{"heartbeat_every":"59s"}"#,
                Some(SettingsError::HeartbeatEveryOutOfRange),
            ),
            (
                r#"{"heartbeat_every":"16m"}"#,
                Some(SettingsError::HeartbeatEveryOutOfRange),
            ),
            (
                r#"{"heartbeat_every":"1"}"#,
                Some(SettingsError::HeartbeatEvery(DurationError::Malformed)),
            ),
            (r#"{"yield_escalates_after":"5m"}"#, None),
            (r#"{"yield_escalates_after":"24h"}"#, None),
            (
                r#"{"yield_escalates_after":"4m59s"}"#,
                Some(SettingsError::YieldEscalatesAfterOutOfRange),
            ),
            (
                r#"{"yield_escalates_after":"24h1s"}"#,
                Some(SettingsError::YieldEscalatesAfterOutOfRange),
            ),
            (
                r#"{"yield_escalates_after":"soon"}"#,
                Some(SettingsError::YieldEscalatesAfter(DurationError::Malformed)),
            ),
            (r#"{"raised_per_hour":1}"#, None),
            (r#"{"raised_per_hour":1000}"#, None),
            (
                r#"{"raised_per_hour":0}"#,
                Some(SettingsError::RaisedPerHourOutOfRange),
            ),
            (
                r#"{"raised_per_hour":1001}"#,
                Some(SettingsError::RaisedPerHourOutOfRange),
            ),
        ];
        for (json, expected) in cases {
            let got = ProjectSettings::parse(&document(json), &HotRuleRegistry::standard()).err();
            assert_eq!(&got, expected, "{json}");
        }
    }

    #[test]
    fn a_claim_is_released_after_seven_days_unless_it_goes_stale_that_late() {
        assert_eq!(settings("{}").release_after(), Duration::days(7));
        assert_eq!(
            settings(r#"{"stale_after":"6d23h"}"#).release_after(),
            Duration::days(7)
        );
        assert_eq!(
            settings(r#"{"stale_after":"7d"}"#).release_after(),
            Duration::days(8)
        );
        assert_eq!(
            settings(r#"{"stale_after":"30d"}"#).release_after(),
            Duration::days(31),
            "settings that name no release delay keep parsing whatever their stale delay"
        );
        assert_eq!(
            settings(r#"{"release_after":"3d"}"#).release_after(),
            Duration::days(3)
        );
    }

    #[test]
    fn a_written_release_delay_is_between_one_and_ninety_days_and_longer_than_the_stale_one() {
        let cases: &[(&str, Option<SettingsError>)] = &[
            (r#"{"stale_after":"1h","release_after":"1d"}"#, None),
            (
                r#"{"release_after":"1d"}"#,
                Some(SettingsError::ReleaseAfterNotPastStale),
            ),
            (r#"{"release_after":"90d"}"#, None),
            (
                r#"{"release_after":"23h59m"}"#,
                Some(SettingsError::ReleaseAfterOutOfRange),
            ),
            (
                r#"{"release_after":"90d1s"}"#,
                Some(SettingsError::ReleaseAfterOutOfRange),
            ),
            (
                r#"{"release_after":"a week"}"#,
                Some(SettingsError::ReleaseAfter(DurationError::Malformed)),
            ),
            (r#"{"stale_after":"2d","release_after":"2d1s"}"#, None),
            (
                r#"{"stale_after":"2d","release_after":"2d"}"#,
                Some(SettingsError::ReleaseAfterNotPastStale),
            ),
            (
                r#"{"stale_after":"10d","release_after":"7d"}"#,
                Some(SettingsError::ReleaseAfterNotPastStale),
            ),
        ];
        for (json, expected) in cases {
            let got = ProjectSettings::parse(&document(json), &HotRuleRegistry::standard()).err();
            assert_eq!(&got, expected, "{json}");
        }
        assert_eq!(
            refusal(r#"{"stale_after":"2d","release_after":"1d"}"#).to_string(),
            "release_after is longer than stale_after"
        );
    }

    #[test]
    fn the_release_delay_is_written_back_only_when_it_is_not_the_default() {
        for (json, written) in [
            ("{}", None),
            (r#"{"stale_after":"10d"}"#, None),
            (r#"{"release_after":"7d"}"#, None),
            (r#"{"stale_after":"10d","release_after":"11d"}"#, None),
            (r#"{"release_after":"3d"}"#, Some("3d")),
            (
                r#"{"stale_after":"10d","release_after":"20d"}"#,
                Some("20d"),
            ),
        ] {
            let parsed = settings(json);
            let document = parsed.to_document();
            assert_eq!(document.release_after.as_deref(), written, "{json}");
            assert_eq!(
                ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap(),
                parsed,
                "{json}"
            );
        }
    }

    #[test]
    fn an_idle_area_is_given_back_after_seven_days_unless_the_settings_say_one_to_ninety() {
        assert_eq!(settings("{}").idle_area_after(), Duration::days(7));
        assert_eq!(
            settings(r#"{"idle_area_after":"3d"}"#).idle_area_after(),
            Duration::days(3)
        );
        let cases: &[(&str, Option<SettingsError>)] = &[
            (r#"{"idle_area_after":"1d"}"#, None),
            (r#"{"idle_area_after":"90d"}"#, None),
            (r#"{"stale_after":"30d","idle_area_after":"1d"}"#, None),
            (
                r#"{"idle_area_after":"23h59m"}"#,
                Some(SettingsError::IdleAreaAfterOutOfRange),
            ),
            (
                r#"{"idle_area_after":"90d1s"}"#,
                Some(SettingsError::IdleAreaAfterOutOfRange),
            ),
            (
                r#"{"idle_area_after":"a week"}"#,
                Some(SettingsError::IdleAreaAfter(DurationError::Malformed)),
            ),
        ];
        for (json, expected) in cases {
            let got = ProjectSettings::parse(&document(json), &HotRuleRegistry::standard()).err();
            assert_eq!(&got, expected, "{json}");
        }
        assert_eq!(
            refusal(r#"{"idle_area_after":"91d"}"#).to_string(),
            "idle_area_after is between 1 and 90 days"
        );
    }

    #[test]
    fn the_idle_area_delay_is_written_back_only_when_it_is_not_the_default() {
        for (json, written) in [
            ("{}", None),
            (r#"{"idle_area_after":"7d"}"#, None),
            (r#"{"idle_area_after":"168h"}"#, None),
            (r#"{"idle_area_after":"3d"}"#, Some("3d")),
        ] {
            let parsed = settings(json);
            let document = parsed.to_document();
            assert_eq!(document.idle_area_after.as_deref(), written, "{json}");
            assert_eq!(
                ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap(),
                parsed,
                "{json}"
            );
        }
    }

    #[test]
    fn no_tracker_state_frees_areas_unless_the_settings_name_some() {
        let plain = settings("{}");
        assert!(plain.free_areas_at().is_empty());
        assert!(plain.to_document().free_areas_at.is_empty());
        assert!(!plain.frees_areas_at(&SourceStatus::parse("Ready for QA").unwrap()));
    }

    #[test]
    fn the_states_that_free_areas_are_kept_as_written_in_order_and_compared_exactly() {
        let set = settings(r#"{"free_areas_at":["Ready for QA"," In Review "]}"#);
        let states: Vec<&str> = set
            .free_areas_at()
            .iter()
            .map(SourceStatus::as_str)
            .collect();
        assert_eq!(
            states,
            ["Ready for QA", "In Review"],
            "trimmed as an import trims"
        );
        assert!(set.frees_areas_at(&SourceStatus::parse("Ready for QA").unwrap()));
        assert!(
            !set.frees_areas_at(&SourceStatus::parse("ready for qa").unwrap()),
            "the case counts"
        );
        assert!(!set.frees_areas_at(&SourceStatus::parse("In Progress").unwrap()));
    }

    #[test]
    fn a_state_that_frees_areas_is_a_tracker_state_named_once() {
        let long = "x".repeat(41);
        let cases = [
            (
                r#"{"free_areas_at":["Ready for QA","Ready for QA"]}"#.to_owned(),
                SettingsError::DuplicateFreeAreasAt {
                    state: SourceStatus::parse("Ready for QA").unwrap(),
                },
            ),
            (
                r#"{"free_areas_at":["Ready for QA"," Ready for QA"]}"#.to_owned(),
                SettingsError::DuplicateFreeAreasAt {
                    state: SourceStatus::parse("Ready for QA").unwrap(),
                },
            ),
            (
                format!(r#"{{"free_areas_at":["{long}"]}}"#),
                SettingsError::FreeAreasAt {
                    text: long.clone(),
                    error: SourceStatusError::Malformed,
                },
            ),
            (
                r#"{"free_areas_at":["  "]}"#.to_owned(),
                SettingsError::FreeAreasAt {
                    text: "  ".to_owned(),
                    error: SourceStatusError::Malformed,
                },
            ),
        ];
        for (json, expected) in cases {
            assert_eq!(refusal(&json), expected, "{json}");
        }
        assert!(
            ProjectSettings::parse(
                &document(&format!(r#"{{"free_areas_at":["{}"]}}"#, "x".repeat(40))),
                &HotRuleRegistry::standard(),
            )
            .is_ok(),
            "forty characters are a state"
        );
        assert_eq!(
            refusal(r#"{"free_areas_at":["Ready for QA","Ready for QA"]}"#).to_string(),
            "free_areas_at names 'Ready for QA' twice"
        );
        assert_eq!(
            refusal(r#"{"free_areas_at":[""]}"#).to_string(),
            "free_areas_at: '': a tracker state is 1 to 40 characters with no control characters"
        );
    }

    #[test]
    fn the_states_that_free_areas_round_trip_through_the_document() {
        for json in [
            "{}",
            r#"{"free_areas_at":["Ready for QA"]}"#,
            r#"{"free_areas_at":["Ready for QA","In Review"]}"#,
        ] {
            let parsed = settings(json);
            let document = parsed.to_document();
            assert_eq!(
                document.free_areas_at,
                parsed
                    .free_areas_at()
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>(),
                "{json}"
            );
            assert_eq!(
                ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap(),
                parsed,
                "{json}"
            );
        }
    }

    #[test]
    fn yw_grants_on_a_holders_behalf_after_ten_minutes_unless_the_settings_say_one_minute_to_a_day()
    {
        assert_eq!(settings("{}").grant_after(), Duration::minutes(10));
        assert_eq!(
            settings(r#"{"grant_after":"20m"}"#).grant_after(),
            Duration::minutes(20)
        );
        let cases: &[(&str, Option<SettingsError>)] = &[
            (r#"{"grant_after":"1m"}"#, None),
            (r#"{"grant_after":"1d"}"#, None),
            (r#"{"stale_after":"1h","grant_after":"1d"}"#, None),
            (
                r#"{"grant_after":"59s"}"#,
                Some(SettingsError::GrantAfterOutOfRange),
            ),
            (
                r#"{"grant_after":"1d1s"}"#,
                Some(SettingsError::GrantAfterOutOfRange),
            ),
            (
                r#"{"grant_after":"soon"}"#,
                Some(SettingsError::GrantAfter(DurationError::Malformed)),
            ),
        ];
        for (json, expected) in cases {
            let got = ProjectSettings::parse(&document(json), &HotRuleRegistry::standard()).err();
            assert_eq!(&got, expected, "{json}");
        }
        assert_eq!(
            refusal(r#"{"grant_after":"2d"}"#).to_string(),
            "grant_after is between 1 minute and 1 day"
        );
    }

    #[test]
    fn the_grant_delay_is_written_back_only_when_it_is_not_the_default() {
        for (json, written) in [
            ("{}", None),
            (r#"{"grant_after":"10m"}"#, None),
            (r#"{"grant_after":"600s"}"#, None),
            (r#"{"grant_after":"20m"}"#, Some("20m")),
            (r#"{"grant_after":"2h"}"#, Some("2h")),
        ] {
            let parsed = settings(json);
            let document = parsed.to_document();
            assert_eq!(document.grant_after.as_deref(), written, "{json}");
            assert_eq!(
                ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap(),
                parsed,
                "{json}"
            );
        }
    }

    #[test]
    fn the_limit_on_raised_messages_defaults_to_ten_and_is_written_only_when_changed() {
        let default = settings("{}");
        assert_eq!(default.raised_per_hour(), DEFAULT_RAISED_PER_HOUR);
        assert_eq!(default.to_document().raised_per_hour, None);
        let set = settings(r#"{"raised_per_hour":25}"#);
        assert_eq!(set.raised_per_hour(), 25);
        assert_eq!(set.to_document().raised_per_hour, Some(25));
    }

    #[test]
    fn arbiters_are_handles_kept_once_in_order() {
        assert!(settings("{}").arbiters().is_empty());
        assert!(settings("{}").to_document().arbiters.is_empty());
        let set = settings(r#"{"arbiters":["bob","alice","bob"]}"#);
        let names: Vec<&str> = set.arbiters().iter().map(Handle::as_str).collect();
        assert_eq!(names, ["alice", "bob"]);
        assert_eq!(set.to_document().arbiters, ["alice", "bob"]);
        assert_eq!(
            ProjectSettings::parse(
                &document(r#"{"arbiters":["Not A Handle"]}"#),
                &HotRuleRegistry::standard()
            ),
            Err(SettingsError::Arbiter {
                text: "Not A Handle".to_owned()
            })
        );
    }

    #[test]
    fn edit_policy_is_read() {
        assert_eq!(
            settings(r#"{"edit_policy":"advise"}"#).edit_policy(),
            EditPolicy::Advise
        );
        assert_eq!(
            settings(r#"{"edit_policy":"require-claim"}"#).edit_policy(),
            EditPolicy::RequireClaim
        );
    }

    #[test]
    fn unknown_fields_are_refused_by_the_document() {
        let parsed: Result<SettingsDocument, _> = serde_json::from_str(r#"{"stale":"1h"}"#);
        assert!(parsed.is_err());
    }

    fn two_repos() -> ProjectSettings {
        settings(
            r#"{"repos":[
                {"id":"api","remote":"https://example.com/acme/api.git","areas":[
                    {"name":"billing","paths":["packages/billing/**"]},
                    {"name":"search","paths":["packages/search/**"]}]},
                {"id":"web","remote":"git@example.com:acme/web.git","areas":[
                    {"name":"billing","paths":["src/billing/**"]},
                    {"name":"checkout","paths":["src/checkout/**"]}]}
            ]}"#,
        )
    }

    #[test]
    fn areas_resolve_qualified_or_by_a_unique_name() {
        let parsed = two_repos();
        let area = |text: &str| QualifiedArea::parse(text).unwrap();
        assert_eq!(
            parsed.resolve_area("web:checkout"),
            Ok(area("web:checkout"))
        );
        assert_eq!(parsed.resolve_area("checkout"), Ok(area("web:checkout")));
        assert_eq!(parsed.resolve_area("search"), Ok(area("api:search")));
        assert_eq!(
            parsed.resolve_area("billing"),
            Err(AreaLookupError::Ambiguous {
                text: "billing".to_owned(),
                candidates: vec![area("api:billing"), area("web:billing")]
            })
        );
        assert!(matches!(
            parsed.resolve_area("api:checkout"),
            Err(AreaLookupError::NotFound { .. })
        ));
        assert!(matches!(
            parsed.resolve_area("nope"),
            Err(AreaLookupError::NotFound { .. })
        ));
        assert!(matches!(
            parsed.resolve_area("Bad Name"),
            Err(AreaLookupError::Malformed { .. })
        ));
        assert!(matches!(
            parsed.resolve_area("x:Bad"),
            Err(AreaLookupError::Malformed { .. })
        ));
    }

    #[test]
    fn repositories_are_found_by_id_and_by_any_spelling_of_their_remote() {
        let parsed = two_repos();
        assert!(parsed.lists_repositories());
        let by_remote = parsed
            .repo_by_remote(&RemoteUrl::parse("https://EXAMPLE.com/acme/web").unwrap())
            .unwrap();
        assert_eq!(by_remote.id.as_str(), "web");
        assert!(parsed.repo(&RepoId::parse("api").unwrap()).is_some());
        assert!(parsed.repo(&RepoId::parse("search").unwrap()).is_none());
    }

    #[test]
    fn a_checkout_finds_its_repository() {
        let listed = two_repos();
        let api = RepoId::parse("api").unwrap();
        let other = RepoId::parse("search").unwrap();
        assert_eq!(listed.checkout_repo(Some(&api)).unwrap().id, api);
        assert_eq!(
            listed.checkout_repo(None),
            Err(CheckoutRefused::RepoRequired)
        );
        assert_eq!(
            listed.checkout_repo(Some(&other)),
            Err(CheckoutRefused::UnknownRepo {
                repo: other.clone()
            })
        );
        let single = settings("{}");
        assert_eq!(single.checkout_repo(None).unwrap().id, RepoId::implicit());
        assert_eq!(
            single.checkout_repo(Some(&RepoId::implicit())).unwrap().id,
            RepoId::implicit()
        );
        assert!(single.checkout_repo(Some(&api)).is_err());
    }

    #[test]
    fn governed_paths_are_those_an_area_or_hot_rule_matches_in_their_own_repository() {
        let parsed = settings(
            r#"{"repos":[
                {"id":"api","remote":"example.com/acme/api","areas":[{"name":"billing","paths":["packages/billing/**"]}],
                 "hot":[{"paths":["composer.lock"],"kind":"regenerate"}]},
                {"id":"web","remote":"example.com/acme/web"}
            ]}"#,
        );
        let path = |text: &str| RepoPath::parse(text).unwrap();
        assert!(parsed.is_governed(&path("api:packages/billing/a.php")));
        assert!(parsed.is_governed(&path("api:composer.lock")));
        assert!(!parsed.is_governed(&path("api:README.md")));
        assert!(!parsed.is_governed(&path("web:packages/billing/a.php")));
        assert!(!parsed.is_governed(&path("web:composer.lock")));
        assert!(!parsed.is_governed(&path("search:composer.lock")));
    }

    #[test]
    fn settings_round_trip_through_their_document() {
        let documents = [
            "{}",
            r#"{"yield_escalates_after":"45m"}"#,
            r#"{"stale_after":"2d","heartbeat_every":"5m","edit_policy":"advise",
                "areas":[{"name":"billing","paths":["packages/billing/**","docs/billing.md"]}],
                "hot":[{"paths":["**/*.lock"],"kind":"regenerate","note":"run the generator"},
                       {"paths":["config/billing.php"],"kind":"owner","area":"billing"}]}"#,
        ];
        for json in documents {
            let parsed = settings(json);
            let again = ProjectSettings::parse(&parsed.to_document(), &HotRuleRegistry::standard())
                .unwrap();
            assert_eq!(again, parsed, "{json}");
        }
        let listed = two_repos();
        let written = listed.to_document();
        assert_eq!(written.repos[0].remote, "example.com/acme/api");
        assert_eq!(
            ProjectSettings::parse(&written, &HotRuleRegistry::standard()).unwrap(),
            listed
        );
    }

    #[test]
    fn the_wait_before_a_yield_is_escalated_is_read_in_both_layouts_and_written_back() {
        for json in [
            r#"{"yield_escalates_after":"1h","areas":[{"name":"billing","paths":["b/**"]}]}"#,
            r#"{"yield_escalates_after":"1h","repos":[{"id":"api","remote":"example.com/acme/api",
                "areas":[{"name":"billing","paths":["b/**"]}]}]}"#,
        ] {
            let parsed = settings(json);
            assert_eq!(parsed.yield_escalates_after(), Duration::hours(1), "{json}");
            let written = parsed.to_document();
            assert_eq!(written.yield_escalates_after.as_deref(), Some("1h"));
            assert_eq!(
                ProjectSettings::parse(&written, &HotRuleRegistry::standard()).unwrap(),
                parsed
            );
        }
        assert_eq!(settings("{}").to_document().yield_escalates_after, None);
    }

    #[test]
    fn errors_read_as_sentences_naming_the_setting() {
        let error = refusal(r#"{"repos":[{"id":"api","remote":"/srv/api"}]}"#);
        assert!(
            error.to_string().starts_with("repository 'api': "),
            "{error}"
        );
        let error = refusal(r#"{"stale_after":"1m"}"#);
        assert_eq!(
            error.to_string(),
            "stale_after is between 1 hour and 30 days"
        );
    }
}
