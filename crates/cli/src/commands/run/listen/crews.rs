//! What a machine that listens tells of the agents its runs work with and of the pipelines they can
//! follow, so that whoever starts one elsewhere can choose among them and is not offered any that no
//! run could work with.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use yw_client::git_dirs::GitDirs;
use yw_domain::run::RunReason;
use yw_domain::run::agents::{AgentChoice, MachineAgents, Profiles, Reviewer, RunAgents};
use yw_domain::run::pipeline::{AnswerOnly, MachinePipelines, PipelineName};
use yw_run_local::{Programs, RunFile, RunSettings};

use super::super::agents::{Proven, Unusable, begins_by, isolation};
use super::super::order::SAID_THERE;
use super::super::pipelines::Offer;
use super::super::settings::{NO_SETTINGS, NONE_YET, able_git, needs_merges, pipelines, run_file};
use crate::context::Context;
use crate::failure::Failure;

/// How long the proof that a program can do its part counts: making it starts the program.
const COUNTS: Duration = Duration::from_secs(60);

/// How long it counts that one cannot, which a person puts right with the form open.
const COUNTS_AMISS: Duration = Duration::from_secs(15);

/// What was found of a program, and when.
struct Proof {
    /// Why no run can use it, if none can.
    refused: Option<String>,
    made: Instant,
}

impl Proof {
    fn counts(&self) -> bool {
        let counts = if self.refused.is_none() {
            COUNTS
        } else {
            COUNTS_AMISS
        };
        self.made.elapsed() < counts
    }
}

/// The agents and the pipelines of a checkout's runs, by the run settings and the descriptions as they
/// are at each look.
#[derive(Default)]
pub(super) struct Crews {
    /// Whether the member of the checkout can give it run settings from the browser.
    takes_commands: bool,
    /// By the command of the program.
    proofs: BTreeMap<&'static str, Proof>,
    /// Why the settings could not be used at the last look.
    amiss: Option<String>,
    /// The pipelines the board was not told of at the last look, as there were too many.
    left_out: Vec<PipelineName>,
}

/// What was found at one look.
pub(super) struct Told {
    /// The agents a run started now would work with; none when their names cannot be told.
    pub(super) agents: Option<MachineAgents>,
    /// The pipelines it could follow; none when the settings cannot be used, so that no run starts.
    pub(super) pipelines: Option<MachinePipelines>,
    /// Those of them whose runs open no pull request.
    pub(super) answer_only: AnswerOnly,
    /// What there is to say here since the look before.
    pub(super) news: Vec<String>,
}

/// Why no run could start by the run settings.
struct NoRuns {
    /// What the board is told. The reason can repeat the settings.
    told: String,
    /// The reason, for whoever is at this machine.
    why: String,
}

impl Crews {
    pub(super) fn new(takes_commands: bool) -> Self {
        Self {
            takes_commands,
            ..Self::default()
        }
    }

    /// What a run started now would work with, and what there is to say here since the last look.
    pub(super) async fn look(&mut self, ctx: &Context) -> Told {
        let (file, offer) = match self.file(ctx).await {
            Ok(found) => found,
            Err(failure) => {
                let NoRuns { told, why } = self.no_runs(failure);
                return Told {
                    agents: unready(&told).map(|usual| MachineAgents {
                        usual,
                        profiles: Profiles::default(),
                    }),
                    pipelines: None,
                    answer_only: AnswerOnly::default(),
                    news: self.amiss(Some(why)).into_iter().collect(),
                };
            }
        };
        let agents = self.agents(&file, offer.has_unreviewed, ctx).await;
        let news = self.amiss(None).into_iter();
        Told {
            agents,
            news: news.chain(self.left_out(offer.left_out)).collect(),
            pipelines: MachinePipelines::new(offer.named).ok(),
            // The offer names no more than a machine may.
            answer_only: AnswerOnly::new(offer.answering).unwrap_or_default(),
        }
    }

    /// What was found last of each program that was looked at.
    pub(super) fn proven(&self) -> Proven {
        let found = self.proofs.iter().map(|(command, proof)| {
            let found = proof.refused.clone().map_or(Ok(()), Err);
            (*command, found)
        });
        found.collect()
    }

    /// The agents that `file` names. Nothing is told of agents whose names cannot be.
    async fn agents(
        &mut self,
        file: &RunFile,
        has_unreviewed: bool,
        ctx: &Context,
    ) -> Option<MachineAgents> {
        let usual = self
            .choice(file, &file.settings, has_unreviewed, ctx)
            .await?;
        let mut profiles = BTreeMap::new();
        for name in file.profiles() {
            let Some(settings) = file.with(name) else {
                continue;
            };
            let choice = self.choice(file, &settings, has_unreviewed, ctx).await?;
            profiles.insert(name.clone(), choice);
        }
        let profiles = Profiles::new(profiles).ok()?;
        Some(MachineAgents { usual, profiles })
    }

