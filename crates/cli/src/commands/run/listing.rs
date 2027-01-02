//! What `yw run pipelines` prints: the pipelines of a checkout with their steps, and where the run
//! settings lead.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::iter;
use std::path::PathBuf;

use serde::Serialize;
use yw_client::git_dirs::GitDirs;
use yw_domain::run::pipeline::{PipelineName, StepOutcome};
use yw_run::{Condition, Does, Pipeline, PipelineStep};
use yw_secret::model::shown;

use super::super::settings::{pipelines, run_file};
use super::super::work::checkout_here;
use super::{Descriptions, Row, Rows, Unfit, name_in};
use crate::context::Context;
use crate::failure::Failure;

/// `yw run pipelines` as fields.
#[derive(Serialize)]
struct Listing {
    /// Where the files are.
    directory: PathBuf,
    pipelines: Vec<Listed>,
    /// Where the run settings lead, the first row that fits an item counting.
    rows: Vec<ListedRow>,
    /// Why nobody can tell where they lead.
    unusable_settings: Option<String>,
}

/// A pipeline of yw's own, or what lies in the directory.
#[derive(Serialize)]
struct Listed {
    name: Option<PipelineName>,
    file: Option<String>,
    title: Option<String>,
    steps: Vec<ListedStep>,
    unfit: Option<String>,
}

#[derive(Serialize)]
pub(super) struct ListedStep {
    name: PipelineName,
    does: &'static str,
    /// What it asks its person to decide.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) question: Option<String>,
    /// What its answer can come to, or that decision.
    #[serde(skip_serializing_if = "<[StepOutcome]>::is_empty")]
    pub(super) outcomes: Vec<StepOutcome>,
    /// What the steps before it have to come to for it to be taken.
    #[serde(skip_serializing_if = "Condition::is_empty")]
    when: Condition,
    /// The files that its commands are for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    when_changed: Vec<String>,
    /// How many times it may refuse the work.
    #[serde(skip_serializing_if = "Option::is_none")]
    attempts: Option<u32>,
    /// Whether it judges the work at the same time as the step before it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    beside: bool,
}

impl ListedStep {
    pub(super) fn of(step: &PipelineStep) -> Self {
        Self {
            name: step.name.clone(),
            does: step.does.kind(),
            question: match &step.does {
                Does::Decision { question, .. } => Some(question.clone()),
                Does::Work { .. }
                | Does::Answer { .. }
                | Does::Approval
                | Does::Checks(_)
                | Does::Review => None,
            },
            outcomes: step.outcomes().to_vec(),
            when: step.when.clone(),
            when_changed: step
                .when_changed()
                .iter()
                .map(ToString::to_string)
                .collect(),
            attempts: step.attempts,
            beside: step.beside,
        }
    }

    /// The step in words: its name, what happens in it, and when a run takes it.
    pub(super) fn words(&self) -> String {
        let mut words = if self.name.as_str() == self.does {
            self.does.to_owned()
        } else {
            format!("{} ({})", self.name, self.does)
        };
        if self.beside {
            words.push_str(" at the same time");
        }
        for (step, outcomes) in self.when.all() {
            let outcomes: Vec<_> = outcomes.iter().map(StepOutcome::as_str).collect();
            let _ = write!(words, " when {step} is {}", outcomes.join(" or "));
        }
        if !self.when_changed.is_empty() {
            let _ = write!(words, " for {}", shown(&self.when_changed.join(" and ")));
        }
        if let Some(attempts) = self.attempts {
            let times = if attempts == 1 { "time" } else { "times" };
            let _ = write!(words, " at most {attempts} {times}");
        }
        words
    }
}

#[derive(Serialize)]
struct ListedRow {
    label: Option<String>,
    pipeline: PipelineName,
    unfit: Option<String>,
}

impl Listed {
    fn fit(pipeline: &Pipeline, file: Option<String>) -> Self {
        let steps = pipeline.steps().iter().map(ListedStep::of);
        Self {
            name: Some(pipeline.name().clone()),
            file,
            title: Some(pipeline.title().to_owned()),
            steps: steps.collect(),
            unfit: None,
        }
    }

