//! What the tools of one work item take — `yw_item`, `yw_edit`, `yw_move`, `yw_hold`, `yw_lift`,
//! `yw_note`, `yw_stage`, `yw_qa`, `yw_drop`, `yw_done`, `yw_link`, `yw_unlink`, `yw_history` — and the page
//! `yw_ready` and `yw_items` read. The checks turn the plain values into what the client sends; the
//! item keys they name are resolved by the caller.

use std::collections::BTreeSet;

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

use yw_client::api::{EditRequest, PageRequest, QaRequest};
use yw_domain::commit::CommitSha;
use yw_domain::item::{
    Environment, ItemKey, LinkKind, Priority, QaResult, Reaches, Severity, Stage, Title,
};
use yw_domain::label::LabelName;
use yw_domain::repo::RepoId;

use super::{ItemKeyInput, invalid};
use crate::failure::Failure;

/// The page of a list: `limit` entries (20 unless given, at most 100) after `cursor`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageInput {
    /// How many entries the page holds, 1 to 100; 20 unless given.
    pub limit: Option<usize>,
    /// The `next` cursor the page before answered; leave it out for the first page.
    pub cursor: Option<String>,
}

impl PageInput {
    /// The page to ask for.
    pub fn page(self) -> PageRequest {
        PageRequest {
            limit: self.limit,
            cursor: self.cursor,
        }
    }
}

/// The stages a list names, each checked.
///
/// # Errors
/// A [`Failure`] naming `field` for a name that is not a stage.
pub fn stages(field: &str, names: &[String]) -> Result<Vec<Stage>, Failure> {
    names
        .iter()
        .map(|name| {
            Stage::parse(name.trim()).map_err(|_| {
                invalid(
                    field,
                    &format!(
                        "'{name}' is not a stage; use open, claimed, in_review, ready_for_qa or closed"
                    ),
                )
            })
        })
        .collect()
}

/// The labels a list names, each checked.
///
/// # Errors
/// A [`Failure`] naming `field` for a name no label can have.
pub fn labels(field: &str, names: &[String]) -> Result<BTreeSet<LabelName>, Failure> {
    names
        .iter()
        .map(|name| LabelName::parse(name).map_err(|error| invalid(field, &error.to_string())))
        .collect()
}

/// The reason of a change, which every change gives.
fn reason(text: &str) -> Result<String, Failure> {
    if text.trim().is_empty() {
        return Err(invalid("reason", "say why, in one line"));
    }
    Ok(text.to_owned())
}

/// A name of a list, `none` taking the field's value away.
fn listed(name: Option<&String>) -> Option<Option<String>> {
    name.map(|name| (name != "none").then(|| name.clone()))
}

/// `yw_edit`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// The title.
    pub title: Option<String>,
    /// The priority, 0 to 4; lower is sooner.
    pub priority: Option<u8>,
    /// The severity, S1 to S4; `none` takes it away.
    pub severity: Option<String>,
    /// The module, one the project's settings list; `none` takes it away.
    pub module: Option<String>,
    /// The environment, one the project's settings list; `none` takes it away.
    pub environment: Option<String>,
    /// The work type, one the project's settings list; `none` takes it away.
    pub work_type: Option<String>,
    /// What the item is about, in Markdown (up to 8000 characters); an empty text takes it away.
    pub summary: Option<String>,
    /// The item it is part of, by local id or reference; `none` takes it out of what it is part of.
    pub parent: Option<ItemKeyInput>,
    /// The project's labels it gets, by name; the others it has stay.
    #[serde(default)]
    pub add_labels: Vec<String>,
    /// The labels it loses, by name.
    #[serde(default)]
    pub remove_labels: Vec<String>,
    /// Why you change it, in one line.
    pub reason: String,
}

impl EditInput {
    /// The item it becomes part of; `Some(None)` when it leaves what it is part of.
    ///
    /// # Errors
    /// A [`Failure`] naming the field when it names no item.
    pub fn parent(&self) -> Result<Option<Option<ItemKey>>, Failure> {
        self.parent
            .as_ref()
            .map(|parent| match parent {
                ItemKeyInput::Text(text) if text.trim() == "none" => Ok(None),
                key @ (ItemKeyInput::Id(_) | ItemKeyInput::Text(_)) => key.key("parent").map(Some),
            })
            .transpose()
    }

