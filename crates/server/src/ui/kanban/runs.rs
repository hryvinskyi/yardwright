//! The managed runs in the window of an item.

use serde::Serialize;
use time::OffsetDateTime;

use yw_app::use_cases::NamedRun;
use yw_domain::handle::Handle;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::pipeline::PipelinePlace;
use yw_domain::run::spending::RunSpending;
use yw_domain::run::story::PublishedStory;
use yw_domain::run::{KeptSteps, RunKey, RunReason, RunStanding};

use crate::ui::links::{LinkContext, PersonView, PullRequestView};
use crate::ui::moments::{Moment, moment};

/// What is kept of what a run did, step by step.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum StepsView {
    /// Its machine sent none.
    None,
    /// What it did, or its beginning when it did more than is kept of one run.
    Kept,
    /// It was kept, and is gone: its date passed, or the project moved here without it.
    Removed,
}

impl StepsView {
    fn of(steps: &KeptSteps) -> Self {
        match steps {
            KeptSteps { removed: true, .. } => Self::Removed,
            KeptSteps { through: 0, .. } => Self::None,
            _ => Self::Kept,
        }
    }
}

/// What the change a run published is about, as plain text.
#[derive(Debug, Serialize)]
struct StoryView {
    /// The change in one line; empty when nobody named it.
    title: String,
    /// Why it is made.
    why: Option<String>,
    /// What a person who uses the project gets, one thing each.
    changes: Vec<String>,
    /// The names of the checks that passed, the first ones when there are many.
    checks: Vec<String>,
    /// How many checks passed beyond those named.
    more_checks: u32,
    /// Whether members other than the one who runs the work read it too.
    shared: bool,
    /// The pull request that holds the change.
    pull: PullRequestView,
}

impl StoryView {
    fn of(published: &PublishedStory, links: &LinkContext) -> Self {
        let story = &published.story;
        Self {
            title: story.title().to_owned(),
            why: story.why().map(str::to_owned),
            changes: story.changes().to_vec(),
            checks: story.checks().to_vec(),
            more_checks: story.more_checks(),
            shared: published.shared,
            pull: PullRequestView::of(&published.pull, None, None, links),
        }
    }
}

/// A run in the window of an item.
#[derive(Debug, Serialize)]
pub(super) struct RunView {
    /// Its key.
    run: RunKey,
    /// Who runs it.
    holder: PersonView,
    /// Whether that is the viewer.
    mine: bool,
    /// Where it stands.
    #[serde(flatten)]
    standing: RunStanding,
    /// The step of its pipeline it stands on; `None` when it follows the usual order.
    pipeline: Option<PipelinePlace>,
    /// Why it stopped or waits; only its own member is told.
    reason: Option<RunReason>,
    /// The machine it works on; only its own member is told.
    machine: Option<RunMachine>,
    /// What it took so far; only its own member is told.
    spending: Option<RunSpending>,
    /// The story of the change it published; only its own member is told one that is not shared.
    story: Option<StoryView>,
    /// When it was first reported.
    started_at: Moment,
    /// When it was over; `None` while it goes on.
    ended_at: Option<Moment>,
    /// What is kept of what it did; only its own member is told.
    steps: Option<StepsView>,
}

/// The `runs`, as `viewer` sees them at `now`, with the links of `links`.
pub(super) fn shown(
    runs: &[NamedRun],
    viewer: &Handle,
    links: &LinkContext,
    now: OffsetDateTime,
) -> Vec<RunView> {
    runs.iter()
        .map(|named| RunView {
            run: named.run.run.clone(),
            holder: PersonView::of(&named.holder),
            mine: named.holder == *viewer,
            standing: named.run.report.standing,
            pipeline: named.run.report.pipeline.clone(),
            reason: named.run.report.reason.clone(),
            machine: named.run.report.machine.clone(),
            spending: named.run.report.spending,
            story: (named.run.report.story.as_ref()).map(|story| StoryView::of(story, links)),
            started_at: moment(named.run.started_at, now),
            ended_at: named.run.ended_at.map(|at| moment(at, now)),
            steps: (named.holder == *viewer).then(|| StepsView::of(&named.run.steps)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_that_were_kept_and_are_gone_are_told_from_steps_never_sent() {
        for (through, removed, said) in
            [(0, false, "none"), (3, false, "kept"), (3, true, "removed")]
        {
            let steps = KeptSteps {
                through,
                weight: 0,
                full: false,
                removed,
            };
            let told = serde_json::to_value(StepsView::of(&steps)).unwrap();
            assert_eq!(told, said, "{steps:?}");
        }
    }
}
