//! Waits for the answers their owner gives away from this machine, while the driver lock stays
//! free for commands typed here.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use yw_client::api::RunQuestion;
use yw_run::{Run, RunKey, State};

use super::super::journal::Journal;
use super::super::journal::record::{Record, RemoteAnswer};
use super::super::patience::{POLL, RETRY, passing};
use super::super::report::ReportedWork;
use super::caller::Caller;
use super::claims::verify_waiting_claims;
use super::policy::{check_recorded_worktree, require_recorded_worktree};
use super::questions::{answer_record, ask, is_the_end, what_is_asked};
use super::refusals::unwritable;
use super::saved::{checkpoint, principal, read};
use super::stop::stop_on_signals;
use super::telling::line;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// How many answers a run is watched for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::commands::run) enum Patience {
    /// Every one, until the run asks nothing more.
    Endless,
    /// The one that is there: none is waited for, not even while the server gives no decision.
    Once,
}

pub(in crate::commands::run) async fn watch(
    key: &RunKey,
    patience: Patience,
    ctx: &Context,
) -> Result<(), Failure> {
    check_recorded_worktree(key, ctx)?;
    let connection = ctx.connect().await?.forgetful();
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let (stop, _signals) = stop_on_signals(&journal);
    match patience {
        Patience::Endless => wait(key, &connection, &journal, ctx, stop, false).await,
        Patience::Once => take_answer(key, &connection, &journal, ctx, stop).await,
    }
}

/// Whether the server keeps answers for a run, asked before the run's work would be in vain.
///
/// # Errors
/// The [`Failure`] of a server that is too old or cannot be reached.
pub(super) async fn supported(connection: &Connection) -> Result<(), Failure> {
    connection
        .client
        .run_questions()
        .await
        .map(|_| ())
        .map_err(|error| connection.failed(error))
}

/// Goes on with the run each time its question is answered, until it asks nothing and no process
/// drives it. `driven` says that this process just drove it, and so told how it stands.
///
/// # Errors
/// A [`Failure`] that waiting does not mend. While the server gives no decision, it waits.
pub(super) async fn wait(
    key: &RunKey,
    connection: &Connection,
    journal: &Journal,
    ctx: &Context,
    stop: Arc<AtomicBool>,
    mut driven: bool,
) -> Result<(), Failure> {
    let mut announced = false;
    while !stop.load(Ordering::Relaxed) {
        // Asked before the read: whoever drives the run may change it at any moment.
        let elsewhere = journal.driver().is_some();
        let record = read(journal, key)?;
        let run = &record.progress.run;
        if run.key() != key {
            return Err(Failure::refused(
                "run_identity_changed",
                format!("The recorded identity of run {key} does not match."),
            ));
        }
        if !matches!(run.state(), State::WaitingForAnswer(_)) {
            if elsewhere || journal.driver().is_some() {
                // It may ask again once that process has gone on with it.
                (announced, driven) = (false, false);
                tokio::time::sleep(POLL).await;
                continue;
            }
            if !driven {
                println!("{}", line(&record));
                if run.state().is_open() {
                    println!("Nothing drives it now. Go on with it by yw run resume {key}.");
                }
            }
            break;
        }
        if !record.told {
            let posted = match post_question(key, connection, journal).await {
                Ok(posted) => posted,
                Err(failure) => passing(failure).map(|()| false)?,
            };
            if !posted {
                tokio::time::sleep(RETRY).await;
            }
            continue;
        }
        if !announced {
            println!("Waiting for a web answer to run {key}. Press Ctrl-C to stop watching.");
            (announced, driven) = (true, false);
        }

        let answer = match answer_to(&record, connection).await {
            Ok(answer) => answer,
            Err(failure) => {
                passing(failure)?;
                tokio::time::sleep(RETRY).await;
                continue;
            }
        };
        if let Some(answer) = answer
            && !stop.load(Ordering::Relaxed)
        {
            match continue_answer(connection, journal, &record, answer, ctx, &stop).await {
                Ok(true) => {
                    (announced, driven) = (false, true);
                    continue;
                }
                Ok(false) => {}
                Err(failure) => {
                    let now = read(journal, key)?;
                    if now.progress.run.state() != run.state() {
                        return Err(failure);
                    }
                    // The answer is in the journal, and the next try gives it again.
                    passing(failure)?;
                    tokio::time::sleep(RETRY).await;
                    continue;
                }
            }
        }
        tokio::time::sleep(POLL).await;
    }
    Ok(())
}

/// Goes on with the run by the answer that is there, until it asks again or is over. A question that
/// is not on its item yet is put there, and no more: the answer is for the next time. Without an
/// answer, and while another process drives the run, it does nothing.
///
/// # Errors
/// A [`Failure`] when the question cannot be put on its item, or the answer cannot be read or the run
/// cannot go on with it.
async fn take_answer(
    key: &RunKey,
    connection: &Connection,
    journal: &Journal,
    ctx: &Context,
    stop: Arc<AtomicBool>,
) -> Result<(), Failure> {
    let record = read(journal, key)?;
    if journal.driver().is_some() {
        return Ok(());
    }
    if !record.told && matches!(record.progress.run.state(), State::WaitingForAnswer(_)) {
        return post_question(key, connection, journal).await.map(|_| ());
    }
    if let Some(answer) = answer_to(&record, connection).await? {
        continue_answer(connection, journal, &record, answer, ctx, &stop).await?;
    }
    Ok(())
}

