//! What `yw run pipelines show` and `yw run pipelines try` print: one pipeline and every way through it, and
//! the way that a run would go.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use serde::Serialize;
use yw_domain::paths::RelPath;
use yw_domain::run::pipeline::{PipelineName, StepOutcome};
use yw_run::{
    Because, Does, EndsWith, Expect, Foreseen, Judges, Passage, Pipeline, PipelineStep,
    StepCommand, Supposed, WayThrough,
};
use yw_secret::model::{shown, shown_line};

use super::super::work::checkout_here;
use super::Descriptions;
use super::listing::ListedStep;
use crate::context::Context;
use crate::failure::{Failure, sentence};

/// `yw run pipelines show` as fields.
#[derive(Serialize)]
struct Shown {
    name: PipelineName,
    title: String,
    /// The file that describes it; none for one of yw's own.
    file: Option<PathBuf>,
    steps: Vec<ShownStep>,
    ways: Vec<ShownWay>,
}

#[derive(Serialize)]
struct ShownStep {
    #[serde(flatten)]
    listed: ListedStep,
    /// What the agent is told to do in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<String>,
    /// The commands of its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    run: Vec<StepCommand>,
    /// How each of them has to end.
    #[serde(skip_serializing_if = "Option::is_none")]
    expect: Option<Expect>,
}

#[derive(Serialize)]
struct ShownWay {
    /// What leads along it.
    outcomes: BTreeMap<PipelineName, StepOutcome>,
    steps: Vec<PipelineName>,
    ends: &'static str,
}

/// `yw run pipelines try` as fields.
#[derive(Serialize)]
struct Tried {
    name: PipelineName,
    steps: Vec<TriedStep>,
    /// What the run has come to at its end; none while nobody can tell.
    ends: Option<&'static str>,
}

#[derive(Serialize)]
struct TriedStep {
    name: PipelineName,
    does: &'static str,
    taken: IsTaken,
    /// Why it does not, or what has to be supposed first.
    why: Option<String>,
    /// Whether the run waits for its person there.
    waits: bool,
}

/// Whether a run takes a step.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum IsTaken {
    Yes,
    No,
    NotKnown,
}

const fn end_in_words(ends: EndsWith) -> &'static str {
    match ends {
        EndsWith::PullRequest => "a pull request",
        EndsWith::Answer => "its answer, and no pull request",
    }
}

impl ShownStep {
    fn of(step: &PipelineStep) -> Self {
        let (run, expect) = match &step.does {
            Does::Checks(Judges::Own {
                commands, expect, ..
            }) => (commands.clone(), Some(*expect)),
            Does::Checks(Judges::Required)
            | Does::Work { .. }
            | Does::Answer { .. }
            | Does::Approval
            | Does::Decision { .. }
            | Does::Review => (Vec::new(), None),
        };
        Self {
            listed: ListedStep::of(step),
            instructions: step.instructions().map(ToOwned::to_owned),
            run,
            expect,
        }
    }

    fn write(&self, number: usize, out: &mut String) {
        let _ = writeln!(out, "  {number}. {}", self.listed.words());
        if let Some(question) = &self.listed.question {
            let _ = writeln!(out, "     asks you: {}", shown(question));
        }
        let told = self.instructions.iter();
        for line in told.flat_map(|told| told.split_terminator('\n')) {
            let _ = writeln!(out, "     {}", shown_line(line));
        }
        if !self.listed.outcomes.is_empty() {
            let outcomes = self.listed.outcomes.iter().map(StepOutcome::as_str);
            let outcomes = outcomes.collect::<Vec<_>>().join(" or ");
            let _ = writeln!(out, "     comes to {outcomes}");
        }
        let has_to = match self.expect {
            Some(Expect::Fail) => "has to fail",
            Some(Expect::Pass) | None => "has to pass",
        };
        for StepCommand { name, command, on } in &self.run {
            let on = on
                .as_ref()
                .map_or_else(String::new, |on| format!(" on {on}"));
            let _ = writeln!(out, "     {} {has_to}{on}: {}", shown(name), shown(command));
        }
    }
}

impl ShownWay {
    fn of(way: &WayThrough<'_>) -> (Self, EndsWith) {
        let outcomes = way.outcomes.iter();
        let shown = Self {
            outcomes: outcomes
                .map(|(step, outcome)| ((*step).clone(), (*outcome).clone()))
                .collect(),
            steps: way.steps.iter().map(|step| step.name.clone()).collect(),
            ends: way.ends.as_str(),
        };
        (shown, way.ends)
    }

    fn words(&self, ends: EndsWith) -> String {
        let led = self.outcomes.iter();
        let led: Vec<_> = led
            .map(|(step, outcome)| format!("{step} is {outcome}"))
            .collect();
        let steps: Vec<_> = self.steps.iter().map(PipelineName::as_str).collect();
        let when = if led.is_empty() {
            "always".to_owned()
        } else {
            format!("when {}", led.join(" and "))
        };
        format!(
            "{when}: {}; ends with {}",
            steps.join(", "),
            end_in_words(ends)
        )
    }
}

impl Shown {
    fn of(pipeline: &Pipeline, file: Option<PathBuf>) -> (Self, String) {
        let steps: Vec<_> = pipeline.steps().iter().map(ShownStep::of).collect();
        let mut text = format!("{}: {}\n", pipeline.name(), shown(pipeline.title()));
        let _ = match &file {
            Some(file) => writeln!(text, "From {}", file.display()),
            None => writeln!(text, "It comes with yw."),
        };
        text.push_str("Steps\n");
        for (step, number) in steps.iter().zip(1..) {
            step.write(number, &mut text);
        }
        text.push_str("Ways of a run\n");
        let mut ways = Vec::new();
        for (way, ends) in pipeline.ways().iter().map(ShownWay::of) {
            let _ = writeln!(text, "  {}", way.words(ends));
            ways.push(way);
        }
        let shown = Self {
            name: pipeline.name().clone(),
            title: pipeline.title().to_owned(),
            file,
            steps,
            ways,
        };
        (shown, text)
    }
}

