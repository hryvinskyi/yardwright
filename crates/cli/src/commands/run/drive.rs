//! The work of a run from the state it is in to the one it waits or ends in.

use std::sync::Arc;
use std::time::Instant;

use yw_run::State;
use yw_run::sessions::RunSessions;
use yw_run_local::{RunSettings, Trees, in_the_way};

use super::super::agent_copies;
use super::super::closed::with_what_stays;
use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::takeover::{Takeovers, left_waiting};
use super::super::words::SaidOnServer;
use super::caller::Caller;
use super::crew::{Crew, RunPrograms, Team};
use super::destination::checked_work_forge;
use super::layout::run_trees;
use super::policy::pin_policy;
use super::questions::{said_beside, what_is_asked};
use super::saved::checkpoint;
use super::telling::line;
use super::tree::release_tree;
use super::{ci, handoff, left_standing, passing, tell};
use crate::context::{Connection, Context};
use crate::failure::Failure;

#[path = "drive/checks.rs"]
mod checks;
#[path = "drive/pull_request.rs"]
mod pull_request;
#[path = "drive/ready.rs"]
pub(super) mod ready;
#[path = "drive/rounds.rs"]
mod rounds;
#[path = "drive/taken_over.rs"]
mod taken_over;

use rounds::AtWork;
use taken_over::Successors;

/// Does the locked run's work from its state on and tells the server how it ended. Work that the
/// forge's checks send back is done as any other round, on the same pull request, by agents whose
/// variables hold what they held when this process took the run up; a team that had no crew for it reads
/// them then. The agents that the person of the run chooses meanwhile take the work over from those of the
/// `team`.
pub(super) async fn drive(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    mut team: Team,
    ctx: &Context,
    caller: &Caller<'_>,
) -> Result<(), Failure> {
    let is_marked = record.keeps_its_own
        && record.knows_copy_and_clean_up
        && record.knows_environment_and_tool_servers;
    if !is_marked {
        record.keeps_its_own = true;
        record.knows_copy_and_clean_up = true;
        record.knows_environment_and_tool_servers = true;
        checkpoint(journal, &record)?;
    }
    // One signal for every round: a stop between two of them ends the run too.
    loop {
        let driven = drive_once(connection, journal, record, &team, caller, ctx).await;
        match driven.map_err(|failure| with_what_stays(failure, journal))? {
            Driven::Over => return Ok(()),
            Driven::SentBack(sent_back) => {
                record = *sent_back;
                // Its pull request can have got another base since.
                if let Some(policy) = &record.policy {
                    team.settings.base.clone_from(&policy.settings.base);
                }
                let settings = &team.settings;
                let pipeline = record.progress.run.pipeline();
                let programs = RunPrograms::of(pipeline, settings, &record.checkout, ctx)?;
                pin_policy(journal, &mut record, settings, Some(&programs))?;
                team.crew = Some(match team.crew {
                    Some(before) => Crew {
                        programs: programs.agents,
                        extensions: programs.extensions,
                        ..before
                    },
                    None => Crew::now(programs, &record, settings, ctx)?,
                });
            }
            Driven::HandedOver(handed_over, next) => {
                record = *handed_over;
                team.settings = next.settings;
                team.crew = Some(next.crew);
            }
        }
    }
}

enum Driven {
    /// The run ended or waits for a person.
    Over,
    /// The forge's checks refused the published commit and the agent has rounds left to fix it.
    SentBack(Box<Record>),
    /// Other agents have its work from here on.
    HandedOver(Box<Record>, Box<Successors>),
}

/// One stretch of a run's work, from where the run stands to where it waits or ends: who has it done,
/// with what, and until when.
struct Stretch<'a> {
    connection: &'a Connection,
    journal: &'a Journal,
    settings: &'a RunSettings,
    caller: &'a Caller<'a>,
    ctx: &'a Context,
    /// The trees of the checkout's runs, worked with until the deadline.
    trees: Trees,
    began: Instant,
    /// When the time the run may work is over.
    deadline: Instant,
}

