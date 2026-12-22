//! Waits for web answers while leaving the driver lock available to manual commands.

use yw_client::ClientError;
use yw_client::api::RunQuestion;

use super::super::journal::RemoteAnswer;
use super::*;

const POLL: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(10);

pub(in crate::commands::run) async fn watch(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    check_recorded_worktree(key, ctx)?;
    let connection = ctx.connect().await?;
    let journal = Journal::of(connection.state.runs(), key, principal(ctx));
    let (stop, _signals) = stop_on_signals(&journal);
    wait(key, &connection, &journal, ctx, stop).await
}

pub(super) async fn wait(
    key: &RunKey,
    connection: &Connection,
    journal: &Journal,
    ctx: &Context,
    stop: Arc<AtomicBool>,
) -> Result<(), Failure> {
    let mut announced = false;
    while !stop.load(Ordering::Relaxed) {
        let record = read(journal, key)?;
        let run = &record.progress.run;
        if run.key() != key {
            return Err(Failure::refused(
                "run_identity_changed",
                format!("The recorded identity of run {key} does not match."),
            ));
        }
        if !matches!(run.state(), State::WaitingForAnswer(_)) {
            break;
        }
        if !record.told {
            return Err(question_unconfirmed());
        }
        if !announced {
            println!("Waiting for a web answer to run {key}. Press Ctrl-C to stop watching.");
            announced = true;
        }

        let answer = match &record.remote_answer {
            Some(saved) if saved.turn == run.asked() => Some(saved.clone()),
            _ => match connection.client.run_questions().await {
                Ok(list) => list
                    .questions
                    .into_iter()
                    .find_map(|question| matching_answer(run, question)),
                Err(error) if retryable(&error) => {
                    tracing::debug!(code = error.code(), "the web answer list could not be read");
                    tokio::time::sleep(RETRY).await;
                    continue;
                }
                Err(error) => return Err(connection.failed(error)),
            },
        };
        if let Some(answer) = answer
            && !stop.load(Ordering::Relaxed)
            && continue_answer(connection, journal, &record, answer, ctx, &stop).await?
        {
            continue;
        }
        tokio::time::sleep(POLL).await;
    }
    Ok(())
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
    let Some(_driving) = journal.drive().map_err(|error| unwritable(key, &error))? else {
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

fn retryable(error: &ClientError) -> bool {
    matches!(
        error,
        ClientError::Network { .. }
            | ClientError::Timeout { .. }
            | ClientError::Refused {
                status: 429 | 500..=599,
                ..
            }
            | ClientError::Unexpected {
                status: 500..=599,
                ..
            }
    )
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