impl TriedStep {
    /// The `step` among those of `foreseen`, where the steps are supposed to come to these `outcomes`.
    fn of(
        step: &PipelineStep,
        passage: Passage<'_>,
        foreseen: &Foreseen<'_>,
        outcomes: &Outcomes,
    ) -> Self {
        // It comes to nothing then, whatever was supposed of it.
        let is_left_out = |named: &PipelineName| {
            foreseen.steps.iter().any(|(other, passage)| {
                other.name == *named && matches!(passage, Passage::LeftOut(_))
            })
        };
        let (taken, why) = match passage {
            Passage::Taken => (IsTaken::Yes, None),
            Passage::LeftOut(because) => (IsTaken::No, Some(because)),
            Passage::NotKnown(because) => (IsTaken::NotKnown, Some(because)),
        };
        let why = why.map(|because| match (because, taken) {
            (Because::Files, IsTaken::NotKnown) => {
                "say which files the work changes with --changed".to_owned()
            }
            (Because::Files, IsTaken::Yes | IsTaken::No) => "none of its files changed".to_owned(),
            (Because::Step(named), _) if is_left_out(named) => format!("{named} is left out"),
            (Because::Step(named), _) => match (outcomes.get(named), taken) {
                (Some(_), IsTaken::NotKnown) => format!("so is {named}"),
                (Some(outcome), IsTaken::Yes | IsTaken::No) => format!("{named} is {outcome}"),
                (None, IsTaken::NotKnown) => {
                    format!("say what {named} comes to with --outcome")
                }
                (None, IsTaken::Yes | IsTaken::No) => format!("{named} is left out"),
            },
        });
        Self {
            name: step.name.clone(),
            does: step.does.kind(),
            taken,
            why,
            waits: step.does.waits_for_its_person(),
        }
    }

    fn write(&self, out: &mut String) {
        let taken = match self.taken {
            IsTaken::Yes if self.waits => "taken, and waits for you",
            IsTaken::Yes => "taken",
            IsTaken::No => "left out",
            IsTaken::NotKnown => "not known",
        };
        let why = self.why.as_ref();
        let why = why.map_or_else(String::new, |why| format!(": {why}"));
        let _ = writeln!(out, "  {} ({}) {taken}{why}", self.name, self.does);
    }
}

/// What the steps of a run are supposed to come to.
type Outcomes = BTreeMap<PipelineName, StepOutcome>;

impl Tried {
    fn of(pipeline: &Pipeline, foreseen: &Foreseen<'_>, outcomes: &Outcomes) -> Self {
        let steps = foreseen.steps.iter();
        Self {
            name: pipeline.name().clone(),
            steps: steps
                .map(|(step, passage)| TriedStep::of(step, *passage, foreseen, outcomes))
                .collect(),
            ends: foreseen.ends.map(EndsWith::as_str),
        }
    }

    fn text(&self, ends: Option<EndsWith>) -> String {
        let mut text = format!("A run that follows {}\n", self.name);
        for step in &self.steps {
            step.write(&mut text);
        }
        let _ = match ends {
            Some(ends) => writeln!(text, "It ends with {}.", end_in_words(ends)),
            None => writeln!(text, "What it ends with is not known yet."),
        };
        text
    }
}

/// Runs `yw run pipelines show`, which asks neither the server nor the forge.
///
/// # Errors
/// A [`Failure`] outside a checkout, and when there is no such pipeline that a run can follow.
pub(in crate::commands::run) fn show(name: &PipelineName, ctx: &Context) -> Result<(), Failure> {
    let (dirs, _) = checkout_here(ctx)?;
    let descriptions = Descriptions::of(&dirs);
    let pipeline = descriptions.named(name)?;
    let (shown, text) = Shown::of(&pipeline, descriptions.file_behind(name));
    ctx.printer.show(&shown, || text);
    Ok(())
}

/// Runs `yw run pipelines try`, which begins no run and asks neither the server nor the forge.
///
/// # Errors
/// A [`Failure`] outside a checkout, when there is no such pipeline that a run can follow, and when its steps
/// cannot come to those `outcomes`.
pub(in crate::commands::run) fn foresee(
    name: &PipelineName,
    outcomes: Vec<(PipelineName, StepOutcome)>,
    changed: Vec<RelPath>,
    ctx: &Context,
) -> Result<(), Failure> {
    let (dirs, _) = checkout_here(ctx)?;
    let pipeline = Descriptions::of(&dirs).named(name)?;
    let refused = |why: &str| Failure::config("unknown_step_outcome", sentence(why));
    let mut supposed = Supposed {
        changed: (!changed.is_empty()).then(|| changed.iter().map(ToString::to_string).collect()),
        ..Supposed::default()
    };
    for (step, outcome) in outcomes {
        if supposed.outcomes.contains_key(&step) {
            return Err(refused(&format!(
                "step '{step}' comes to one outcome, and two were given"
            )));
        }
        supposed.outcomes.insert(step, outcome);
    }
    let foreseen = pipeline
        .foreseen(&supposed)
        .map_err(|error| refused(&error.to_string()))?;
    let tried = Tried::of(&pipeline, &foreseen, &supposed.outcomes);
    ctx.printer.show(&tried, || tried.text(foreseen.ends));
    Ok(())
}

#[cfg(test)]
#[path = "looking_tests.rs"]
mod tests;