    /// The change to send, without the item it becomes part of, which a key names.
    ///
    /// # Errors
    /// A [`Failure`] naming the field at fault.
    pub fn request(&self) -> Result<EditRequest, Failure> {
        Ok(EditRequest {
            title: self
                .title
                .as_deref()
                .map(|text| {
                    Title::parse(text).map_err(|error| invalid("title", &error.to_string()))
                })
                .transpose()?,
            priority: self
                .priority
                .map(|number| {
                    Priority::new(number).map_err(|error| invalid("priority", &error.to_string()))
                })
                .transpose()?,
            severity: self
                .severity
                .as_deref()
                .map(|text| {
                    if text == "none" {
                        Ok(None)
                    } else {
                        Severity::parse(text)
                            .map(Some)
                            .map_err(|error| invalid("severity", &error.to_string()))
                    }
                })
                .transpose()?,
            module: listed(self.module.as_ref()),
            environment: listed(self.environment.as_ref()),
            work_type: listed(self.work_type.as_ref()),
            summary: self.summary.clone(),
            parent: None,
            add_labels: labels("add_labels", &self.add_labels)?,
            remove_labels: labels("remove_labels", &self.remove_labels)?,
            reason: reason(&self.reason)?,
        })
    }
}

/// `yw_move`: one place for the item, and why.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// Just before this item.
    pub before: Option<ItemKeyInput>,
    /// Just after this item.
    pub after: Option<ItemKeyInput>,
    /// Before every item.
    pub top: Option<bool>,
    /// After every item.
    pub bottom: Option<bool>,
    /// Why you move it, in one line.
    pub reason: String,
}

/// Where a move puts the item, once read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// Just before the item.
    Before(ItemKey),
    /// Just after the item.
    After(ItemKey),
    /// Before every item.
    Top,
    /// After every item.
    Bottom,
}

impl MoveInput {
    /// The one place the input names, and the reason.
    ///
    /// # Errors
    /// A [`Failure`] for no place, two places, or no reason.
    pub fn place(&self) -> Result<(Place, String), Failure> {
        let mut places = Vec::new();
        if let Some(key) = &self.before {
            places.push(Place::Before(key.key("before")?));
        }
        if let Some(key) = &self.after {
            places.push(Place::After(key.key("after")?));
        }
        if self.top == Some(true) {
            places.push(Place::Top);
        }
        if self.bottom == Some(true) {
            places.push(Place::Bottom);
        }
        let reason = reason(&self.reason)?;
        match <[Place; 1]>::try_from(places) {
            Ok([place]) => Ok((place, reason)),
            Err(_) => Err(invalid(
                "before",
                "name one place: before or after an item, top or bottom",
            )),
        }
    }
}

/// `yw_hold`: what the item waits for, one of `until_item` with `reaches`, `until_commit` with
/// `environment`, or `needs_person`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HoldInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// Wait until this item reaches the point `reaches` names.
    pub until_item: Option<ItemKeyInput>,
    /// `done` (recorded as a dependency), `merged` or `deployed:<environment>`.
    pub reaches: Option<String>,
    /// Wait until this commit, `<repo>@<sha>`, is deployed to `environment`.
    pub until_commit: Option<String>,
    /// The environment the commit is deployed to.
    pub environment: Option<String>,
    /// Wait until a person decides and lifts the hold.
    pub needs_person: Option<bool>,
    /// What the hold says to whoever reads why the item waits.
    pub text: String,
}

/// What a hold waits for, once read; the item it may name is resolved by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wait {
    /// Another item reaching a point, written as the server reads it.
    UntilItem(ItemKey, String),
    /// A commit deployed to an environment.
    UntilCommit(RepoId, CommitSha, Environment),
    /// A person's decision.
    NeedsPerson,
}

impl HoldInput {
    /// What the hold waits for.
    ///
    /// # Errors
    /// A [`Failure`] naming the field at fault, or when the input names no wait or two.
    pub fn wait(&self) -> Result<Wait, Failure> {
        let mut waits = Vec::new();
        if let Some(key) = &self.until_item {
            let reaches = self.reaches.as_deref().ok_or_else(|| {
                invalid(
                    "reaches",
                    "say how far: done, merged or deployed:<environment>",
                )
            })?;
            Reaches::parse(reaches).map_err(|error| invalid("reaches", &error.to_string()))?;
            waits.push(Wait::UntilItem(key.key("until_item")?, reaches.to_owned()));
        }
        if let Some(text) = &self.until_commit {
            let (repo, commit) = text
                .split_once('@')
                .ok_or_else(|| invalid("until_commit", "name the commit as <repo>@<sha>"))?;
            let environment = self
                .environment
                .as_deref()
                .ok_or_else(|| invalid("environment", "name the environment the commit reaches"))?;
            waits.push(Wait::UntilCommit(
                RepoId::parse(repo).map_err(|error| invalid("until_commit", &error.to_string()))?,
                CommitSha::parse(commit)
                    .map_err(|error| invalid("until_commit", &error.to_string()))?,
                Environment::parse(environment)
                    .map_err(|error| invalid("environment", &error.to_string()))?,
            ));
        }
        if self.needs_person == Some(true) {
            waits.push(Wait::NeedsPerson);
        }
        match <[Wait; 1]>::try_from(waits) {
            Ok([wait]) => Ok(wait),
            Err(_) => Err(invalid(
                "until_item",
                "name one wait: until_item with reaches, until_commit with environment, or needs_person",
            )),
        }
    }
}

