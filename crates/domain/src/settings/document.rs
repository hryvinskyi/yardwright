//! The plain settings document, as a person writes it in a settings file or sends it to the API.
//! Nothing here is validated; [`ProjectSettings::parse`](super::ProjectSettings::parse) does that.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::EditPolicy;
use crate::document::DocumentRole;

/// A project's settings as written.
///
/// A project with one repository declares its `areas` and `hot` rules at the top level and lists
/// no `repos`. A project with several lists them under `repos`, each with its own areas and rules;
/// the two layouts are never mixed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsDocument {
    /// How long a claim stays live after the last sign of its own work: an edit made under it, a
    /// push of its branch, claiming it again (`24h`; 1 hour to 30 days; default 24 hours).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_after: Option<String>,
    /// How long a working claim may go without a sign of its own work before the server releases
    /// it and its item is open again (`7d`; 1 to 90 days and longer than `stale_after`; default 7
    /// days, or one day more than `stale_after` when that is 7 days or longer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_after: Option<String>,
    /// How long an area of a live claim may go with no sign of the claim's work in it — no edit
    /// made there under the claim, no declaration of it, no path of the claim's branch in it —
    /// before the server gives the area back (`7d`; 1 to 90 days; default 7 days).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_area_after: Option<String>,
    /// The tracker states, exactly as an import sends an item's `source_status`, at which a claim
    /// gives every area up and keeps its item: when an import moves a claimed item into one of
    /// them from a state that is not one (`["Ready for QA"]`; each 1 to 40 characters, each once;
    /// default none).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free_areas_at: Vec<String>,
    /// How long a request for a grant, or a wide claim's announcement, waits for the holder of the
    /// area before yw grants it on the holder's behalf when nothing else lets it grant sooner
    /// (`10m`; 1 minute to 1 day; default 10 minutes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_after: Option<String>,
    /// How often a session sends a heartbeat (`1m`; 1 to 15 minutes; default 1 minute).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heartbeat_every: Option<String>,
    /// How long a request to hand an area over from debt work to a feature waits before it is
    /// escalated to the arbiters (`30m`; 5 minutes to 24 hours; default 30 minutes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yield_escalates_after: Option<String>,
    /// Whether a governed path needs a live claim (`require-claim`, the default) or only advises
    /// (`advise`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_policy: Option<EditPolicy>,
    /// How many high or urgent messages one member may write within an hour (1 to 1000; default
    /// 10). What yw itself writes is not counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raised_per_hour: Option<u32>,
    /// The areas of the project's only repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<AreaDocument>,
    /// The hot-file rules of the project's only repository, first match wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hot: Vec<HotRuleDocument>,
    /// The branches of the project's only repository that only some members may push to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protected_refs: Vec<ProtectedRefDocument>,
    /// Whether and how the pull requests of the project's only repository get a status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_status: Option<PrStatusDocument>,
    /// The published contracts of the project's only repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contracts: Vec<ContractDocument>,
    /// Which areas of the project's only repository depend on which others, each area by its name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub area_deps: BTreeMap<String, Vec<String>>,
    /// Who reads the published code graph of the project's only repository, and what is kept of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<CodeDocument>,
    /// The project's repositories, when it has several.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repos: Vec<RepoDocument>,
    /// The project's slots: shared actions one member does at a time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<SlotDocument>,
    /// The handles of the members who settle what agents do not agree on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arbiters: Vec<String>,
    /// Who gets what the project publishes, and who decides on it. Once one is named, nothing is
    /// published to a recipient that is not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recipients: Vec<RecipientDocument>,
    /// The names the project allows for its items' modules, environments and work types.
    #[serde(default, skip_serializing_if = "ListsDocument::is_empty")]
    pub lists: ListsDocument,
    /// The outside tracker the project's items are written to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracker: Option<TrackerDocument>,
    /// The project's knowledge base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knowledge: Option<KnowledgeDocument>,
}

/// What a project says of its knowledge base, as written (`[knowledge]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeDocument {
    /// Whether the project keeps its documents on the server (default false).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub enabled: bool,
    /// Which documents have a role, at most 100 rules; the first one that fits tells, and a document that none
    /// fits is `living`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<KnowledgeRoleDocument>,
    /// What tells that another document took the place of one (default: its `status` begins with
    /// `superseded`). Such a document counts less in a search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded: Option<KnowledgeSupersededDocument>,
}

