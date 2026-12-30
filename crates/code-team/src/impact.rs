//! What a branch changes, and whom that reaches.

use serde::{Deserialize, Serialize};

use yw_app::Actor;
use yw_code_engine::{Delta, Engine, Federation};
use yw_code_model::answer::{Answer, Impact, Requested};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::publication::{Generation, SnapshotRef, Target};
use yw_code_model::reader::GraphReader as _;
use yw_code_model::snapshot::{Revision, Version};
use yw_domain::radar::BranchName;

use crate::asking::{Asking, Others, limits};
use crate::asks::ImpactAsk;
use crate::blocking::{Lane, done};
use crate::continuing::{Bond, Resumed, place};
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::fragments;
use crate::related::{Places, RelatedWork, related};
use crate::shelf;

/// What a published branch changes against the revision at which it left its base.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchImpact {
    /// The branch.
    pub branch: BranchName,
    /// The state of the branch.
    pub actual: Version,
    /// What it is compared with.
    pub before: Before,
    /// What changed and who depends on it; none when there is nothing to compare with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact: Option<Answer<Impact>>,
    /// The work of others on the same places; none when there is nothing to compare with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<RelatedWork>,
}

/// The state that a branch is compared with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Before {
    /// It is published.
    Compared {
        /// The state.
        version: Version,
    },
    /// It is not published. The newest state of the default branch does not stand in for it: what
    /// others changed there would be told as changes of this branch.
    Missing(MissingBase),
    /// The branch is the default one, which left no other, and the caller named no base.
    DefaultBranch,
}

/// The state that has to be published before a branch can be compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingBase {
    /// The revision; none when the branch was published without saying where it left its base.
    pub revision: Option<Revision>,
    /// What is not known.
    pub gap: Gap,
    /// The command that publishes the branch with its base; none when the caller chose the base, or a
    /// state that the branch does not name any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

/// Tells what a published branch changes, whom that reaches, and who else works on these places.
pub struct ImpactOfBranches {
    deps: Dependencies,
}

impl ImpactOfBranches {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Answers a question.
    ///
    /// # Errors
    /// [`CodeError::NoRepository`] for a repository that the member may not read as for one that is not
    /// there; [`CodeError::NoBranch`] when the branch is not published, and [`CodeError::NoRevision`]
    /// when the revision is not published on it; [`CodeError::ViewExpired`],
    /// [`CodeError::ScopeChanged`] and [`CodeError::Continuation`] when the answer cannot be gone on
    /// with; others when the question cannot be answered.
    pub async fn execute(&self, actor: &Actor, ask: ImpactAsk) -> Result<BranchImpact, CodeError> {
        let asking = Asking::begin(&self.deps, actor, &ask.repository).await?;
        let (repo, branch) = (ask.repository.clone(), ask.branch.clone());
        let blocking = &*self.deps.blocking;
        let mut told = done(blocking, Lane::Read, move || impact(&asking, &ask)).await?;
        if let Some(answer) = &told.impact {
            let places = Places::of(&repo, &answer.result);
            told.related = Some(related(&self.deps, actor, &branch, &places).await?);
        }
        Ok(told)
    }
}

/// The states that a question compares, with the other repositories.
struct Compared {
    before: SnapshotRef,
    after: SnapshotRef,
    others: Others,
    resumed: Option<Resumed>,
}

fn impact(asking: &Asking, ask: &ImpactAsk) -> Result<BranchImpact, CodeError> {
    let base = ask.base.as_ref().map_or("", Revision::as_str);
    let revision = ask.revision.as_ref().map_or("", Revision::as_str);
    let across = ask.across.as_ref();
    let bond = Bond {
        scope: asking.scope.digest(),
        asked: place(
            &asking.repo,
            &["impact", ask.branch.as_str(), revision, base],
            across,
        ),
    };
    let compared = match &ask.more {
        Some(more) => go_on(asking, ask, bond.open(more)?)?,
        None => {
            let states = asking.states()?;
            let of_branch = Target::Branch(ask.branch.to_string());
            let newest = shelf::newest(&states, &of_branch)
                .ok_or_else(|| CodeError::NoBranch(ask.branch.clone()))?;
            let after = match &ask.revision {
                Some(revision) => shelf::on_branch(&states, &ask.branch, revision)
                    .ok_or_else(|| CodeError::NoRevision(revision.clone()))?,
                None => newest,
            };
            let default = asking.view.default_branch(&asking.repo)?.name;
            if ask.base.is_none() && ask.branch == default {
                return not_compared(asking, ask, after, Before::DefaultBranch);
            }
            let revision = ask.base.as_ref().or(after.base.as_ref());
            let before =
                revision.and_then(|base| shelf::of_base(&states, &default, &ask.branch, base));
            let Some(before) = before else {
                let missing = missing_base(ask, after, after.number == newest.number);
                return not_compared(asking, ask, after, Before::Missing(missing));
            };
            Compared {
                before: asking.snapshot(before),
                after: asking.snapshot(after),
                others: asking.others(across)?,
                resumed: None,
            }
        }
    };
    compare(asking, ask, &bond, &compared)
}

