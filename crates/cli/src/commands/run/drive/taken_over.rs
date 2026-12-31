//! The work of a run given to the agents that its person chose, or to the agent of the turn that they had
//! it go back to.

use time::OffsetDateTime;

use yw_domain::run::sessions::RunSession;
use yw_domain::run::wishes::ChosenAgents;
use yw_run::Step;
use yw_run_local::{RunSettings, Worker};

use super::super::super::journal::record::Record;
use super::super::super::order::{Refusal, places};
use super::super::super::takeover::{Heir, Next, Refused, Takeovers};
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

/// Gives the work that the `crew` had to the agents its person chose, when they are to begin it, or to the
/// agent of the turn that the run goes back to, once its files are there. Who they are, the session they work
/// in and that the wish is done are written down at once: whoever goes on with a run that was cut short
/// before that does it, and nobody does it twice. Agents that cannot take it leave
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
    let Some(waits_for) = waits_for(record, crew, takeovers) else {
        return Ok(None);
    };
    let Stretch { journal, ctx, .. } = *stretch;
    match handed_over(record, crew, takeovers, &waits_for) {
        Ok(next) => {
            checkpoint(journal, record)?;
            let by = next.crew.programs.implementer.name();
            let whose = waits_for.whose();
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
            let who = waits_for.as_a_reason();
            let why = format!("{who} cannot go on with the work: {why}");
            record.progress.run = settle(&record.progress.run, Step::HeldUp(why));
            checkpoint(journal, record)?;
            Ok(None)
        }
    }
}

/// Whom the work of a run waits for.
enum WaitsFor {
    /// The agents that its person chose.
    Chosen(ChosenAgents),
    /// The agent of this session, which has the turn that the run goes back to.
    TheOneOf(RunSession),
}

/// Whom the run in `record` waits for in place of the `crew`; `None` while that one goes on.
fn waits_for(record: &Record, crew: &Crew<'_>, takeovers: &Takeovers<'_>) -> Option<WaitsFor> {
    let run = &record.progress.run;
    if !run.goes_on() {
        return None;
    }
    if let Some(chosen) = run.awaits_agents() {
        return Some(WaitsFor::Chosen(chosen.clone()));
    }
    let (pinned, _) = takeovers.now().ok()?;
    let worker = Worker {
        program: crew.programs.implementer,
        settings: &pinned.settings,
    };
    let session = record.progress.returns_to(worker)?;
    Some(WaitsFor::TheOneOf(session.clone()))
}

impl WaitsFor {
    fn heir(&self) -> Heir<'_> {
        match self {
            Self::Chosen(chosen) => Heir::Chosen(chosen),
            Self::TheOneOf(session) => Heir::Of(session),
        }
    }

    /// Whose agent it is.
    fn whose(&self) -> String {
        let profile = match self {
            Self::Chosen(chosen) => &chosen.profile,
            Self::TheOneOf(session) => &session.agents,
        };
        let whose = profile.as_ref().map_or_else(
            || "the usual agent of this machine".to_owned(),
            |name| format!("the agent of the profile {name}"),
        );
        match self {
            Self::Chosen(_) => whose,
            Self::TheOneOf(session) => {
                format!("{whose}, which had session {}", session.number.get())
            }
        }
    }

    /// It in the sentence that says why the run is held up.
    const fn as_a_reason(&self) -> &'static str {
        match self {
            Self::Chosen(_) => "the agent you chose",
            Self::TheOneOf(_) => "the agent of the turn that the run goes back to",
        }
    }
}

/// The agents that the run of `record` `waits_for`, with the run handed over to them. The one that reviews it
/// is the one it had, with the variables it had, and so are the programs that judge the work.
///
/// # Errors
/// [`Refused`] when they cannot have it, which leaves the record as it was.
fn handed_over(
    record: &mut Record,
    crew: &Crew<'_>,
    takeovers: &Takeovers<'_>,
    waits_for: &WaitsFor,
) -> Result<Successors, Refused> {
    let (pinned, _) = takeovers.now()?;
    let Next {
        settings,
        programs,
        mut environments,
    } = takeovers.next(waits_for.heir())?;
    let extensions = crew.extensions.clone();
    let next = policy(&settings, &programs, &extensions, pinned.base_chosen);
    if !keeps_what_was_proven(pinned, &next, takeovers.reviewed) {
        return Err(Refused::not_ready(changed_policy(record)));
    }
    let before = Worker {
        program: crew.programs.implementer,
        settings: &pinned.settings,
    };
    let after = Worker {
        program: programs.implementer,
        settings: &settings,
    };
    match waits_for {
        WaitsFor::Chosen(_) => {
            let handed_over = record.progress.hand_over(before, after);
            handed_over.map_err(|_| Refused::too_many_sessions())?;
        }
        WaitsFor::TheOneOf(_) => record.progress.went_back(after, OffsetDateTime::now_utc()),
    }
    record.policy = Some(next);
    environments.reviewer = crew.environments.reviewer.clone();
    Ok(Successors {
        settings,
        crew: Crew {
            programs,
            environments,
            extensions,
        },
    })
}
