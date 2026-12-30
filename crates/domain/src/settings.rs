//! A project's settings: timing, edit policy, and per repository its areas and hot-file rules.

mod code;
mod document;
mod duration;
mod lists;
mod radar;
mod review;
mod slots;
mod tracker;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Duration;

pub use code::CodeSettings;
pub use document::{
    AreaDocument, BoardDocument, CloseDocument, CodeDocument, ColumnsDocument, CommandDocument,
    ContractDocument, FieldsDocument, HotRuleDocument, ListsDocument, PrStatusDocument,
    ProtectedRefDocument, PublishDocument, RepoDocument, SettingsDocument, SlotDocument,
    TrackerDocument,
};
pub use duration::{DurationError, format_duration, parse_duration};
pub(crate) use lists::is_list_name;
pub use lists::{ItemLists, ListKind};
pub use slots::SlotError;
pub use tracker::{
    Board, BoardOwnerType, CloseOn, Columns, MappedFields, PublishRule, PublishWhen, TrackedRepo,
    TrackerSettings, TrackerSettingsError,
};

use crate::area::{Area, AreaName, AreaNameError, QualifiedArea};
use crate::handle::Handle;
use crate::hot_rule::{
    HotRuleConfig, HotRuleRefused, HotRuleRegistry, HotRuleSpec, Note, NoteError, Recipe,
    RecipeError,
};
use crate::item::{SourceStatus, SourceStatusError};
use crate::paths::{PathGlob, PathGlobError, RelPath, RepoPath};
use crate::pr_status::PrStatusSettings;
use crate::protection::{ProtectedRef, ProtectedTarget, ProtectedTargetError, RefKind};
use crate::radar::{BranchName, BranchNameError, Contract};
use crate::repo::{RemoteUrl, RemoteUrlError, RepoId, RepoIdError};
use crate::review::PrRef;
use crate::slot::{RepoRef, SlotCatalog};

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

/// One repository of a project: its remote, areas, hot-file rules, protected branches, how its
/// pull requests get a status, its published contracts, which of its areas depend on which, and its
/// published code graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSpec {
    /// The repository's id.
    pub id: RepoId,
    /// Its normalised remote. The one repository of a project that lists none has no remote.
    pub remote: Option<RemoteUrl>,
    /// Its areas, in declaration order.
    pub areas: Vec<Area>,
    /// Its hot-file rules, in declaration order.
    pub hot: Vec<HotRuleSpec>,
    /// Its branches and tags only some members may push to, in declaration order, each ref or
    /// pattern once.
    pub protected_refs: Vec<ProtectedRef>,
    /// Whether and how its pull requests get a status.
    pub pr_status: PrStatusSettings,
    /// Its published contracts, in declaration order.
    pub contracts: Vec<Contract>,
    /// For each of its areas that depends on others, those areas, of any repository; an area
    /// never depends on itself.
    pub area_deps: BTreeMap<AreaName, BTreeSet<QualifiedArea>>,
    /// Who reads its published code graph, and what is kept of it.
    pub code: CodeSettings,
}

impl RepoSpec {
    /// The area of this name.
    pub fn area(&self, name: &AreaName) -> Option<&Area> {
        self.areas.iter().find(|area| area.name == *name)
    }

    /// The first area, in declaration order, that contains the path.
    pub fn area_for(&self, path: &RelPath) -> Option<&Area> {
        self.areas.iter().find(|area| area.contains(path))
    }

    /// The first hot-file rule, in declaration order, whose globs match the path.
    pub fn hot_rule_for(&self, path: &RelPath) -> Option<&HotRuleSpec> {
        self.hot.iter().find(|rule| rule.matches(path))
    }

    /// The area the path is a path of by the repository's hot-file rules: the area of the first
    /// rule matching it, in declaration order, when that rule decides the files it matches as paths
    /// of an area (an `owner` rule), as an edit check decides the path. `None` when no rule matches
    /// or the first that does names no such area.
    pub fn hot_area_for(&self, path: &RelPath) -> Option<&QualifiedArea> {
        self.hot_rule_for(path).and_then(HotRuleSpec::as_area)
    }