/// The states that an answer began with.
fn go_on(asking: &Asking, ask: &ImpactAsk, resumed: Resumed) -> Result<Compared, CodeError> {
    let of_branch = Target::Branch(ask.branch.to_string());
    let of_base = Target::BaseOf(ask.branch.to_string());
    let mut snapshots = resumed.snapshots.iter();
    let before = asking.found_again(snapshots.next(), |target| {
        shelf::is_branch(target) || *target == of_base
    })?;
    let after = asking.found_again(snapshots.next(), |target| *target == of_branch)?;
    let others = asking.others_again(ask.across.as_ref(), snapshots.as_slice())?;
    asking.lend(others.refs().chain([&before, &after]))?;
    Ok(Compared {
        before,
        after,
        others,
        resumed: Some(resumed),
    })
}

fn compare(
    asking: &Asking,
    ask: &ImpactAsk,
    bond: &Bond,
    compared: &Compared,
) -> Result<BranchImpact, CodeError> {
    let Compared {
        before,
        after,
        others,
        resumed,
    } = compared;
    let limits = limits(ask.depth, ask.limit, ask.bytes)?;
    let budget = asking.deadline();
    let (old, new) = (asking.open(before)?, asking.open(after)?);
    let graphs = others.open(asking)?;
    let (old, new) = (asking.seen(&*old)?, asking.seen(&*new)?);
    let beside = graphs.iter().map(|graph| asking.seen(&**graph));
    let beside = beside.collect::<Result<Vec<_>, _>>()?;
    let engine = |graph| Engine::new(graph, &budget).within(&asking.scope);
    let federation = Federation::new(engine(&new), beside.iter().collect())?;
    let federation = others.without(federation);
    let delta = Delta::between(&old, &new)?;
    let more = resumed.as_ref().map(|resumed| &resumed.inner);
    let mut answer = federation.impact(&engine(&old), &delta, &limits, more)?;

    answer.requested = Requested::Text(ask.branch.to_string());
    if let Some(inner) = answer.more.take() {
        asking.lend_if_there(others.refs().chain([before, after]))?;
        answer.more = Some(bond.seal(&inner, None));
    }
    let shown = asking.shown([(&asking.repo, after)]);
    let changes = answer.result.changes.iter();
    let changed = changes.filter_map(|change| change.after.as_ref());
    answer.result.fragments = fragments::of(changed, &shown, &*asking.deps.reads)?;
    Ok(BranchImpact {
        branch: ask.branch.clone(),
        actual: new.version().clone(),
        before: Before::Compared {
            version: old.version().clone(),
        },
        impact: Some(answer),
        related: None,
    })
}

/// The answer for a branch that there is nothing to compare with, as `before` says.
fn not_compared(
    asking: &Asking,
    ask: &ImpactAsk,
    after: &Generation,
    before: Before,
) -> Result<BranchImpact, CodeError> {
    let graph = asking.open(&asking.snapshot(after))?;
    Ok(BranchImpact {
        branch: ask.branch.clone(),
        actual: graph.version().clone(),
        before,
        impact: None,
        related: None,
    })
}

/// The base of a branch that is not published. `is_newest` says whether the branch names this state now.
fn missing_base(ask: &ImpactAsk, after: &Generation, is_newest: bool) -> MissingBase {
    let revision = ask.base.as_ref().or(after.base.as_ref());
    // Publishing the branch publishes the revision at which it leaves its base now, and no other one.
    let command = (ask.base.is_none() && is_newest).then(|| publish_command(&ask.branch));
    MissingBase {
        revision: revision.cloned(),
        gap: Gap {
            detail: revision.map(ToString::to_string),
            ..Gap::new(GapReason::NoSnapshot)
        },
        command,
    }
}

/// The command that publishes a branch, with the revision at which it left its base.
pub fn publish_command(branch: &BranchName) -> String {
    format!("yw code publish --target {}", quoted(branch.as_str()))
}

/// A word as a shell reads it back.
fn quoted(word: &str) -> String {
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "-_./".contains(letter);
    if word.chars().all(is_plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}