async fn drive_once(
    connection: &Connection,
    journal: &Journal,
    mut record: Record,
    team: &Team,
    caller: &Caller<'_>,
    ctx: &Context,
) -> Result<Driven, Failure> {
    let crew = team.crew.as_ref();
    let settings = &record.at_work_by(&team.settings);
    record.interrupt_stage();
    let replies = record.progress.replies;
    record.progress.run.go_on();
    ready::end_at_a_limit(journal, &mut record)?;
    let (began, deadline) = ready::time_for(&record)?;
    let stop = &caller.stop;
    let stretch = Stretch {
        connection,
        journal,
        settings,
        caller,
        ctx,
        trees: run_trees(&record).with_budget(deadline, Arc::clone(stop)),
        began,
        deadline,
    };
    let trees = &stretch.trees;
    let at_work = crew.filter(|_| record.progress.run.state().is_working());
    let forge = if at_work.is_some() && record.progress.run.pipeline().has_work() {
        Some(checked_work_forge(trees, settings, &record)?.with_budget(deadline, Arc::clone(stop)))
    } else {
        None
    };
    if crew.is_some() {
        ready::take_a_slot(&stretch, &mut record).await?;
    }
    let takeovers = Takeovers::of(&record, &team.proofs, ctx);
    let words = SaidOnServer::to(connection, journal, &record.progress.run, &takeovers, trees);
    let watch = ready::watch_the_slot(&stretch, &record).await?;
    if let Some(crew) = at_work {
        let agents = AtWork {
            stretch: &stretch,
            crew,
            forge,
            words: &words,
        };
        agents.go_on(&mut record).await?;
        if let Some(next) = taken_over::take_over(&stretch, &mut record, crew, &takeovers)? {
            return Ok(Driven::HandedOver(Box::new(record), Box::new(next)));
        }
    }
    pull_request::publish(&stretch, &mut record).await?;
    let was_heard = record.progress.replies != replies;
    let left =
        left_standing::leave_standing(connection, trees, journal, &mut record, was_heard, ctx)
            .await?;
    passing::give_back_or_owe(connection, journal, &mut record).await;
    if record.publication.is_some() {
        pull_request::hand_over(&stretch, &mut record).await?;
        if handoff::handoffs_complete(&record) {
            if !left
                && ci::due(&record)
                && let Some(waiting) = &settings.ci
            {
                checks::wait(&stretch, &mut record, waiting, &words, watch.is_some()).await?;
                if record.progress.run.state().is_working() {
                    return Ok(Driven::SentBack(Box::new(record)));
                }
            }
            drop(watch);
            release_tree(connection, trees, journal, &mut record, ctx).await?;
        }
    } else if !record.told || record.cleanup_pending {
        drop(watch);
        tell(connection, trees, journal, &mut record, ctx).await?;
        checkpoint(journal, &record)?;
        if *record.progress.run.state() == State::Answered {
            // To hand its item over is all that a run which answered can go on with.
            caller.begun();
        }
    }
    // A picture on its way would be written after the copies are gone.
    drop(words);
    agent_copies::clear(journal, &record);
    let names = in_the_way(trees, &record.progress.run).map(|obstacles| obstacles.to_string());
    if let Some(names) = &names {
        journal.note(&format!("held_up {names}"));
    }
    print_where_it_stands(&record, names.as_deref());
    Ok(Driven::Over)
}

/// Prints where the run stands now, and what its person can do about it. What stands `in_the_way` of a run
/// that is held up is told here by name.
fn print_where_it_stands(record: &Record, in_the_way: Option<&str>) {
    println!("{}", line(record));
    let more = if *record.progress.run.state() == State::Answered {
        said_beside(record)
    } else {
        what_is_asked(record)
    };
    print!("{}", more.unwrap_or_default());
    let key = record.progress.run.key();
    let sessions = record.progress.sessions.as_ref();
    let sessions = sessions.filter(|_| !record.known_state().is_over());
    if let Some(put_off) = sessions.and_then(RunSessions::put_off) {
        println!("{}", left_waiting(key, put_off));
    }
    if let Some(names) = in_the_way {
        println!("In its way: {names}.");
    }
    if record.progress.run.held_up().is_some() {
        println!("Settle what held it up, then go on by yw run resume {key}.");
    }
}