/// What tells that another document took the place of one, as written (`[knowledge.superseded]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeSupersededDocument {
    /// The field of the metadata (`status`).
    pub field: String,
    /// What its value begins with (`superseded`).
    pub value: String,
}

/// Which documents have a role, as written (`[[knowledge.roles]]`): those in a folder, or those with a value
/// in a field of their metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeRoleDocument {
    /// The folder they lie in, or below (`Decisions`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The field of the metadata (`type`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// The value it has, alone or in a list (`journal`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The role: `living`, `decision` or `journal`.
    pub role: DocumentRole,
}

/// One recipient as written (`[[recipients]]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipientDocument {
    /// Its name, as a release scenario names who gets the result (`production`).
    pub name: String,
    /// The handles of the members who may approve what goes there; at least one.
    #[serde(default)]
    pub approvers: Vec<String>,
    /// The handles of the members who may publish there what was approved; every person of the project
    /// when it is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publishers: Option<Vec<String>>,
    /// Whether whoever proposes may not approve (default no).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub second_person: bool,
}

/// The lists of names a project allows for its items' fields, as written (`[lists]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListsDocument {
    /// The modules an item may belong to (`billing`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<String>,
    /// The environments an item's symptom may be reported in (`production`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub environments: Vec<String>,
    /// The kinds of work an item may be (`code`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_types: Vec<String>,
}

impl ListsDocument {
    /// Whether no list names anything.
    pub fn is_empty(&self) -> bool {
        self.modules.is_empty() && self.environments.is_empty() && self.work_types.is_empty()
    }
}

/// One slot as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotDocument {
    /// Its name (`deploy:prod`).
    pub name: String,
    /// The longest one hold lasts before it is renewed (`30m`; 1 minute to 24 hours).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_hold: Option<String>,
    /// How long an offer to the first waiter stands (`5m`, the default; 1 minute to 1 hour).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_for: Option<String>,
    /// How long a waiter keeps their place without a sign of life (`2h`, the default; 1 minute to
    /// 24 hours).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_wait: Option<String>,
    /// The commands that need the slot, first match wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<CommandDocument>,
    /// Whether its commands run only inside `yw slot run`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub run_only: bool,
    /// The group of slots it excludes, one hold across the group at a time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The branches nobody but the holder may push while it is held (`api:refs/heads/main`; a
    /// project with one repository may write `refs/heads/main`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub freezes: Vec<String>,
    /// A note shown with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One command pattern as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandDocument {
    /// A regular expression matched against one simple command (`^deploy\.sh( |$)`).
    pub matches: String,
    /// A regular expression that excludes a command `matches` matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unless: Option<String>,
}

/// One repository as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepoDocument {
    /// The repository's id (`api`).
    pub id: String,
    /// Its remote, in any form git accepts (`git@example.com:acme/api.git`).
    pub remote: String,
    /// Its areas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<AreaDocument>,
    /// Its hot-file rules, first match wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hot: Vec<HotRuleDocument>,
    /// Its branches that only some members may push to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protected_refs: Vec<ProtectedRefDocument>,
    /// Whether and how its pull requests get a status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_status: Option<PrStatusDocument>,
    /// Its published contracts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contracts: Vec<ContractDocument>,
    /// Which of its areas depend on which others: an area by its name, the areas it depends on
    /// by their name in this repository or as `repo:area` in another.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub area_deps: BTreeMap<String, Vec<String>>,
    /// Who reads its published code graph, and what is kept of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<CodeDocument>,
}

/// What is said of a repository's published code graph, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeDocument {
    /// The handles of the members who read it (every member when it is not written; nobody when it
    /// is empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readers: Option<Vec<String>>,
    /// Whether texts of the source are kept and shown beside the graph (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texts: Option<bool>,
    /// How many generations of each target are kept (1 to 50; default 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<u32>,
    /// The default branch, which a question that names no branch is about (`main`; without it, the
    /// one the forge names, and else `main`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// One published contract as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContractDocument {
    /// The globs of its paths (`schema/**`).
    #[serde(default)]
    pub paths: Vec<String>,
    /// Who consumes it besides the areas that depend on its area: `repo:*` for every path of a
    /// repository, `repo:area` or a bare area of this repository.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consumers: Vec<String>,
}