    /// Whether the path is merged by hand when two branches change it: as the first hot-file rule
    /// matching it answers, and yes when none matches.
    pub fn merged_by_hand(&self, path: &RelPath) -> bool {
        self.hot_rule_for(path)
            .is_none_or(HotRuleSpec::merged_by_hand)
    }

    /// The hot-file rules that name a recipe, in declaration order: each rule's globs with the
    /// command that regenerates the files they match. Only a rule whose kind takes a recipe names
    /// one.
    pub fn recipes(&self) -> impl Iterator<Item = (&[PathGlob], &Recipe)> {
        self.hot
            .iter()
            .filter_map(|rule| rule.recipe().map(|recipe| (rule.paths(), recipe)))
    }

    /// Whether an area or a hot-file rule matches the path.
    pub fn is_governed(&self, path: &RelPath) -> bool {
        self.hot_rule_for(path).is_some() || self.area_for(path).is_some()
    }

    /// Whether it protects a branch, by its name or by a pattern; protected tags alone do not
    /// count.
    pub fn protects_branch(&self) -> bool {
        self.protected_refs
            .iter()
            .any(|rule| rule.target.kind() == RefKind::Branch)
    }

    /// Whether it protects the branch of this name.
    pub fn protects(&self, branch: &BranchName) -> bool {
        let name = format!("refs/heads/{branch}");
        self.protected_refs
            .iter()
            .any(|rule| rule.target.kind() == RefKind::Branch && rule.target.covers(&name))
    }

    /// Whether it protects branches and yet neither `main` nor `master`, the names a repository's
    /// default branch usually has: a merge then delivers its work only into a protected branch, so
    /// a pull request merged into the default branch completes no claim.
    pub fn leaves_main_unprotected(&self) -> bool {
        let covered = |name: &str| {
            self.protected_refs
                .iter()
                .any(|rule| rule.target.kind() == RefKind::Branch && rule.target.covers(name))
        };
        self.protects_branch() && !covered("refs/heads/main") && !covered("refs/heads/master")
    }

    /// The branch `name` (`refs/heads/main`, or `main`) of this repository.
    pub fn branch(&self, name: &str) -> Option<RepoRef> {
        let full = if name.starts_with("refs/") {
            name.to_owned()
        } else {
            format!("refs/heads/{name}")
        };
        RepoRef::of(self.id.clone(), &full)
    }

    /// The contracts, in declaration order, whose globs match the path.
    pub fn contracts_for<'a>(&'a self, path: &'a RelPath) -> impl Iterator<Item = &'a Contract> {
        self.contracts
            .iter()
            .filter(move |contract| contract.covers(path))
    }

    /// The area name qualified by this repository.
    pub fn qualify(&self, name: &AreaName) -> QualifiedArea {
        QualifiedArea {
            repo: self.id.clone(),
            name: name.clone(),
        }
    }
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
    lists: ItemLists,
    tracker: Option<TrackerSettings>,
}

/// Why a settings document is refused. Each message names the setting at fault.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SettingsError {
    /// The `[tracker]` table is refused.
    #[error(transparent)]
    Tracker(TrackerSettingsError),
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

