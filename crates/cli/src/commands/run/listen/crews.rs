//! What a machine that listens tells of the agents its runs work with, so that whoever starts one
//! elsewhere can choose among them and is not offered any that no run could work with.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use yw_client::git_dirs::GitDirs;
use yw_domain::run::RunReason;
use yw_domain::run::agents::{
    AgentChoice, AgentProgramName, AgentWord, MachineAgents, Profiles, Reviewer, RunAgent,
    RunAgents,
};
use yw_run::{AgentProfile, AgentProgram};
use yw_run_local::{Programs, RunFile, RunSettings};

use super::super::agents::{Unusable, isolation, selected};
use super::super::diagnostics::{NO_SETTINGS, able_git, needs_merges, pipelines, run_file};
use super::super::order::{Refusal, SAID_THERE, places};
use super::super::pipelines::Rows;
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

/// Why no run could start by the settings of a checkout.
struct Amiss {
    /// For whoever is at this machine.
    here: String,
    /// For the board.
    told: String,
}

impl Amiss {
    /// That the settings cannot be used. Why stays here.
    fn settings(here: String) -> Self {
        Self {
            here,
            told: format!("{NO_SETTINGS} {SAID_THERE}"),
        }
    }

    /// That no pipeline they lead to can be followed.
    fn pipelines(refusal: &Failure, ctx: &Context) -> Self {
        let refusal = Refusal::of(refusal, &places(ctx));
        Self {
            here: refusal.in_full().to_owned(),
            told: refusal.why,
        }
    }
}

/// The agents of a checkout's runs, by the run settings as they are at each look.
#[derive(Default)]
pub(super) struct Crews {
    /// By the command of the program.
    proofs: BTreeMap<&'static str, Proof>,
    /// Why the settings could not be used at the last look.
    amiss: Option<String>,
}

impl Crews {
    /// Those a run started now would work with, and what there is to say here since the last look.
    /// Nothing is told of agents whose names cannot be.
    pub(super) async fn look(&mut self, ctx: &Context) -> (Option<MachineAgents>, Option<String>) {
        let (file, rows) = match self.file(ctx).await {
            Ok(found) => found,
            Err(Amiss { here, told }) => return (unusable(&told), self.amiss(Some(here))),
        };
        let news = self.amiss(None);
        let Some(usual) = self.choice(&file.settings, &rows, ctx).await else {
            return (None, news);
        };
        let mut profiles = BTreeMap::new();
        for name in file.profiles() {
            let Some(settings) = file.with(name) else {
                continue;
            };
            let Some(choice) = self.choice(&settings, &rows, ctx).await else {
                return (None, news);
            };
            profiles.insert(name.clone(), choice);
        }
        let agents = Profiles::new(profiles).ok();
        (
            agents.map(|profiles| MachineAgents { usual, profiles }),
            news,
        )
    }

    /// The run file as it is now and where it leads, or why no run could follow it.
    async fn file(&mut self, ctx: &Context) -> Result<(RunFile, Rows), Amiss> {
        let said = |failure: Failure| failure.message;
        let dirs = GitDirs::around(&ctx.cwd)
            .ok_or_else(|| Amiss::settings("no checkout is here.".to_owned()))?;
        let file = run_file(&dirs).map_err(|failure| Amiss::settings(failure.message))?;
        if needs_merges(&file)
            && let Some(why) = self
                .refusal("git", move || able_git().err().map(said))
                .await
        {
            return Err(Amiss::settings(why));
        }
        let led = pipelines(&dirs, &file).map_err(|failure| Amiss::settings(failure.message))?;
        let rows = Rows::of(&dirs, led);
        if let Some(refusal) = rows.refusal() {
            return Err(Amiss::pipelines(&refusal, ctx));
        }
        Ok((file, rows))
    }

    /// What is said here when the settings stopped being usable, `why` they are not or whether they
    /// are again.
    fn amiss(&mut self, why: Option<String>) -> Option<String> {
        if self.amiss == why {
            return None;
        }
        self.amiss.clone_from(&why);
        Some(why.map_or_else(
            || "The run settings can be used again.".to_owned(),
            |why| format!("No run can be started from the board: {why}"),
        ))
    }

    /// The agents of `settings` for the runs by the `rows`: those of the runs with a review where such
    /// a run can start, and else the one of the runs without. None when their names cannot be told.
    async fn choice(
        &mut self,
        settings: &RunSettings,
        rows: &Rows,
        ctx: &Context,
    ) -> Option<AgentChoice> {
        let mut refused: Option<String> = None;
        for reviewed in rows.reviews() {
            match self.programs(settings, reviewed, ctx).await {
                Ok(programs) => {
                    let reviewer = if reviewed {
                        Reviewer::Ready(agent(programs.reviewer, &settings.reviewer_profile)?)
                    } else if let Some(why) = &refused {
                        Reviewer::Unready(RunReason::of(why)?)
                    } else {
                        Reviewer::Unneeded
                    };
                    return Some(AgentChoice::Ready(RunAgents {
                        implementer: agent(programs.implementer, &settings.implementer_profile)?,
                        reviewer,
                    }));
                }
                Err(why) => {
                    refused.get_or_insert(why);
                }
            }
        }
        unready(&refused?)
    }

    /// The programs of a run, `reviewed` or not.
    ///
    /// # Errors
    /// Why no such run can work with them.
    async fn programs(
        &mut self,
        settings: &RunSettings,
        reviewed: bool,
        ctx: &Context,
    ) -> Result<Programs<'static>, String> {
        let programs = selected(settings, reviewed, &|name| ctx.var(name));
        let programs = programs.map_err(|why| why.told())?;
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

fn unusable(told: &str) -> Option<MachineAgents> {
    Some(MachineAgents {
        usual: unready(told)?,
        profiles: Profiles::default(),
    })
}

fn unready(why: &str) -> Option<AgentChoice> {
    RunReason::of(why).map(AgentChoice::Unready)
}

fn agent(program: &dyn AgentProgram, profile: &AgentProfile) -> Option<RunAgent> {
    let word = |word: Option<&String>| word.map(|word| AgentWord::parse(word)).transpose();
    Some(RunAgent {
        program: AgentProgramName::parse(program.name()).ok()?,
        model: word(profile.model.as_ref()).ok()?,
        effort: word(profile.reasoning_effort.as_ref()).ok()?,
    })
}