/// The answer to what the run asks now: the one it began to go on with, or the one the server has.
///
/// # Errors
/// The failure to ask the server.
async fn answer_to(
    record: &Record,
    connection: &Connection,
) -> Result<Option<RemoteAnswer>, Failure> {
    let run = &record.progress.run;
    if let Some(saved) = &record.remote_answer
        && saved.turn == run.asked()
    {
        return Ok(Some(saved.clone()));
    }
    let list = connection
        .client
        .run_questions()
        .await
        .map_err(|error| connection.failed(error))?;
    Ok(list
        .questions
        .into_iter()
        .find_map(|question| matching_answer(run, question)))
}

/// Puts the question on its item when the run could not at the time it asked, and asks it in the
/// terminal then. Whether it is there; it is not while another process drives the run.
///
/// # Errors
/// The failure to tell the server or to write the run down.
async fn post_question(
    key: &RunKey,
    connection: &Connection,
    journal: &Journal,
) -> Result<bool, Failure> {
    let Some(_driving) =
        ReportedWork::take(connection, journal).map_err(|error| unwritable(key, &error))?
    else {
        return Ok(false);
    };
    let mut record = read(journal, key)?;
    let State::WaitingForAnswer(questions) = record.progress.run.state().clone() else {
        return Ok(true);
    };
    if !record.told {
        ask(connection, journal, &mut record, &questions).await?;
        checkpoint(journal, &record)?;
        print!("{}", what_is_asked(&record).unwrap_or_default());
    }
    Ok(true)
}

async fn continue_answer(
    connection: &Connection,
    journal: &Journal,
    observed: &Record,
    answer: RemoteAnswer,
    ctx: &Context,
    stop: &Arc<AtomicBool>,
) -> Result<bool, Failure> {
    let original = &observed.progress.run;
    let key = original.key();
    let Some(driving) =
        ReportedWork::take(connection, journal).map_err(|error| unwritable(key, &error))?
    else {
        return Ok(false);
    };
    driving.stops_by(stop);
    let mut record = read(journal, key)?;
    let run = &record.progress.run;
    if run.key() != key
        || run.item() != original.item()
        || run.asked() != answer.turn
        || run.state() != original.state()
        || !record.told
    {
        return Ok(false);
    }

    require_recorded_worktree(&record)?;
    // The inbox no longer lists a question once its hold is lifted. Keep the
    // selected reply in the private journal until the transition is recorded.
    let answer = record
        .remote_answer
        .take()
        .filter(|saved| saved.turn == answer.turn)
        .unwrap_or(answer);
    // Only work after the answer needs what the run holds.
    if !is_the_end(&record.progress.run, answer.text.trim()) {
        let again = format!("yw run watch {key}");
        verify_waiting_claims(connection, &record, &again).await?;
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(false);
    }
    let response = answer.text.clone();
    record.remote_answer = Some(answer);
    checkpoint(journal, &record)?;
    println!("Run {key} goes on with the answer. Press Ctrl-C to stop the run.");
    let caller = Caller {
        stop: Arc::clone(stop),
        order: None,
    };
    answer_record(connection, journal, record, response, ctx, &caller).await?;
    Ok(true)
}

fn matching_answer(run: &Run, question: RunQuestion) -> Option<RemoteAnswer> {
    let State::WaitingForAnswer(local) = run.state() else {
        return None;
    };
    if question.item != run.item()
        || question.run != run.key().as_str()
        || question.turn != run.asked()
        || question.question != local.to_string().trim_end()
    {
        return None;
    }
    question.answer.map(|text| RemoteAnswer {
        turn: question.turn,
        text,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use yw_domain::ids::ItemId;
    use yw_domain::radar::BranchName;
    use yw_run::{Limits, Questions, Spent, Step, Workplace};

    use super::*;

    #[test]
    fn only_a_reply_for_the_exact_waiting_turn_can_be_used() {
        let limits = Limits::new(time::Duration::minutes(1), 0, None).unwrap();
        let run = Run::new(RunKey::parse("r-000000000001").unwrap(), ItemId(1), limits)
            .after(
                Step::Prepared(Workplace {
                    tree: PathBuf::from("worktree"),
                    branch: BranchName::parse("alice/work").unwrap(),
                    base: yw_domain::commit::CommitSha::parse(
                        "0000000000000000000000000000000000000001",
                    )
                    .unwrap(),
                    from: None,
                }),
                Spent::default(),
            )
            .unwrap()
            .after(
                Step::Asked(Questions::new(vec!["Which rate?".to_owned()]).unwrap()),
                Spent::default(),
            )
            .unwrap();
        let answer = RunQuestion {
            item: ItemId(1),
            run: "r-000000000001".to_owned(),
            turn: 1,
            question: "1. Which rate?".to_owned(),
            answer: Some("Zero.".to_owned()),
        };
        assert_eq!(matching_answer(&run, answer.clone()).unwrap().text, "Zero.");
        for unrelated in [
            RunQuestion {
                item: ItemId(2),
                ..answer.clone()
            },
            RunQuestion {
                run: "r-000000000002".to_owned(),
                ..answer.clone()
            },
            RunQuestion {
                turn: 2,
                ..answer.clone()
            },
            RunQuestion {
                question: "1. Which currency?".to_owned(),
                ..answer.clone()
            },
            RunQuestion {
                answer: None,
                ..answer
            },
        ] {
            assert!(matching_answer(&run, unrelated).is_none());
        }
    }
}
