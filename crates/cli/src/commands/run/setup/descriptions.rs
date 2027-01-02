//! The descriptions of pipelines, as they are told to the person who has the code of this machine's terminal
//! and as they are changed for them. A run goes on by the pipeline it began with, so no run is in the way of a
//! change.

use std::fmt::Display;

use time::OffsetDateTime;

use yw_domain::item::SendingKey;
use yw_domain::run::machine_pipelines::{
    ChangedPlace, ComparedLine, DescriptionDigest, DescriptionDraft, DescriptionRefusal,
    DescriptionVersion, LineFate, ListedPipeline, ListedPipelines, LookedAtDraft, PassageBecause,
    PipelinePlan, PipelineWay, PipelinesAnswer, PipelinesClosed, PipelinesWant, ReadDescription,
    ShownPipeline, StepPassage, SupposedOfRun, TriedStep, TriedWay, WayEnd,
};
use yw_domain::run::pipeline::PipelineName;
use yw_run::{Because, EndsWith, Foreseen, Passage, Pipeline, Supposed, WayThrough};
use yw_run_local::{
    described_step, description_digest, drafted_text, read_pipeline, text_of_pipeline,
};
use yw_text_history::{Fate, compared};

use super::super::pipelines::{Descriptions, Unfit, Version, is_link};
use super::Setups;
use super::changing::{Told, Unchanged, Unwritten, not_written};
use super::made::Made;
use crate::commands::kept::private_dir;

/// How many lines that stay are told before and after one that does not.
const AROUND: usize = 3;

impl From<PipelinesClosed> for Unchanged<PipelinesAnswer> {
    fn from(closed: PipelinesClosed) -> Self {
        Self::Told(PipelinesAnswer::Closed(closed).into())
    }
}

impl From<DescriptionRefusal> for Unchanged<PipelinesAnswer> {
    fn from(refusal: DescriptionRefusal) -> Self {
        Self::Told(PipelinesAnswer::Refused(refusal).into())
    }
}

impl From<Unwritten> for Unchanged<PipelinesAnswer> {
    fn from(unwritten: Unwritten) -> Self {
        match unwritten {
            Unwritten::Linked => DescriptionRefusal::Linked.into(),
            Unwritten::Failed(why) => Self::NotWritten(why),
        }
    }
}

impl Setups {
    /// What is wanted of the descriptions: to be told them, to see what a draft would be, or to have one
    /// say something else from now on.
    pub(in super::super) fn pipelines(&self, want: PipelinesWant) -> Told<PipelinesAnswer> {
        let descriptions = Descriptions::of(&self.dirs);
        let answer = match want {
            PipelinesWant::Read { name: None, .. } => self.listed(&descriptions),
            PipelinesWant::Read {
                name: Some(name),
                version,
                ..
            } => self
                .shown_pipeline(&descriptions, &name, version)
                .map(|shown| PipelinesAnswer::Stands(Box::new(shown))),
            PipelinesWant::Look {
                name,
                draft,
                supposed,
            } => looked_at(&descriptions, &name, &draft, supposed)
                .map(|looked| PipelinesAnswer::Looked(Box::new(looked))),
            PipelinesWant::Change {
                key,
                name,
                seen,
                wanted,
            } => {
                let changed =
                    self.changed_description(&descriptions, &key, &name, seen.as_ref(), &wanted);
                return changed.unwrap_or_else(|unchanged| {
                    let not_written = PipelinesAnswer::Refused(DescriptionRefusal::NotWritten);
                    unchanged.told(&format!("The pipeline {name}"), not_written)
                });
            }
        };
        answer.unwrap_or_else(PipelinesAnswer::Closed).into()
    }

    fn listed(&self, descriptions: &Descriptions) -> Result<PipelinesAnswer, PipelinesClosed> {
        let others = descriptions.names_read().map_err(unusable)?;
        let usual = Pipeline::feature().name().clone();
        let pipelines = [usual].into_iter().chain(others).map(|name| {
            let found = descriptions.found(&name);
            let (title, unfit) = match &found {
                Ok((pipeline, _)) => (Some(pipeline.title().to_owned()), None),
                Err(unfit) => (None, Some(unfit.to_string())),
            };
            ListedPipeline {
                has_file: !matches!(found, Ok((_, None))),
                can_change: can_change(&name),
                name,
                title,
                unfit,
            }
        });
        Ok(PipelinesAnswer::Listed(ListedPipelines {
            pipelines: pipelines.collect(),
            made: Made::beside(&self.settings).into_keys(),
        }))
    }

