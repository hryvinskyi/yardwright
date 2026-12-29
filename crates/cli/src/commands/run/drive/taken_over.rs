//! The work of a run given to the agents that its person chose.

use yw_domain::run::wishes::ChosenAgents;
use yw_run::Step;
use yw_run_local::{RunSettings, Worker};

use super::super::super::journal::record::Record;
use super::super::super::order::{Refusal, places};
use super::super::super::takeover::{Next, Refused, Takeovers};
use super::super::crew::Crew;
use super::super::policy::{changed_policy, keeps_what_was_proven, policy};
use super::super::saved::checkpoint;
use super::super::stepping::settle;
use super::Stretch;
use crate::failure::Failure;

/// Who has the work of a run from here on, and by which settings.
pub(super) struct Successors {
    pub settings: RunSettings,
    pub crew: Crew<'static>,
}

/// Gives the work that the `crew` had to the agents its person chose, when they are to begin it. Who they
/// are, the session they work in and that the wish is done are written down at once: whoever goes on with a
/// run that was cut short before that does it, and nobody does it twice. Agents that cannot take it leave
/// the run held up, as nobody else is to do the work.
///
/// # Errors
/// A [`Failure`] when the run cannot be written down.
pub(super) fn take_over(
    stretch: &Stretch<'_>,
    record: &mut Record,
    crew: &Crew<'_>,
    takeovers: &Takeovers<'_>,
) -> Result<Option<Successors>, Failure> {
    let run = &record.progress.run;
    let Some(chosen) = run.awaits_agents().filter(|_| run.goes_on()).cloned() else {
        return Ok(None);
    };
    let Stretch { journal, ctx, .. } = *stretch;
    match handed_over(record, crew, takeovers, &chosen) {
        Ok(next) => {
            checkpoint(journal, record)?;
            let by = next.crew.programs.implementer.name();
            let whose = whose(&chosen);
            journal.note(&format!("handed_over to {by}, {whose}"));
            let key = record.progress.run.key();
            println!("Run {key} goes on with {by}, {whose}.");
            Ok(Some(next))
        }
        Err(refused) => {
            let refusal = Refusal::of(&refused.failure, &places(ctx));
            if refusal.in_full() != refusal.why {
                println!("{}", refusal.in_full());
            }
            let why = refusal.why;
            let why = format!("the agent you chose cannot go on with the work: {why}");
            record.progress.run = settle(&record.progress.run, Step::HeldUp(why));
            checkpoint(journal, record)?;
            Ok(None)
        }
    }
}

/// Whose agent the `chosen` one is.
fn whose(chosen: &ChosenAgents) -> String {
    chosen.profile.as_ref().map_or_else(
        || "the usual agent of this machine".to_owned(),
        |name| format!("the agent of the profile {name}"),
    )
}

/// The `chosen` agents, with the run of `record` handed over to them. The one that reviews it is the one it
/// had, with the variables it had.
///
/// # Errors
/// [`Refused`] when they cannot have it, which leaves the record as it was.
fn handed_over(
    record: &mut Record,
    crew: &Crew<'_>,
    takeovers: &Takeovers<'_>,
    chosen: &ChosenAgents,
) -> Result<Successors, Refused> {
    let (pinned, _) = takeovers.now()?;
    let Next {
        settings,
        programs,
        mut environments,
    } = takeovers.next(chosen)?;
    let next = policy(&settings, &programs, pinned.base_chosen);
    if !keeps_what_was_proven(pinned, &next, takeovers.reviewed) {
        return Err(Refused::not_ready(changed_policy(
            record.progress.run.key(),
        )));
    }
    let before = Worker {
        program: crew.programs.implementer,
        settings: &pinned.settings,
    };
    let after = Worker {
        program: programs.implementer,
        settings: &settings,
    };
    let handed_over = record.progress.hand_over(before, after);
    handed_over.map_err(|_| Refused::too_many_sessions())?;
    record.policy = Some(next);
    environments.reviewer = crew.environments.reviewer.clone();
    Ok(Successors {
        settings,
        crew: Crew {
            programs,
            environments,
        },
    })
}
