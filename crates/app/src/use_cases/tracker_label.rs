//! Filing an issue label in a member's name for a verified event they attest to.

use std::sync::Arc;

use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{ItemId, MemberId};
use yw_domain::review::PrRef;
use yw_domain::tracker::AddIssueLabel;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing, TrackerRefused};
use crate::item_facts::{LabelAssociation, label_association};
use crate::named::Names;
use crate::ports::{Clock, Store};
use crate::use_cases::tracker_actions::{ActionLine, LabelFiling, line_of, queue_issue_label};
use crate::work::Work;

/// A label filed by the caller, with the issue and the event they verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerLabelInput {
    /// The work item whose tracked issue gets the label.
    pub item: ItemId,
    /// The requested label and attested proof.
    pub label: AddIssueLabel,
}

/// The action filed for the event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiledLabel {
    /// The action as shown by tracker status.
    pub line: ActionLine,
    /// Whether this filing created the action.
    pub created: bool,
}

/// Queues a label on an item's tracked issue under the member who recorded the pull request.
pub struct FileTrackerLabel {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hot_rules: Arc<HotRuleRegistry>,
}

impl FileTrackerLabel {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hot_rules: deps.hot_rules.clone(),
        }
    }

    /// Files an additive write or answers the same filing again.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration or when the caller has no recorded association
    /// to the pull request on this item. Refuses an unrelated issue, an abbreviated checked commit,
    /// conflicting replay, and a project with tracking disabled.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: TrackerLabelInput,
    ) -> Result<FiledLabel, AppError> {
        actor.require_person()?;
        if !matches!(input.label.checked_sha.as_str().len(), 40 | 64) {
            return Err(TrackerRefused::LabelProof.into());
        }
        let project = actor.project;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let settings = work.project_settings(&self.hot_rules).await?;
        let tracker = settings.tracker().ok_or(TrackerRefused::Off)?;
        let stored = work
            .item_state(project, input.item)
            .await?
            .ok_or(AppError::NotFound(Missing::Item(input.item)))?;
        let target = &input.label.target;
        if stored.external_ref.as_ref() != Some(&target.repo.issue(target.number))
            || !tracker
                .repos()
                .iter()
                .any(|tracked| tracked.repo == target.repo)
        {
            return Err(TrackerRefused::LabelTarget.into());
        }
        if settings.repo_of_pr(&input.label.pr).is_none()
            || recording_member(&mut work, input.item, &input.label.pr).await? != Some(actor.member)
        {
            return Err(AppError::Forbidden);
        }
        let (action, created) = match queue_issue_label(
            &mut *work,
            project,
            input.item,
            actor.member,
            input.label,
            self.clock.now(),
        )
        .await?
        {
            LabelFiling::Inserted(action) => (action, true),
            LabelFiling::Replayed(action) => (action, false),
            LabelFiling::Conflict => return Err(TrackerRefused::LabelConflict.into()),
        };
        let names = Names::load(&mut work).await?;
        let line = line_of(&mut work, &names, action).await?;
        work.commit_quietly().await?;
        Ok(FiledLabel { line, created })
    }
}

/// The newest event for this pull request establishes who filed it, even after the claim ends.
async fn recording_member(
    work: &mut Work,
    item: ItemId,
    pr: &PrRef,
) -> Result<Option<MemberId>, AppError> {
    let project = work.project_id();
    if let Some(claim) = work.claim(project, item).await?
        && claim.state.records(pr)
    {
        return Ok(Some(claim.member));
    }
    const PAGE: usize = 100;
    let mut before = None;
    loop {
        let events = work.item_events(project, item, before, PAGE).await?;
        if let Some(association) = events
            .iter()
            .find_map(|event| label_association(&event.kind, pr))
        {
            return Ok(match association {
                LabelAssociation::Member(member) => Some(member),
                LabelAssociation::Dropped => None,
            });
        }
        if events.len() < PAGE {
            return Ok(None);
        }
        before = events.last().map(|event| event.id);
    }
}