/// `yw_lift`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LiftInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// The hold's id, as `yw_item` shows it.
    pub hold: u64,
    /// Why you lift it, in one line.
    pub reason: String,
}

impl LiftInput {
    /// The reason.
    ///
    /// # Errors
    /// A [`Failure`] for an empty one.
    pub fn reason(&self) -> Result<String, Failure> {
        reason(&self.reason)
    }
}

/// `yw_note`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// What you found, decided or did.
    pub text: String,
    /// Mean it for the item's issue in the tracker too.
    pub publish: Option<bool>,
}

/// `yw_stage`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// `ready_for_qa`, or `claimed` to take it back; `in_review` comes only from recording a pull
    /// request for review.
    pub stage: String,
    /// Why you move it, in one line.
    pub reason: String,
    /// Only when the item is at one of these stages; it stays where it is otherwise.
    pub if_stage: Option<Vec<String>>,
}

impl StageInput {
    /// The stage, the reason and the stages the move is limited to.
    ///
    /// # Errors
    /// A [`Failure`] naming the field at fault.
    pub fn checked(&self) -> Result<(Stage, String, Option<Vec<Stage>>), Failure> {
        let stage = stages("stage", std::slice::from_ref(&self.stage))?
            .into_iter()
            .next()
            .ok_or_else(|| invalid("stage", "name the stage"))?;
        let only_from = self
            .if_stage
            .as_deref()
            .map(|names| stages("if_stage", names))
            .transpose()?;
        Ok((stage, reason(&self.reason)?, only_from))
    }
}

/// `yw_qa`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QaInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// What the check came to: `passed`, `failed` or `blocked`.
    pub result: String,
    /// What the check found, in one line.
    pub summary: String,
    /// The commit that was checked: the pull request's own, not the one a build merged it into. Without
    /// it, the same outcome told again is not taken for a new check.
    pub commit: Option<String>,
    /// What a person has to decide, in one line, when somebody does: the item is held until somebody
    /// lifts the hold or a newer outcome is recorded. Say it again with each one while the question
    /// is open.
    pub needs_person: Option<String>,
}

impl QaInput {
    /// The outcome to record.
    ///
    /// # Errors
    /// A [`Failure`] naming the field at fault.
    pub fn checked(&self) -> Result<QaRequest, Failure> {
        let result = QaResult::parse(self.result.trim())
            .map_err(|error| invalid("result", &error.to_string()))?;
        let commit = self
            .commit
            .as_deref()
            .map(CommitSha::parse)
            .transpose()
            .map_err(|error| invalid("commit", &error.to_string()))?;
        Ok(QaRequest {
            result,
            commit,
            summary: self.summary.clone(),
            needs_person: self.needs_person.clone(),
        })
    }
}

/// `yw_drop`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DropInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// Why nobody will do it, in one line.
    pub reason: String,
}

impl DropInput {
    /// The reason.
    ///
    /// # Errors
    /// A [`Failure`] for an empty one.
    pub fn reason(&self) -> Result<String, Failure> {
        reason(&self.reason)
    }
}

/// `yw_done`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DoneInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// The evidence the work is done: what was checked, where and how. An item done already
    /// takes it as further evidence.
    pub evidence: Option<String>,
}

/// `yw_link`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// The other item.
    pub other: ItemKeyInput,
    /// `same` (the newer of the two is dropped), `follow_up`, `sibling`, `twin`, `found_at` or `differs`.
    pub kind: String,
}

impl LinkInput {
    /// How the two relate.
    ///
    /// # Errors
    /// A [`Failure`] for a kind that is not one.
    pub fn kind(&self) -> Result<LinkKind, Failure> {
        LinkKind::parse(&self.kind).map_err(|error| invalid("kind", &error.to_string()))
    }
}

/// `yw_unlink`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnlinkInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// The other item.
    pub other: ItemKeyInput,
    /// `follow_up`, `sibling`, `twin`, `found_at` or `differs`.
    pub kind: String,
    /// Why you take it back, in one line.
    pub reason: String,
}

impl UnlinkInput {
    /// How the two relate, and why that is taken back.
    ///
    /// # Errors
    /// A [`Failure`] for a kind that is not one or a missing reason.
    pub fn taken_back(&self) -> Result<(LinkKind, String), Failure> {
        let kind =
            LinkKind::parse(&self.kind).map_err(|error| invalid("kind", &error.to_string()))?;
        Ok((kind, reason(&self.reason)?))
    }
}

/// `yw_history`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HistoryInput {
    /// The item: its local id or its reference.
    pub key: ItemKeyInput,
    /// How many events the page holds, 1 to 100; 20 unless given.
    pub limit: Option<usize>,
    /// The `next` cursor the page before answered; leave it out for the newest events.
    pub cursor: Option<String>,
}
