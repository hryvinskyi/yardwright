//! Waits for the answers their owner gives away from this machine, while the driver lock stays
//! free for commands typed here.

use yw_client::api::RunQuestion;

use super::super::journal::RemoteAnswer;
use super::*;

const POLL: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(5);

pub(in crate::commands::run) async fn watch(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    check_recorded_worktree(key, ctx)?;
    let connection = ctx.connect().await?.forgetful();
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let (stop, _signals) = stop_on_signals(&journal);
    wait(key, &connection, &journal, ctx, stop, false).await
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
            if !post_question(key, connection, journal).await? {
                tokio::time::sleep(RETRY).await;
            }
            continue;
        }
        if !announced {
            println!("Waiting for a web answer to run {key}. Press Ctrl-C to stop watching.");
            (announced, driven) = (true, false);
        }

        let answer = match &record.remote_answer {
            Some(saved) if saved.turn == run.asked() => Some(saved.clone()),
            _ => match connection.client.run_questions().await {
                Ok(list) => list
                    .questions
                    .into_iter()
                    .find_map(|question| matching_answer(run, question)),
                Err(error) => {
                    passing(connection.failed(error))?;
                    tokio::time::sleep(RETRY).await;
                    continue;
                }
            },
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

/// Lets a failure pass that the same request may not meet a moment later: the server gave no
/// decision, or takes no more requests from this address for now.
fn passing(failure: Failure) -> Result<(), Failure> {
    let passes = match failure.code.as_str() {
        "client_too_old" | "server_too_old" => false,
        "too_many_attempts" => true,
        _ => failure.kind == Kind::Unreachable,
    };
    if !passes {
        return Err(failure);
    }
    tracing::debug!(
        code = failure.code,
        "the server gave no decision; trying again"
    );
    Ok(())
}

/// Puts the question on its item when the run could not at the time it asked. Whether it is there.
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
        if let Err(failure) = ask(connection, journal, &mut record, &questions).await {
            return passing(failure).map(|()| false);
        }
        record.told = true;
        checkpoint(journal, &record)?;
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
    let Some(_driving) =
        ReportedWork::take(connection, journal).map_err(|error| unwritable(key, &error))?
    else {
        return Ok(false);
    };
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
    publication::verify_waiting_claims(connection, &record).await?;
    if stop.load(Ordering::Relaxed) {
        return Ok(false);
    }
    // The inbox no longer lists a question once its hold is lifted. Keep the
    // selected reply in the private journal until the transition is recorded.
    let answer = record
        .remote_answer
        .take()
        .filter(|saved| saved.turn == answer.turn)
        .unwrap_or(answer);
    let response = answer.text.clone();
    record.remote_answer = Some(answer);
    checkpoint(journal, &record)?;
    println!("Run {key} goes on with the answer. Press Ctrl-C to stop the run.");
    answer_record(connection, journal, record, response, ctx, Arc::clone(stop)).await?;
    Ok(true)
}

fn matching_answer(run: &Run, question: RunQuestion) -> Option<RemoteAnswer> {
    let State::WaitingForAnswer(local) = run.state() else {
        return None;
    };
    if question.item != run.item()
        || question.run != run.key().as_str()
        || question.turn != run.asked()
        || question.question != numbered(local).trim_end()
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
    use yw_domain::ids::ItemId;
    use yw_run::{Limits, Workplace};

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