    /// The run file and the pipelines as they are now.
    ///
    /// # Errors
    /// A [`Failure`] when no run could start by the settings.
    async fn file(&mut self, ctx: &Context) -> Result<(RunFile, Offer), Failure> {
        let unusable = |why: &str| Failure::config("unusable", why);
        let dirs = GitDirs::around(&ctx.cwd).ok_or_else(|| unusable("no checkout is here."))?;
        let file = run_file(&dirs)?;
        if needs_merges(&file)
            && let Some(why) = self
                .refusal("git", || able_git().err().map(|failure| failure.message))
                .await
        {
            return Err(unusable(&why));
        }
        let offer = Offer::of(&dirs, pipelines(&dirs, &file)?);
        Ok((file, offer))
    }

    /// What is said of the `failure` for which no run could start, there and here.
    fn no_runs(&self, failure: Failure) -> NoRuns {
        if failure.code != NONE_YET {
            return NoRuns {
                told: format!("{NO_SETTINGS} {SAID_THERE}"),
                why: failure.message,
            };
        }
        let told = "This checkout has no run settings yet.".to_owned();
        let why = if self.takes_commands {
            format!(
                "{told} Have yw look at the project and make them in the web Settings, under My machines."
            )
        } else {
            failure.message
        };
        NoRuns { told, why }
    }

    /// What is said here when other pipelines are left out than at the last look.
    fn left_out(&mut self, names: Vec<PipelineName>) -> Option<String> {
        if self.left_out == names {
            return None;
        }
        self.left_out = names;
        if self.left_out.is_empty() {
            return Some("The board can offer every pipeline of this machine again.".to_owned());
        }
        let names: Vec<&str> = self.left_out.iter().map(PipelineName::as_str).collect();
        Some(format!(
            "The board can offer {} pipelines of a machine at most. Left out: {}. Those that come with yw are first, then those that run.toml leads to, then the others by name.",
            MachinePipelines::MAX,
            names.join(", ")
        ))
    }

    /// What is said here when the settings stopped being usable, `why` they are not or that they are.
    fn amiss(&mut self, why: Option<String>) -> Option<String> {
        if self.amiss == why {
            return None;
        }
        self.amiss.clone_from(&why);
        Some(why.map_or_else(
            || "The run settings can be used now.".to_owned(),
            |why| format!("No run can be started from the board: {why}"),
        ))
    }

    /// The agents of `settings`, which are of `file`: those of a run with a review where such a run can
    /// start, and else the one of a run without, where a pipeline has none. None when their names cannot
    /// be told.
    async fn choice(
        &mut self,
        file: &RunFile,
        settings: &RunSettings,
        has_unreviewed: bool,
        ctx: &Context,
    ) -> Option<AgentChoice> {
        let (programs, reviewer) = match self.programs(file, settings, true, ctx).await {
            Ok(programs) => {
                let reviewer = settings.reviewer_profile.agent_in(programs.reviewer)?;
                (programs, Reviewer::Ready(reviewer))
            }
            Err(why) if has_unreviewed => match self.programs(file, settings, false, ctx).await {
                Ok(programs) => (programs, Reviewer::Unready(RunReason::of(&why)?)),
                Err(_) => return unready(&why),
            },
            Err(why) => return unready(&why),
        };
        Some(AgentChoice::Ready(RunAgents {
            implementer: settings
                .implementer_profile
                .agent_in(programs.implementer)?,
            reviewer,
        }))
    }

    /// The programs of a run, `reviewed` or not.
    ///
    /// # Errors
    /// Why no such run can work with them.
    async fn programs(
        &mut self,
        file: &RunFile,
        settings: &RunSettings,
        reviewed: bool,
        ctx: &Context,
    ) -> Result<Programs<'static>, String> {
        let programs = begins_by(file, settings, reviewed, ctx).map_err(|why| why.told())?;
        for program in [programs.implementer, programs.reviewer] {
            let ctx = ctx.clone();
            let look = move || {
                let error = isolation(program, &ctx).err()?;
                let program = program.name();
                Some(Unusable::Isolation { program, error }.told())
            };
            if let Some(why) = self.refusal(program.command(), look).await {
                return Err(why);
            }
        }
        Ok(programs)
    }

    /// Why no run can use the program `command`, as last found; `look` finds it.
    async fn refusal(
        &mut self,
        command: &'static str,
        look: impl FnOnce() -> Option<String> + Send + 'static,
    ) -> Option<String> {
        if let Some(proof) = self.proofs.get(command)
            && proof.counts()
        {
            return proof.refused.clone();
        }
        let refused = tokio::task::spawn_blocking(look)
            .await
            .unwrap_or_else(|_| Some(format!("{command} could not be looked at.")));
        let proof = Proof {
            refused: refused.clone(),
            made: Instant::now(),
        };
        self.proofs.insert(command, proof);
        refused
    }
}

fn unready(why: &str) -> Option<AgentChoice> {
    RunReason::of(why).map(AgentChoice::Unready)
}

#[cfg(test)]
#[path = "crews_tests.rs"]
mod tests;
