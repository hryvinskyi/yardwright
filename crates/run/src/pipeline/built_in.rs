//! The pipelines that every machine has without a file.

use std::sync::LazyLock;

use yw_domain::run::pipeline::PipelineName;

use super::{Does, Judges, Pipeline, PipelineStep};

static USUAL: LazyLock<Pipeline> = LazyLock::new(|| Pipeline {
    name: PipelineName::feature(),
    title: "Work, the required checks and a review".to_owned(),
    steps: vec![
        PipelineStep::new(PipelineName::work(), Does::Work { instructions: None }),
        PipelineStep::new(PipelineName::checks(), Does::Checks(Judges::Required)),
        PipelineStep::new(PipelineName::review(), Does::Review),
    ],
});

static PLAN_FIRST: LazyLock<Pipeline> = LazyLock::new(|| {
    let plan = "Say how you will do the item: which files change and which do not, how you will know \
                that it works, and what could go wrong. Name what you are not sure of.";
    let build = "Do the item as the approved plan says. Where the plan turns out wrong, do what the \
                 item needs and say what you changed and why.";
    Pipeline {
        name: PipelineName::plan_first(),
        title: "A plan you approve first".to_owned(),
        steps: vec![
            PipelineStep::new(
                PipelineName::plan(),
                Does::Answer {
                    instructions: plan.to_owned(),
                    outcomes: Vec::new(),
                },
            ),
            PipelineStep::new(PipelineName::agreed(), Does::Approval),
            PipelineStep::new(
                PipelineName::build(),
                Does::Work {
                    instructions: Some(build.to_owned()),
                },
            ),
            PipelineStep::new(PipelineName::checks(), Does::Checks(Judges::Required)),
            PipelineStep::new(PipelineName::review(), Does::Review),
        ],
    }
});

impl Pipeline {
    /// The order every run follows when no other is chosen.
    pub fn feature() -> &'static Self {
        &USUAL
    }

    /// The order in which a person approves a plan before the agent changes a file.
    pub fn plan_first() -> &'static Self {
        &PLAN_FIRST
    }

    /// Those that hold only until the owner of a machine describes one of the same name. The usual one
    /// is not among them: no description has its name.
    pub fn replaceable() -> impl Iterator<Item = &'static Self> {
        [Self::plan_first()].into_iter()
    }
}