    /// The description of `name` as it is, or as its `version` was.
    fn shown_pipeline(
        &self,
        descriptions: &Descriptions,
        name: &PipelineName,
        version: Option<u32>,
    ) -> Result<ShownPipeline, PipelinesClosed> {
        let now = now(descriptions, name)?;
        let versions = descriptions.versions(name).all().map_err(unusable)?;
        let digest = now.as_ref().and_then(|now| now.digest.clone());
        let text = match version {
            None => now.map_or_else(String::new, |now| now.text),
            Some(number) => {
                let mut versions = versions.iter();
                let version = versions.find(|version| version.number == number);
                version.ok_or(PipelinesClosed::NotThere)?.text.clone()
            }
        };
        let reads = read_as(name, &text).map_or_else(ReadDescription::Unfit, |pipeline| {
            ReadDescription::Fits(Box::new(plan_of(&pipeline)))
        });
        Ok(ShownPipeline {
            name: name.clone(),
            text,
            reads,
            digest,
            can_change: can_change(name),
            version,
            versions: versions.iter().map(listed_version).collect(),
            made: Made::beside(&self.settings).into_keys(),
        })
    }

    fn changed_description(
        &self,
        descriptions: &Descriptions,
        key: &SendingKey,
        name: &PipelineName,
        seen: Option<&DescriptionDigest>,
        wanted: &DescriptionDraft,
    ) -> Result<Told<PipelinesAnswer>, Unchanged<PipelinesAnswer>> {
        let _turn = self.turn_at_the_pool()?;
        let stands = || {
            let shown = self.shown_pipeline(descriptions, name, None)?;
            Ok::<_, Unchanged<_>>(PipelinesAnswer::Stands(Box::new(shown)))
        };
        let made = Made::beside(&self.settings);
        if made.has(key) {
            return Ok(stands()?.into());
        }
        let before = match descriptions.text_of(name) {
            Ok(text) => Some(text),
            Err(Unfit::Missing(_)) => None,
            Err(Unfit::Linked) => return Err(DescriptionRefusal::Linked.into()),
            Err(unfit) => return Err(not_written(unfit)),
        };
        let digest = before.as_deref().map(description_digest).transpose();
        let digest = digest.map_err(not_written)?;
        if digest.as_ref() != seen {
            let shown = self.shown_pipeline(descriptions, name, None)?;
            return Err(DescriptionRefusal::Changed(Box::new(shown)).into());
        }
        let unfit = |why: String| Unchanged::from(DescriptionRefusal::Unfit(why));
        let text = drafted_text(name, wanted).map_err(|error| unfit(error.to_string()))?;
        read(name, &text).map_err(unfit)?;
        if before.as_ref() == Some(&text) {
            return Ok(stands()?.into());
        }
        let directory = descriptions.directory();
        if is_link(directory) {
            return Err(DescriptionRefusal::Linked.into());
        }
        private_dir(directory).map_err(not_written)?;
        let versions = descriptions.versions(name);
        let now = OffsetDateTime::now_utc();
        // What is written over can be had back.
        if let Some(before) = &before {
            versions.keep(before, now).map_err(not_written)?;
        }
        let path = descriptions.path_of(name);
        self.put(vec![(&path, text.clone())], &made.and(key))?;
        if let Err(error) = versions.keep(&text, now) {
            tracing::debug!(%error, %name, "the version of a pipeline could not be kept");
        }
        let done = if before.is_some() { "changed" } else { "made" };
        Ok(Told {
            answer: stands()?,
            news: Some(format!(
                "The pipeline {name} was {done} from the browser. Every run that follows it and starts from now on works so, from this terminal too."
            )),
        })
    }
}

/// The text by which a pipeline is described now.
struct Now {
    text: String,
    /// What tells whether the file says it still; none where the text is made of one of yw's own pipelines.
    digest: Option<DescriptionDigest>,
}

/// The text of `name` as it is now; `None` when there is no such pipeline.
fn now(descriptions: &Descriptions, name: &PipelineName) -> Result<Option<Now>, PipelinesClosed> {
    let built_in = || {
        let pipeline = descriptions.found(name).ok()?.0;
        let text = text_of_pipeline(&pipeline).ok()?;
        Some(Now { text, digest: None })
    };
    if !can_change(name) {
        return Ok(built_in());
    }
    match descriptions.text_of(name) {
        Ok(text) => {
            let digest = Some(description_digest(&text).map_err(unusable)?);
            Ok(Some(Now { text, digest }))
        }
        Err(Unfit::Missing(_)) => Ok(built_in()),
        Err(unfit) => Err(unusable(unfit)),
    }
}

