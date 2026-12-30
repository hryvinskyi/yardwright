//! What changes an item, as clap reads it.

use std::path::PathBuf;

use clap::{ArgGroup, Args};

use yw_domain::colour::Colour;
use yw_domain::commit::CommitSha;
use yw_domain::item::{
    Environment, ItemKey, LinkKind, Priority, QaResult, Reaches, Severity, Stage, Title,
};
use yw_domain::label::LabelName;
use yw_domain::repo::RepoId;

/// `yw edit`.
#[derive(Debug, Args)]
pub struct EditArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The title.
    #[arg(long, value_parser = Title::parse)]
    pub title: Option<Title>,
    /// The priority: 0 to 4, lower is sooner.
    #[arg(long, value_parser = parse_priority)]
    pub priority: Option<Priority>,
    /// The severity, S1 to S4; `none` takes it away.
    #[arg(long, value_parser = parse_severity)]
    pub severity: Option<OrNone<Severity>>,
    /// The module, one the project's settings list; `none` takes it away.
    #[arg(long, value_parser = parse_listed)]
    pub module: Option<OrNone<String>>,
    /// The environment, one the project's settings list; `none` takes it away.
    #[arg(long, value_parser = parse_listed)]
    pub environment: Option<OrNone<String>>,
    /// The work type, one the project's settings list; `none` takes it away.
    #[arg(long, value_parser = parse_listed)]
    pub work_type: Option<OrNone<String>>,
    /// What the item is about; an empty text takes it away.
    #[arg(long)]
    pub summary: Option<String>,
    /// The item it is part of; `none` takes it out of what it is part of.
    #[arg(long, value_parser = parse_parent)]
    pub parent: Option<OrNone<ItemKey>>,
    /// A label of the project it gets; give it again for another.
    #[arg(long = "label", value_name = "LABEL", value_parser = LabelName::parse, value_delimiter = ',')]
    pub add_labels: Vec<LabelName>,
    /// A label it loses; give it again for another.
    #[arg(long = "no-label", value_name = "LABEL", value_parser = LabelName::parse, value_delimiter = ',')]
    pub remove_labels: Vec<LabelName>,
    /// Why you change it.
    #[arg(long)]
    pub reason: String,
}

/// `yw move`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("place").required(true).args(["before", "after", "top", "bottom"])))]
pub struct MoveArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// Just before this item.
    #[arg(long, value_parser = ItemKey::parse)]
    pub before: Option<ItemKey>,
    /// Just after this item.
    #[arg(long, value_parser = ItemKey::parse)]
    pub after: Option<ItemKey>,
    /// Before every item.
    #[arg(long)]
    pub top: bool,
    /// After every item.
    #[arg(long)]
    pub bottom: bool,
    /// Why you move it.
    #[arg(long)]
    pub reason: String,
}

/// `yw hold`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("wait").required(true).args(["until_item", "until_commit", "needs_person"])))]
pub struct HoldArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// Wait until this item reaches the point `--reaches` names; `done` records that the item is
    /// blocked by it.
    #[arg(long, value_parser = ItemKey::parse, requires = "reaches")]
    pub until_item: Option<ItemKey>,
    /// How far that item's work gets: `done`, `merged` or `deployed:<environment>`.
    #[arg(long, value_parser = parse_reaches)]
    pub reaches: Option<String>,
    /// Wait until this commit of a repository, `<repo>@<sha>`, is deployed to `--env`.
    #[arg(long, value_parser = parse_repo_commit, requires = "env")]
    pub until_commit: Option<(RepoId, CommitSha)>,
    /// The environment the commit is deployed to.
    #[arg(long, value_parser = Environment::parse)]
    pub env: Option<Environment>,
    /// Wait until a person decides, and lifts the hold.
    #[arg(long)]
    pub needs_person: bool,
    /// What the hold says to whoever reads why the item waits.
    #[arg(long)]
    pub text: String,
}

/// `yw lift`.
#[derive(Debug, Args)]
pub struct LiftArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The hold's id, as `yw item` shows it.
    pub hold: u64,
    /// Why you lift it.
    #[arg(long)]
    pub reason: String,
}

/// `yw label`.
#[derive(Debug, Args)]
pub struct LabelArgs {
    /// The label to make, change or delete; every label is shown without one.
    #[arg(value_parser = LabelName::parse)]
    pub name: Option<LabelName>,
    /// Its colour: gray, red, orange, green, teal, blue, violet or pink. A new label is gray
    /// unless you say.
    #[arg(long, visible_alias = "color", value_parser = Colour::parse, requires = "name")]
    pub colour: Option<Colour>,
    /// The name it gets instead, on every work item that has it.
    #[arg(long, value_name = "NEW_NAME", value_parser = LabelName::parse, requires = "name")]
    pub rename: Option<LabelName>,
    /// Delete it, and take it off every work item that has it.
    #[arg(long, conflicts_with_all = ["colour", "rename"], requires = "name")]
    pub delete: bool,
}