    fn of(file: String, found: Result<Pipeline, Unfit>) -> Self {
        match found {
            Ok(pipeline) => Self::fit(&pipeline, Some(file)),
            Err(unfit) => Self {
                name: name_in(&file),
                file: Some(file),
                title: None,
                steps: Vec::new(),
                unfit: Some(unfit.to_string()),
            },
        }
    }

    fn write(&self, out: &mut String) {
        if let (Some(file), Some(unfit)) = (&self.file, &self.unfit) {
            let _ = writeln!(out, "  {file} cannot be used: {unfit}");
        }
        if let (Some(name), Some(title)) = (&self.name, &self.title) {
            let steps = self.steps.iter().map(ListedStep::words);
            let steps = steps.collect::<Vec<_>>().join(", ");
            let _ = writeln!(out, "  {name}: {}\n    {steps}", shown(title));
        }
    }
}

impl From<Row> for ListedRow {
    fn from(row: Row) -> Self {
        Self {
            label: row.label,
            pipeline: row.name,
            unfit: row.found.err().map(|unfit| unfit.to_string()),
        }
    }
}

impl ListedRow {
    /// Writes the row down as a line; `rest` names the items that no label leads elsewhere.
    fn write(&self, rest: &str, out: &mut String) {
        let items = self.label.as_ref().map_or_else(
            || rest.to_owned(),
            |label| format!("an item labelled '{label}'"),
        );
        let unfit = self.unfit.as_ref().map_or_else(String::new, |unfit| {
            format!(", which cannot be used: {unfit}")
        });
        let _ = writeln!(out, "  {items}: {}{unfit}", self.pipeline);
    }
}

impl Listing {
    fn of(dirs: &GitDirs) -> Result<Self, Failure> {
        let descriptions = Descriptions::of(dirs);
        let files = descriptions.all().map_err(|error| {
            tracing::debug!(%error, "the pipelines could not be listed");
            Failure::config(
                "unreadable_run_pipelines",
                format!("{} cannot be read.", descriptions.0.display()),
            )
        })?;
        let described: BTreeSet<_> = files.iter().filter_map(|(file, _)| name_in(file)).collect();
        let built_in = iter::once(Pipeline::feature())
            .chain(Pipeline::replaceable().filter(|own| !described.contains(own.name())))
            .map(|own| Listed::fit(own, None));
        let files = files
            .into_iter()
            .map(|(file, found)| Listed::of(file, found));
        let listed = built_in.chain(files).collect();
        let led = run_file(dirs).and_then(|file| pipelines(dirs, &file).cloned());
        let (rows, unusable_settings) = match led {
            Ok(led) => {
                let rows = Rows::of(dirs, &led);
                let rows = rows.labelled.into_iter().chain([rows.otherwise]);
                (rows.map(ListedRow::from).collect(), None)
            }
            Err(failure) => (Vec::new(), Some(failure.message)),
        };
        Ok(Self {
            directory: descriptions.0,
            pipelines: listed,
            rows,
            unusable_settings,
        })
    }

    fn text(&self) -> String {
        let mut out = format!(
            "The pipelines of this checkout, from {}\n",
            self.directory.display()
        );
        for pipeline in &self.pipelines {
            pipeline.write(&mut out);
        }
        match &self.unusable_settings {
            Some(why) => {
                let _ = writeln!(out, "Where the run settings lead is not known. {why}");
            }
            None => {
                out.push_str("Where the run settings lead, the first that fits\n");
                let rest = if self.rows.len() > 1 {
                    "every other item"
                } else {
                    "every item"
                };
                for row in &self.rows {
                    row.write(rest, &mut out);
                }
            }
        }
        out
    }
}

/// Runs `yw run pipelines`, which asks neither the server nor the forge.
///
/// # Errors
/// A [`Failure`] outside a checkout, and when the directory of the descriptions cannot be read.
pub(in crate::commands::run) fn list(ctx: &Context) -> Result<(), Failure> {
    let (dirs, _) = checkout_here(ctx)?;
    let listing = Listing::of(&dirs)?;
    ctx.printer.show(&listing, || listing.text());
    Ok(())
}
