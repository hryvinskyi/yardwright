//! What a machine names to whoever starts a run elsewhere.

use std::collections::{BTreeMap, BTreeSet};

use yw_client::git_dirs::GitDirs;
use yw_domain::run::pipeline::{MachinePipelines, PipelineChoice, PipelineName, PipelineTitle};
use yw_run::Pipeline;
use yw_run_local::Pipelines;

use super::Descriptions;

/// The pipelines a machine names to its member, who chooses among them when a run is started
/// elsewhere, as their descriptions read now.
pub(in crate::commands::run) struct Offer {
    /// Those of yw's own and those described here, [`MachinePipelines::MAX`] at most. Why one is unfit is
    /// not kept: the reason may repeat its description, and what is named here leaves the machine.
    pub(in crate::commands::run) named: BTreeMap<PipelineName, PipelineChoice>,
    /// Those there was no place for, in the order they would have been named.
    pub(in crate::commands::run) left_out: Vec<PipelineName>,
    /// Whether a run can follow one of those named without a review. One with a review it always can:
    /// the usual one has it.
    pub(in crate::commands::run) has_unreviewed: bool,
    /// Those of the named that a run can follow and that change no code: nothing is judged there, and no
    /// pull request is opened.
    pub(in crate::commands::run) answering: BTreeSet<PipelineName>,
}

impl Offer {
    /// The offer of the repository, whose run settings lead to `led`: those are named right after yw's
    /// own.
    pub(in crate::commands::run) fn of(dirs: &GitDirs, led: &Pipelines) -> Self {
        Self::by(&Descriptions::of(dirs), led)
    }

    pub(super) fn by(descriptions: &Descriptions, led: &Pipelines) -> Self {
        let mut others = descriptions.names();
        let labelled = led.labelled().iter().map(|row| row.pipeline.clone());
        let led = labelled.chain([led.by_labels(&[])]);
        let built_in = Pipeline::replaceable().map(|built_in| built_in.name().clone());
        let mut order = vec![Pipeline::feature().name().clone()];
        order.extend(built_in.chain(led).filter(|name| others.remove(name)));
        order.extend(others);
        let left_out = order.split_off(order.len().min(MachinePipelines::MAX));
        let (mut has_unreviewed, mut answering) = (false, BTreeSet::new());
        let named = order.into_iter().map(|name| {
            let fit = descriptions.pipeline(&name);
            let choice = fit.map_or(PipelineChoice::Unfit, |pipeline| {
                has_unreviewed |= pipeline.may_go_unreviewed();
                if !pipeline.has_work() {
                    answering.insert(name.clone());
                }
                PipelineChoice::Fit(PipelineTitle::shown(&name, pipeline.title()))
            });
            (name, choice)
        });
        Self {
            named: named.collect(),
            left_out,
            has_unreviewed,
            answering,
        }
    }
}