/// `yw stage`.
#[derive(Debug, Args)]
pub struct StageArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The stage: `ready_for_qa`, or `claimed` to take it back; `in_review` comes only from
    /// `yw review`.
    #[arg(value_parser = Stage::parse)]
    pub stage: Stage,
    /// Why you move it.
    #[arg(long)]
    pub reason: String,
    /// Only when the item is at one of these stages, comma-separated; it stays where it is
    /// otherwise.
    #[arg(long, value_parser = Stage::parse, value_delimiter = ',')]
    pub if_stage: Vec<Stage>,
}

/// `yw qa`.
#[derive(Debug, Args)]
pub struct QaArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// What the check came to: `passed`, `failed` or `blocked`.
    #[arg(value_parser = QaResult::parse)]
    pub result: QaResult,
    /// What the check found, in one line.
    #[arg(long)]
    pub summary: String,
    /// The commit that was checked: the pull request's own, not the one a build merged it into. Without
    /// it, the same outcome told again is not taken for a new check.
    #[arg(long, value_parser = CommitSha::parse)]
    pub commit: Option<CommitSha>,
    /// A person has to decide something: what, in one line. The item is held until somebody lifts the
    /// hold or a newer outcome is recorded: say it again with each one while the question is open.
    #[arg(long, value_name = "WHY")]
    pub needs_person: Option<String>,
}

/// A work item and the reason of a change that takes nothing else.
#[derive(Debug, Args)]
pub struct ReasonArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// Why.
    #[arg(long)]
    pub reason: String,
}

/// `yw link`.
#[derive(Debug, Args)]
pub struct LinkArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The other item.
    #[arg(value_parser = ItemKey::parse)]
    pub other: ItemKey,
    /// How they relate: `same` (the newer is dropped), `follow_up`, `sibling`, `twin`, `found_at` or `differs`.
    #[arg(value_parser = LinkKind::parse)]
    pub kind: LinkKind,
}

/// `yw unlink`.
#[derive(Debug, Args)]
pub struct UnlinkArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// The other item.
    #[arg(value_parser = ItemKey::parse)]
    pub other: ItemKey,
    /// How they relate: `follow_up`, `sibling`, `twin`, `found_at` or `differs`.
    #[arg(value_parser = LinkKind::parse)]
    pub kind: LinkKind,
    /// Why you take it back.
    #[arg(long)]
    pub reason: String,
}

/// `yw done`.
#[derive(Debug, Args)]
pub struct DoneArgs {
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse)]
    pub key: ItemKey,
    /// A file whose text is the evidence the work is done: what was checked, where, and how.
    #[arg(long)]
    pub evidence: Option<PathBuf>,
}

/// A priority as a person writes it.
pub(super) fn parse_priority(text: &str) -> Result<Priority, String> {
    let number = text
        .parse::<u8>()
        .map_err(|_| "a priority is a number from 0 to 4".to_owned())?;
    Priority::new(number).map_err(|error| error.to_string())
}

/// How far another item's work gets, checked and kept as written.
fn parse_reaches(text: &str) -> Result<String, String> {
    Reaches::parse(text)
        .map(|_| text.to_owned())
        .map_err(|error| error.to_string())
}

/// A value given for a field that may have none: `none` takes the field's value away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrNone<T>(pub Option<T>);

/// A severity, or `none` for no severity.
fn parse_severity(text: &str) -> Result<OrNone<Severity>, String> {
    if text == "none" {
        return Ok(OrNone(None));
    }
    Severity::parse(text)
        .map(|severity| OrNone(Some(severity)))
        .map_err(|error| error.to_string())
}

/// A name of a list, or `none` for no value.
fn parse_listed(text: &str) -> Result<OrNone<String>, String> {
    Ok(OrNone((text != "none").then(|| text.to_owned())))
}

/// An item, or `none` for no item.
fn parse_parent(text: &str) -> Result<OrNone<ItemKey>, String> {
    if text == "none" {
        return Ok(OrNone(None));
    }
    ItemKey::parse(text)
        .map(|key| OrNone(Some(key)))
        .map_err(|error| error.to_string())
}

/// A commit of a repository, `<repo>@<sha>`.
fn parse_repo_commit(text: &str) -> Result<(RepoId, CommitSha), String> {
    let (repo, commit) = text
        .split_once('@')
        .ok_or_else(|| "name the commit as <repo>@<sha>".to_owned())?;
    Ok((
        RepoId::parse(repo).map_err(|error| error.to_string())?,
        CommitSha::parse(commit).map_err(|error| error.to_string())?,
    ))
}