/// One protected ref as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtectedRefDocument {
    /// The branch, `refs/heads/<name>`, or the tags, `refs/tags/<name>` or `refs/tags/<prefix>*`.
    #[serde(rename = "ref")]
    pub target: String,
    /// The handles of the members who may push to it; none means nobody pushes to it directly.
    #[serde(default)]
    pub pushers: Vec<String>,
}

/// A repository's pull-request status as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrStatusDocument {
    /// Whether its pull requests get a status (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The name the status is filed under (default `dibs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// Whether the status names the slot, its holder and their purpose (default false): everyone
    /// who can read the repository reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub describe_holder: Option<bool>,
}

/// One area as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaDocument {
    /// The area's name inside its repository.
    pub name: String,
    /// The globs it governs.
    #[serde(default)]
    pub paths: Vec<String>,
}

/// One hot-file rule as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HotRuleDocument {
    /// The globs the rule applies to.
    #[serde(default)]
    pub paths: Vec<String>,
    /// The rule's kind (`regenerate`, `owner`, `warn-shared`, `free`).
    pub kind: String,
    /// The area of an `owner` rule, by its name inside the same repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    /// A note shown with the verdict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The command that regenerates the rule's files, for a kind that takes one; shown with the
    /// verdict and never run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe: Option<String>,
}

/// The outside tracker a project's items are written to, as written (`[tracker]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackerDocument {
    /// The kind of tracker (`github`).
    pub kind: String,
    /// The board items are shown on.
    pub board: BoardDocument,
    /// The repositories issues are opened in, each `owner/name`.
    #[serde(default)]
    pub repos: Vec<String>,
    /// The repository an item that names no tracked one gets its issue in.
    pub default_repo: String,
    /// The handle of the member whose token reads the tracker and writes what nobody's change
    /// asked for.
    pub reader: String,
    /// When items are published.
    #[serde(default, skip_serializing_if = "PublishDocument::is_empty")]
    pub publish: PublishDocument,
    /// The column of each stage.
    #[serde(default, skip_serializing_if = "ColumnsDocument::is_empty")]
    pub columns: ColumnsDocument,
    /// The board field each item field is written to.
    #[serde(default, skip_serializing_if = "FieldsDocument::is_empty")]
    pub fields: FieldsDocument,
    /// When an issue closes.
    #[serde(default, skip_serializing_if = "CloseDocument::is_empty")]
    pub close: CloseDocument,
}

/// A tracker's board, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardDocument {
    /// The account that owns it.
    pub owner: String,
    /// Its number within that account.
    pub number: u64,
    /// Whether that account is an `organization` or a `user`.
    pub owner_type: String,
}

/// When a tracker's items are published, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishDocument {
    /// `claimed_or_severity` (the default) or `always`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// The least severity published before an item is claimed (`S3`, the default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_severity: Option<String>,
}

impl PublishDocument {
    /// Whether it says nothing.
    pub const fn is_empty(&self) -> bool {
        self.when.is_none() && self.min_severity.is_none()
    }
}

/// The board column of each stage of an item, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnsDocument {
    /// The column of an open item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    /// The column of a claimed item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claimed: Option<String>,
    /// The column of an item in review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_review: Option<String>,
    /// The column of an item ready for QA.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready_for_qa: Option<String>,
}

impl ColumnsDocument {
    /// Whether it maps no column.
    pub const fn is_empty(&self) -> bool {
        self.published.is_none()
            && self.claimed.is_none()
            && self.in_review.is_none()
            && self.ready_for_qa.is_none()
    }
}

/// The board field each item field is written to, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldsDocument {
    /// The field of an item's severity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    /// The field of an item's module.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// The field of an item's environment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// The field of an item's work type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_type: Option<String>,
}

impl FieldsDocument {
    /// Whether it maps no field.
    pub const fn is_empty(&self) -> bool {
        self.severity.is_none()
            && self.module.is_none()
            && self.environment.is_none()
            && self.work_type.is_none()
    }
}

/// When a tracker's issues close, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CloseDocument {
    /// `completion` (the default) or `evidence`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
}

impl CloseDocument {
    /// Whether it says nothing.
    pub const fn is_empty(&self) -> bool {
        self.on.is_none()
    }
}