fn looked_at(
    descriptions: &Descriptions,
    name: &PipelineName,
    draft: &DescriptionDraft,
    supposed: SupposedOfRun,
) -> Result<LookedAtDraft, PipelinesClosed> {
    let before = now(descriptions, name)?.map_or_else(String::new, |now| now.text);
    let drafted = if can_change(name) {
        drafted_text(name, draft)
    } else {
        Ok(before.clone())
    };
    let (text, pipeline) = match drafted {
        Ok(text) => {
            let pipeline = read_as(name, &text);
            (text, pipeline)
        }
        Err(error) => {
            let of = match draft {
                DescriptionDraft::Text(text) | DescriptionDraft::Steps { of: text, .. } => text,
            };
            (of.clone(), Err(error.to_string()))
        }
    };
    let changes = changed_places(&before, &text);
    let (reads, tried) = match pipeline {
        Ok(pipeline) => {
            let plan = Box::new(plan_of(&pipeline));
            (ReadDescription::Fits(plan), tried(&pipeline, supposed))
        }
        Err(why) => (ReadDescription::Unfit(why), None),
    };
    Ok(LookedAtDraft {
        text,
        reads,
        tried,
        changes,
    })
}

/// Whether a file here can describe the pipeline `name`.
fn can_change(name: &PipelineName) -> bool {
    name != Pipeline::feature().name()
}

/// The pipeline `name` as `text` describes it. The usual one is what it is, whatever a text says.
fn read_as(name: &PipelineName, text: &str) -> Result<Pipeline, String> {
    if can_change(name) {
        read(name, text)
    } else {
        Ok(Pipeline::feature().clone())
    }
}

fn read(name: &PipelineName, text: &str) -> Result<Pipeline, String> {
    read_pipeline(name.clone(), text).map_err(|error| error.to_string())
}

/// That the descriptions cannot be told, `why` being for this machine's own log.
fn unusable(why: impl Display) -> PipelinesClosed {
    tracing::debug!(%why, "the descriptions of pipelines could not be read");
    PipelinesClosed::Unusable
}

const fn listed_version(version: &Version) -> DescriptionVersion {
    DescriptionVersion {
        number: version.number,
        since: version.since,
    }
}

fn plan_of(pipeline: &Pipeline) -> PipelinePlan {
    PipelinePlan {
        title: pipeline.title().to_owned(),
        steps: pipeline.steps().iter().map(described_step).collect(),
        ways: pipeline.ways().iter().map(way_of).collect(),
    }
}

fn way_of(way: &WayThrough<'_>) -> PipelineWay {
    let outcomes = way.outcomes.iter();
    PipelineWay {
        outcomes: outcomes
            .map(|(step, outcome)| ((*step).clone(), (*outcome).clone()))
            .collect(),
        steps: way.steps.iter().map(|step| step.name.clone()).collect(),
        ends: end_of(way.ends),
    }
}

const fn end_of(ends: EndsWith) -> WayEnd {
    match ends {
        EndsWith::PullRequest => WayEnd::PullRequest,
        EndsWith::Answer => WayEnd::Answer,
    }
}

/// The way of a run that follows `pipeline`. What is supposed of a step that the draft no longer has, or that
/// comes to something else by it, is left out.
fn tried(pipeline: &Pipeline, supposed: SupposedOfRun) -> Option<TriedWay> {
    let mut outcomes = supposed.outcomes;
    outcomes.retain(|named, outcome| {
        let mut steps = pipeline.steps().iter();
        steps.any(|step| step.name == *named && step.outcomes().contains(outcome))
    });
    let supposed = Supposed {
        outcomes,
        changed: supposed.changed,
    };
    let Foreseen { steps, ends } = pipeline.foreseen(&supposed).ok()?;
    let steps = steps.into_iter().map(|(step, passage)| {
        let (passage, because) = match passage {
            Passage::Taken => (StepPassage::Taken, None),
            Passage::LeftOut(because) => (StepPassage::LeftOut, Some(because)),
            Passage::NotKnown(because) => (StepPassage::NotKnown, Some(because)),
        };
        TriedStep {
            name: step.name.clone(),
            passage,
            because: because.map(|because| match because {
                Because::Step(named) => PassageBecause::Step(named.clone()),
                Because::Files => PassageBecause::Files,
            }),
        }
    });
    Some(TriedWay {
        steps: steps.collect(),
        ends: ends.map(end_of),
    })
}

fn changed_places(before: &str, after: &str) -> Vec<ChangedPlace> {
    let places = compared(before, after, AROUND).into_iter();
    let places = places.map(|place| ChangedPlace {
        from_line: place.earlier,
        to_line: place.later,
        lines: place
            .lines
            .into_iter()
            .map(|(fate, line)| ComparedLine {
                fate: match fate {
                    Fate::Kept => LineFate::Kept,
                    Fate::Removed => LineFate::Removed,
                    Fate::Added => LineFate::Added,
                },
                text: line.to_owned(),
            })
            .collect(),
    });
    places.collect()
}

#[cfg(test)]
#[path = "descriptions_tests.rs"]
mod tests;