/// The parts of one repository as written, before validation.
struct RepoInput<'a> {
    id: &'a str,
    remote: Option<&'a str>,
    areas: &'a [AreaDocument],
    hot: &'a [HotRuleDocument],
    protected_refs: &'a [ProtectedRefDocument],
    pr_status: Option<&'a PrStatusDocument>,
    contracts: &'a [ContractDocument],
    area_deps: &'a BTreeMap<String, Vec<String>>,
    code: Option<&'a CodeDocument>,
}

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
    /// once; per repository, protected refs written `refs/heads/<branch>`, `refs/heads/<prefix>*`,
    /// `refs/tags/<name>` or `refs/tags/<prefix>*`, each once, their pushers named by handle, and a
    /// pull-request status whose context is 1 to 100 characters (off, `dibs` and not describing the
    /// holder by default); per repository, contracts each with at least one valid glob and
    /// consumers that name a listed repository (`repo:*`) or a declared area, and area
    /// dependencies from a declared area of the repository to other declared areas; per repository,
    /// a code graph whose readers are named by handle (every member by default), which keeps between
    /// 1 and 50 generations (default 5) and no texts by default; under `lists`,
    /// the modules, environments and work types items may name, each 1 to 40 lowercase letters,
    /// digits or dashes and each once in its list (default none); under `tracker`, the rules of
    /// [`TrackerSettings`] (default none). Whether an arbiter, a pusher, a reader of a code graph or
    /// the tracker's reader is a member is for the project to say, not the document.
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
        let lists = lists::parse_lists(&document.lists)?;
        let listed: Vec<(RepoId, Option<RemoteUrl>)> = repos
            .iter()
            .map(|repo| (repo.id.clone(), repo.remote.clone()))
            .collect();
        let tracker = tracker::parse_tracker(document.tracker.as_ref(), &listed)
            .map_err(SettingsError::Tracker)?;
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
            lists,
            tracker,
        })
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

    /// The same settings with every protected tag left out and the protected branches kept: what
    /// a reader that knows protected branches only can parse.
    #[must_use]
    pub fn without_protected_tags(&self) -> Self {
        let mut kept = self.clone();
        for repo in &mut kept.repos {
            repo.protected_refs
                .retain(|rule| rule.target.kind() == RefKind::Branch);
        }
        kept
    }

    /// The same settings with every hot-file rule's recipe left out and the rules themselves
    /// kept: what a reader that knows no recipe can parse.
    #[must_use]
    pub fn without_recipes(&self) -> Self {
        let mut kept = self.clone();
        for repo in &mut kept.repos {
            repo.hot = std::mem::take(&mut repo.hot)
                .into_iter()
                .map(HotRuleSpec::without_recipe)
                .collect();
        }
        kept
    }

    /// The same settings with what every repository says of its code graph set to its default: what a
    /// reader that knows no code graph can parse, since [`ProjectSettings::to_document`] leaves the
    /// default out.
    #[must_use]
    pub fn without_code(&self) -> Self {
        let mut kept = self.clone();
        for repo in &mut kept.repos {
            repo.code = CodeSettings::default();
        }
        kept
    }

    /// The same settings with every branch pattern left out — each protected ref that covers
    /// branches by a prefix, and each frozen ref of a slot that does — and the branches named
    /// exactly, the tags and the slots themselves kept: what a reader that knows branches by their
    /// exact names only can parse.
    #[must_use]
    pub fn without_branch_patterns(&self) -> Self {
        let mut kept = self.clone();
        for repo in &mut kept.repos {
            repo.protected_refs.retain(|rule| {
                rule.target.kind() == RefKind::Tag || rule.target.prefix().is_none()
            });
        }
        let slots = self
            .slots
            .slots()
            .iter()
            .cloned()
            .map(|mut spec| {
                spec.freezes.retain(|frozen| frozen.prefix().is_none());
                spec
            })
            .collect();
        kept.slots = SlotCatalog::new(slots);
        kept
    }

    /// The same settings with every setting that decides how the server ends claims, takes areas
    /// from them, or grants edits in them on a holder's behalf on its own set to its default: what
    /// a reader that knows none of them can parse, since [`ProjectSettings::to_document`] leaves a
    /// setting at its default out. The claims' liveness, the areas and every other setting are
    /// kept.
    #[must_use]
    pub fn without_claim_endings(&self) -> Self {
        Self {
            release_after: default_release_after(self.stale_after),
            idle_area_after: DEFAULT_IDLE_AREA_AFTER,
            free_areas_at: Vec::new(),
            grant_after: DEFAULT_GRANT_AFTER,
            ..self.clone()
        }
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
            lists: self.lists.to_document(),
            tracker: self.tracker.as_ref().map(TrackerSettings::to_document),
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

fn parse_repo(
    input: &RepoInput<'_>,
    hot_rules: &HotRuleRegistry,
) -> Result<RepoSpec, SettingsError> {
    let id = RepoId::parse(input.id).map_err(|error| SettingsError::RepoId {
        id: input.id.to_owned(),
        error,
    })?;
    let remote = input
        .remote
        .map(|text| {
            RemoteUrl::parse(text).map_err(|error| SettingsError::Remote {
                repo: id.clone(),
                error,
            })
        })
        .transpose()?;
    let mut areas: Vec<Area> = Vec::with_capacity(input.areas.len());
    let mut names = BTreeSet::new();
    for written in input.areas {
        let area = parse_area(&id, written)?;
        if !names.insert(area.name.clone()) {
            return Err(SettingsError::DuplicateArea {
                area: QualifiedArea {
                    repo: id,
                    name: area.name,
                },
            });
        }
        areas.push(area);
    }
    let protected_refs = review::parse_protected_refs(&id, input.protected_refs)?;
    let pr_status = review::parse_pr_status(&id, input.pr_status)?;
    let contracts = radar::parse_contracts(&id, input.contracts)?;
    let code = code::parse_code(&id, input.code)?;
    let mut repo = RepoSpec {
        id,
        remote,
        areas,
        hot: Vec::with_capacity(input.hot.len()),
        protected_refs,
        pr_status,
        contracts,
        area_deps: BTreeMap::new(),
        code,
    };
    repo.area_deps = radar::parse_area_deps(&repo, input.area_deps)?;
    for (index, written) in input.hot.iter().enumerate() {
        let rule = parse_hot_rule(&repo, index + 1, written, hot_rules)?;
        repo.hot.push(rule);
    }
    Ok(repo)
}

fn parse_area(repo: &RepoId, written: &AreaDocument) -> Result<Area, SettingsError> {
    let name = AreaName::parse(&written.name).map_err(|error| SettingsError::AreaName {
        repo: repo.clone(),
        name: written.name.clone(),
        error,
    })?;
    let qualified = || QualifiedArea {
        repo: repo.clone(),
        name: name.clone(),
    };
    if written.paths.is_empty() {
        return Err(SettingsError::AreaWithoutPaths { area: qualified() });
    }
    let paths = written
        .paths
        .iter()
        .map(|glob| {
            PathGlob::parse(glob).map_err(|error| SettingsError::AreaGlob {
                area: qualified(),
                glob: glob.clone(),
                error,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Area { name, paths })
}

fn parse_hot_rule(
    repo: &RepoSpec,
    number: usize,
    written: &HotRuleDocument,
    hot_rules: &HotRuleRegistry,
) -> Result<HotRuleSpec, SettingsError> {
    if written.paths.is_empty() {
        return Err(SettingsError::HotRuleWithoutPaths {
            repo: repo.id.clone(),
            number,
        });
    }
    let paths = written
        .paths
        .iter()
        .map(|glob| {
            PathGlob::parse(glob).map_err(|error| SettingsError::HotRuleGlob {
                repo: repo.id.clone(),
                number,
                glob: glob.clone(),
                error,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let rule_error = |error| SettingsError::HotRule {
        repo: repo.id.clone(),
        number,
        error,
    };
    let kind = hot_rules.kind(&written.kind).map_err(rule_error)?;
    let area = written
        .area
        .as_deref()
        .map(|text| {
            AreaName::parse(text)
                .ok()
                .filter(|name| repo.area(name).is_some())
                .map(|name| repo.qualify(&name))
                .ok_or_else(|| SettingsError::HotRuleArea {
                    repo: repo.id.clone(),
                    number,
                    area: text.to_owned(),
                })
        })
        .transpose()?;
    let note = written
        .note
        .as_deref()
        .map(|text| {
            Note::parse(text).map_err(|error| SettingsError::HotRuleNote {
                repo: repo.id.clone(),
                number,
                error,
            })
        })
        .transpose()?;
    let recipe = written
        .recipe
        .as_deref()
        .map(|text| {
            Recipe::parse(text).map_err(|error| SettingsError::HotRuleRecipe {
                repo: repo.id.clone(),
                number,
                error,
            })
        })
        .transpose()?;
    let rule = hot_rules
        .build(&HotRuleConfig {
            kind: &kind,
            area: area.as_ref(),
            note: note.as_ref(),
        })
        .map_err(rule_error)?;
    if recipe.is_some() && !rule.takes_recipe() {
        return Err(rule_error(HotRuleRefused::RecipeNotAllowed { kind }));
    }
    Ok(HotRuleSpec::new(paths, kind, area, note, recipe, rule))
}

#[cfg(test)]
mod code_tests;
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
    fn without_claim_endings_the_release_delay_is_the_default_and_everything_else_stays() {
        let written = settings(
            r#"{"stale_after":"2d","release_after":"20d","idle_area_after":"30d",
                "free_areas_at":["Ready for QA"],"grant_after":"20m","yield_escalates_after":"1h",
                "areas":[{"name":"billing","paths":["packages/billing/**"]}]}"#,
        );
        let older = written.without_claim_endings();
        assert_eq!(older.release_after(), Duration::days(7));
        assert_eq!(older.idle_area_after(), Duration::days(7));
        assert!(older.free_areas_at().is_empty());
        assert_eq!(older.grant_after(), Duration::minutes(10));
        assert_eq!(older.stale_after(), written.stale_after());
        let mut expected = written.to_document();
        assert_eq!(expected.idle_area_after.as_deref(), Some("30d"));
        assert_eq!(expected.free_areas_at, ["Ready for QA"]);
        assert_eq!(expected.grant_after.as_deref(), Some("20m"));
        expected.release_after = None;
        expected.idle_area_after = None;
        expected.free_areas_at = Vec::new();
        expected.grant_after = None;
        assert_eq!(older.to_document(), expected);
        let late = settings(r#"{"stale_after":"10d","release_after":"30d"}"#);
        assert_eq!(
            late.without_claim_endings().release_after(),
            Duration::days(11),
            "the default follows the stale delay, so what an older reader gets still parses"
        );
        let plain = settings(r#"{"stale_after":"2d"}"#);
        assert_eq!(plain.without_claim_endings(), plain);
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
    fn area_rules() {
        assert_eq!(
            refusal(
                r#"{"areas":[{"name":"billing","paths":["a/**"]},{"name":"billing","paths":["b/**"]}]}"#
            ),
            SettingsError::DuplicateArea {
                area: QualifiedArea::parse("default:billing").unwrap()
            }
        );
        assert_eq!(
            refusal(r#"{"areas":[{"name":"billing","paths":[]}]}"#),
            SettingsError::AreaWithoutPaths {
                area: QualifiedArea::parse("default:billing").unwrap()
            }
        );
        assert_eq!(
            refusal(r#"{"areas":[{"name":"billing"}]}"#),
            SettingsError::AreaWithoutPaths {
                area: QualifiedArea::parse("default:billing").unwrap()
            }
        );
        assert!(matches!(
            refusal(r#"{"areas":[{"name":"Billing","paths":["a/**"]}]}"#),
            SettingsError::AreaName { .. }
        ));
        assert!(matches!(
            refusal(r#"{"areas":[{"name":"billing","paths":["/abs/**"]}]}"#),
            SettingsError::AreaGlob {
                error: PathGlobError::Absolute,
                ..
            }
        ));
    }

    #[test]
    fn hot_rule_rules() {
        let areas = r#""areas":[{"name":"billing","paths":["packages/billing/**"]}]"#;
        let with_hot = |hot: &str| format!("{{{areas},\"hot\":[{hot}]}}");
        assert_eq!(
            refusal(&with_hot(r#"{"paths":[],"kind":"free"}"#)),
            SettingsError::HotRuleWithoutPaths {
                repo: RepoId::implicit(),
                number: 1
            }
        );
        assert!(matches!(
            refusal(&with_hot(r#"{"paths":["x"],"kind":"lock"}"#)),
            SettingsError::HotRule {
                number: 1,
                error: HotRuleRefused::UnknownKind { .. },
                ..
            }
        ));
        assert_eq!(
            refusal(&with_hot(
                r#"{"paths":["x"],"kind":"free"},{"paths":["y"],"kind":"owner","area":"search"}"#
            )),
            SettingsError::HotRuleArea {
                repo: RepoId::implicit(),
                number: 2,
                area: "search".to_owned()
            }
        );
        assert!(matches!(
            refusal(&with_hot(r#"{"paths":["y"],"kind":"owner"}"#)),
            SettingsError::HotRule {
                error: HotRuleRefused::AreaRequired { .. },
                ..
            }
        ));
        assert!(matches!(
            refusal(&with_hot(
                r#"{"paths":["y"],"kind":"free","area":"billing"}"#
            )),
            SettingsError::HotRule {
                error: HotRuleRefused::AreaNotAllowed { .. },
                ..
            }
        ));
        assert!(matches!(
            refusal(&with_hot(r#"{"paths":["y"],"kind":"free","note":"  "}"#)),
            SettingsError::HotRuleNote { .. }
        ));
        assert!(matches!(
            refusal(&with_hot(r#"{"paths":["y/"],"kind":"free"}"#)),
            SettingsError::HotRuleGlob { .. }
        ));
        let parsed = settings(&with_hot(
            r#"{"paths":["y"],"kind":"owner","area":"billing","note":"ask the holder"}"#,
        ));
        let rule = &parsed.repos()[0].hot[0];
        assert_eq!(rule.kind().as_str(), "owner");
        assert_eq!(
            rule.area(),
            Some(&QualifiedArea::parse("default:billing").unwrap())
        );
        assert_eq!(rule.note().map(Note::as_str), Some("ask the holder"));
    }

    #[test]
    fn a_regenerate_rule_names_its_recipe_and_writes_it_back_unchanged() {
        let json = r#"{"hot":[{"paths":["**/*.lock"],"kind":"regenerate","note":"never merge it",
                        "recipe":"  cargo generate-lockfile  "},
                       {"paths":["gen/**"],"kind":"regenerate"}]}"#;
        let parsed = settings(json);
        let hot = &parsed.repos()[0].hot;
        assert_eq!(
            hot[0].recipe().map(Recipe::as_str),
            Some("cargo generate-lockfile")
        );
        assert_eq!(hot[0].note().map(Note::as_str), Some("never merge it"));
        assert_eq!(hot[1].recipe(), None);
        let document = parsed.to_document();
        assert_eq!(
            document.hot[0].recipe.as_deref(),
            Some("cargo generate-lockfile")
        );
        assert_eq!(document.hot[1].recipe, None);
        assert_eq!(
            ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap(),
            parsed
        );
        let other = settings(
            r#"{"hot":[{"paths":["**/*.lock"],"kind":"regenerate","note":"never merge it",
                        "recipe":"make lock"},
                       {"paths":["gen/**"],"kind":"regenerate"}]}"#,
        );
        assert_ne!(
            other, parsed,
            "a changed recipe is a change of the settings"
        );
    }

    #[test]
    fn a_recipe_is_one_short_line_on_a_kind_that_takes_one() {
        let areas = r#""areas":[{"name":"billing","paths":["packages/billing/**"]}]"#;
        let with_hot = |hot: &str| format!("{{{areas},\"hot\":[{hot}]}}");
        let long = "r".repeat(201);
        for recipe in ["", "   ", "make\\nmake check", long.as_str()] {
            let hot = format!(
                r#"{{"paths":["x"],"kind":"free"}},{{"paths":["y"],"kind":"regenerate","recipe":"{recipe}"}}"#
            );
            assert_eq!(
                refusal(&with_hot(&hot)),
                SettingsError::HotRuleRecipe {
                    repo: RepoId::implicit(),
                    number: 2,
                    error: RecipeError::Malformed,
                },
                "{recipe:?}"
            );
        }
        for (name, area) in [
            ("owner", r#","area":"billing""#),
            ("warn-shared", ""),
            ("free", ""),
        ] {
            let hot = format!(r#"{{"paths":["y"],"kind":"{name}"{area},"recipe":"make gen"}}"#);
            let refused = refusal(&with_hot(&hot));
            let kind = HotRuleRegistry::standard().kind(name).unwrap();
            assert_eq!(
                refused,
                SettingsError::HotRule {
                    repo: RepoId::implicit(),
                    number: 1,
                    error: HotRuleRefused::RecipeNotAllowed { kind },
                },
                "{name}"
            );
            assert_eq!(
                refused.to_string(),
                format!("hot rule 1 of repository 'default': a '{name}' rule takes no recipe")
            );
        }
    }

    #[derive(Debug)]
    struct Quiet;

    impl crate::hot_rule::HotRule for Quiet {
        fn decide(&self, _ctx: &crate::hot_rule::HotContext<'_>) -> crate::hot_rule::HotDecision {
            crate::hot_rule::HotDecision::Decide(crate::edit::Verdict::Allowed)
        }
    }

    #[test]
    fn a_kind_registered_later_takes_no_recipe_unless_it_says_so() {
        fn build(
            _config: &HotRuleConfig<'_>,
        ) -> Result<std::sync::Arc<dyn crate::hot_rule::HotRule>, HotRuleRefused> {
            Ok(std::sync::Arc::new(Quiet))
        }
        let registry = HotRuleRegistry::standard().with("quiet", build);
        let refused = ProjectSettings::parse(
            &document(r#"{"hot":[{"paths":["y"],"kind":"quiet","recipe":"make gen"}]}"#),
            &registry,
        )
        .unwrap_err();
        assert_eq!(
            refused,
            SettingsError::HotRule {
                repo: RepoId::implicit(),
                number: 1,
                error: HotRuleRefused::RecipeNotAllowed {
                    kind: registry.kind("quiet").unwrap()
                },
            }
        );
        assert!(
            ProjectSettings::parse(
                &document(r#"{"hot":[{"paths":["y"],"kind":"quiet"}]}"#),
                &registry
            )
            .is_ok()
        );
    }

    #[test]
    fn without_recipes_every_hot_rule_keeps_everything_but_its_recipe() {
        let one = settings(
            r#"{"areas":[{"name":"billing","paths":["packages/billing/**"]}],
                "hot":[{"paths":["**/*.lock"],"kind":"regenerate","note":"never merge it","recipe":"make lock"},
                       {"paths":["deploy/**"],"kind":"owner","area":"billing","note":"ask the holder"}],
                "grant_after":"20m"}"#,
        );
        let many = settings(
            r#"{"repos":[
                {"id":"api","remote":"example.com/acme/api",
                 "hot":[{"paths":["gen/**"],"kind":"regenerate","recipe":"make gen"}]},
                {"id":"web","remote":"example.com/acme/web",
                 "hot":[{"paths":["dist/**"],"kind":"regenerate","recipe":"npm run build"},
                        {"paths":["config/**"],"kind":"warn-shared"}]}]}"#,
        );
        for written in [one, many] {
            let older = written.without_recipes();
            let mut expected = written.to_document();
            let rules = expected.hot.iter_mut().chain(
                expected
                    .repos
                    .iter_mut()
                    .flat_map(|repo| repo.hot.iter_mut()),
            );
            let mut recipes = 0;
            for rule in rules {
                recipes += usize::from(rule.recipe.take().is_some());
            }
            assert!(recipes > 0, "the settings named recipes to leave out");
            assert_eq!(older.to_document(), expected);
            assert!(
                older
                    .repos()
                    .iter()
                    .flat_map(|repo| &repo.hot)
                    .all(|rule| rule.recipe().is_none())
            );
            let path = |text: &str| crate::paths::RelPath::parse(text).unwrap();
            for (repo, kept) in older.repos().iter().zip(written.repos()) {
                for file in ["Cargo.lock", "gen/a.rs", "dist/app.js", "deploy/x.yaml"] {
                    assert_eq!(
                        repo.merged_by_hand(&path(file)),
                        kept.merged_by_hand(&path(file)),
                        "the rules themselves are kept: {file}"
                    );
                }
            }
        }
        let plain = settings(r#"{"hot":[{"paths":["gen/**"],"kind":"regenerate"}]}"#);
        assert_eq!(plain.without_recipes(), plain);
    }

    #[test]
    fn a_repository_lists_the_recipes_of_its_own_rules_in_declaration_order() {
        let parsed = settings(
            r#"{"repos":[
                {"id":"api","remote":"example.com/acme/api",
                 "hot":[{"paths":["**/*.lock","lock/**"],"kind":"regenerate","recipe":"make lock"},
                        {"paths":["config/**"],"kind":"warn-shared"},
                        {"paths":["dist/**"],"kind":"regenerate"},
                        {"paths":["gen/**"],"kind":"regenerate","recipe":"make gen"}]},
                {"id":"web","remote":"example.com/acme/web",
                 "hot":[{"paths":["build/**"],"kind":"regenerate","recipe":"npm run build"}]}]}"#,
        );
        let listed = |repo: &RepoSpec| -> Vec<(Vec<String>, String)> {
            repo.recipes()
                .map(|(paths, recipe)| {
                    (
                        paths.iter().map(ToString::to_string).collect(),
                        recipe.to_string(),
                    )
                })
                .collect()
        };
        assert_eq!(
            listed(&parsed.repos()[0]),
            [
                (
                    vec!["**/*.lock".to_owned(), "lock/**".to_owned()],
                    "make lock".to_owned()
                ),
                (vec!["gen/**".to_owned()], "make gen".to_owned()),
            ]
        );
        assert_eq!(
            listed(&parsed.repos()[1]),
            [(vec!["build/**".to_owned()], "npm run build".to_owned())]
        );
        assert!(listed(&settings("{}").repos()[0]).is_empty());
    }

    #[test]
    fn repository_rules() {
        assert_eq!(
            refusal(
                r#"{"areas":[{"name":"a","paths":["a/**"]}],"repos":[{"id":"api","remote":"example.com/acme/api"}]}"#
            ),
            SettingsError::MixedLayout
        );
        assert_eq!(
            refusal(
                r#"{"hot":[{"paths":["x"],"kind":"free"}],"repos":[{"id":"api","remote":"example.com/acme/api"}]}"#
            ),
            SettingsError::MixedLayout
        );
        assert_eq!(
            refusal(
                r#"{"repos":[{"id":"api","remote":"example.com/acme/api"},{"id":"api","remote":"example.com/acme/web"}]}"#
            ),
            SettingsError::DuplicateRepo {
                repo: RepoId::parse("api").unwrap()
            }
        );
        assert_eq!(
            refusal(
                r#"{"repos":[{"id":"api","remote":"example.com/acme/api"},{"id":"web","remote":"git@example.com:Acme/API.git"}]}"#
            ),
            SettingsError::DuplicateRemote {
                remote: RemoteUrl::parse("example.com/acme/api").unwrap()
            }
        );
        assert!(matches!(
            refusal(r#"{"repos":[{"id":"API","remote":"example.com/acme/api"}]}"#),
            SettingsError::RepoId { .. }
        ));
        assert!(matches!(
            refusal(r#"{"repos":[{"id":"api","remote":"/srv/api"}]}"#),
            SettingsError::Remote { .. }
        ));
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
    fn a_path_is_merged_by_hand_unless_the_first_hot_rule_matching_it_says_otherwise() {
        let parsed = settings(
            r#"{"areas":[{"name":"billing","paths":["src/billing/**"]}],
                "hot":[{"paths":["composer.lock"],"kind":"regenerate"},
                       {"paths":["src/billing/rates.lock"],"kind":"warn-shared"},
                       {"paths":["**/*.lock"],"kind":"regenerate"}]}"#,
        );
        let repo = &parsed.repos()[0];
        let rel = |text: &str| RelPath::parse(text).unwrap();
        assert!(
            repo.merged_by_hand(&rel("src/billing/round.rs")),
            "no rule matches it"
        );
        assert!(!repo.merged_by_hand(&rel("composer.lock")));
        assert!(!repo.merged_by_hand(&rel("web/yarn.lock")));
        assert!(
            repo.merged_by_hand(&rel("src/billing/rates.lock")),
            "the first rule matching it decides, though a later regenerate glob matches it too"
        );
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
