//! How a run is told: in one line to a person, and as fields to a program.

use std::fmt::Write as _;

use serde::Serialize;

use yw_domain::run::drift::PullDrift;
use yw_domain::run::pipeline::PipelinePlace;
use yw_run::{Decision, LookedOver, Run, State};
use yw_run_local::{StageMetric, StageResult};

use super::super::journal::envelope::{CONTRACT, NEWER_YW_NEEDED, NewerRun};
use super::super::journal::record::{PendingCode, PendingNotice, PublicationPending, Record};
use super::super::wording::{failed, left, looked_over, unfinished};
use super::handoff::due_text;
use super::tree::keep_worktree;
use super::{ci_told, told_apart};

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Reason {
    State(&'static str),
    Failure(StageResult),
}

#[derive(Serialize)]
pub(super) struct Summary<'a> {
    run: &'a str,
    item: u64,
    state: &'static str,
    reason: Reason,
    rounds: u32,
    worked_ms: u64,
    cost_micros: Option<u64>,
    known_tokens: u64,
    tokens_unknown: bool,
    cleanup: &'static str,
    publication_http_status: Option<u16>,
    publication_retry_after_seconds: Option<u64>,
    publication_pending_detail: Option<PendingNotice>,
    ci: Option<ci_told::Followed<'a>>,
    stages: &'a [StageMetric],
    #[serde(skip_serializing_if = "Option::is_none")]
    pipeline: Option<PipelinePlace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review_on_request: Option<OnRequest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    drift: Option<PullDrift>,
}

/// How the last review ended that the person of the run asked for.
#[derive(Serialize)]
struct OnRequest {
    ended: Reason,
    /// How many things the reviewer found, when it judged the work.
    #[serde(skip_serializing_if = "Option::is_none")]
    findings: Option<usize>,
}

impl OnRequest {
    fn of(ended: &LookedOver) -> Self {
        let (ended, findings) = match ended {
            LookedOver::Judged(review) => {
                let decision = match review.decision() {
                    Decision::Approve => "approve",
                    Decision::Revise => "revise",
                };
                (Reason::State(decision), Some(review.findings().len()))
            }
            LookedOver::Failed(failure) => (Reason::Failure(StageResult::failure(failure)), None),
            LookedOver::Stopped => (Reason::Failure(StageResult::Stopped), None),
        };
        Self { ended, findings }
    }
}

/// What `yw run status` says to a program of a run that a newer yw wrote down.
#[derive(Serialize)]
pub(super) struct NewerSummary<'a> {
    run: &'a str,
    item: u64,
    state: &'a str,
    reason: &'static str,
    pipeline: &'a str,
    contract: u64,
    known_contract: u64,
}

pub(super) fn newer_summary(newer: &NewerRun) -> NewerSummary<'_> {
    NewerSummary {
        run: newer.run.as_str(),
        item: newer.item.0,
        state: &newer.state,
        reason: NEWER_YW_NEEDED,
        pipeline: &newer.pipeline,
        contract: newer.contract,
        known_contract: CONTRACT,
    }
}

/// One line for a run that a newer yw wrote down: what the head of its journal says, and what it
/// needs.
pub(super) fn newer_line(newer: &NewerRun) -> String {
    format!(
        "{}  #{}  {} ({})  {}",
        newer.run,
        newer.item,
        newer.state,
        newer.pipeline,
        newer.need()
    )
}

/// What `yw run status` and `yw run log` say of a run to a program.
pub(super) fn summary(record: &Record) -> Summary<'_> {
    let run = &record.progress.run;
    let spent = run.spent();
    let state = run.state().name();
    let pending = record
        .status_read_failure
        .or_else(|| record.pending.as_ref().map(PublicationPending::notice));
    let reason = match run.failure() {
        Some(failure) => Reason::Failure(StageResult::failure(failure)),
        None if run.held_up().is_some() => Reason::Failure(StageResult::HeldUp),
        None if pending.is_some() => Reason::State("publication_pending"),
        None if record.hands_over() => Reason::State("handover_pending"),
        None => Reason::State(state),
    };
    Summary {
        run: run.key().as_str(),
        item: run.item().0,
        state,
        reason,
        rounds: run.fixes(),
        worked_ms: u64::try_from(spent.worked().whole_milliseconds()).unwrap_or_default(),
        cost_micros: spent.cost().map(yw_run::Money::micros),
        known_tokens: spent.known_tokens(),
        tokens_unknown: spent.tokens_unknown() || !record.safe_diagnostics,
        cleanup: if record.cleanup_pending {
            "pending"
        } else if keep_worktree(run) {
            "retained"
        } else {
            "none_pending"
        },
        publication_http_status: pending.and_then(|notice| notice.http_status),
        publication_retry_after_seconds: pending.and_then(|notice| notice.retry_after_seconds),
        publication_pending_detail: pending,
        ci: ci_told::state(record),
        stages: &record.stages,
        pipeline: run.place_in_pipeline(),
        review_on_request: run.looked_over().map(OnRequest::of),
        drift: record.drift(),
    }
}

/// One line for the run: its key, its item, where it stands, what it took.
pub(super) fn line(record: &Record) -> String {
    line_with(record, &advice(record))
}

/// The same of a run that may be `driven`: the process at it does by itself what is left to do.
pub(super) fn standing_line(record: &Record, is_driven: bool) -> String {
    if is_driven {
        line_with(record, "")
    } else {
        line(record)
    }
}

/// What there is to do about a run that no process is at and that has something left to do.
fn advice(record: &Record) -> String {
    match record.progress.run.state() {
        State::WaitingForAnswer(_) if record.saved_answer().is_some() => {
            ", resume to go on with it"
        }
        State::WaitingForAnswer(_) if !record.told => ", resume to put it there",
        State::Answered if record.hands_over() => ", resume to finish",
        State::WaitingForPerson(_) => {
            if let Some(apart) = told_apart::advice(record) {
                return apart;
            }
            let text_is_due = due_text(record).is_some();
            ci_told::advice(record)
                .or_else(|| text_is_due.then_some(", resume to renew its text"))
                .unwrap_or_default()
        }
        State::Preparing
        | State::Implementing(_)
        | State::Checking
        | State::Reviewing
        | State::Publishing
        | State::Rechecking
        | State::LookingOver
        | State::WaitingForAnswer(_)
        | State::WaitingForCi(_)
        | State::Merged(_)
        | State::Rejected(_)
        | State::Answered
        | State::Failed(_)
        | State::Stopped => "",
    }
    .to_owned()
}

fn line_with(record: &Record, advice: &str) -> String {
    let run = &record.progress.run;
    let minutes = run.spent().worked().whole_minutes();
    let cost = run.spent().cost().map_or_else(
        || "cost unknown".to_owned(),
        |cost| {
            format!(
                "${}.{:02}",
                cost.micros() / 1_000_000,
                cost.micros() % 1_000_000 / 10_000
            )
        },
    );
    let summary = summary(record);
    let pending = summary
        .publication_pending_detail
        .map_or_else(String::new, |notice| {
            if let Some(seconds) = notice.retry_after_seconds {
                return format!(" (publication pending, retry after at least {seconds} seconds)");
            }
            if let Some(status) = notice.http_status {
                return format!(" (publication pending, HTTP {status})");
            }
            match notice.code {
                PendingCode::StatusRead => {
                    " (publication pending, pull request status unavailable)"
                }
                PendingCode::CreateUncertain => {
                    " (publication pending, confirm creation on the forge)"
                }
                PendingCode::HandoffInterrupted => " (publication pending, handoff interrupted)",
                PendingCode::MergeReportPending => {
                    " (settlement pending, waiting for the project tracker or an authorized merge report)"
                }
                PendingCode::SettlementIncomplete => " (settlement pending, the claim could not be settled)",
                PendingCode::LegacyEvidenceMissing => {
                    " (settlement needs the original claim and checked commit evidence; review the pull request and work item manually)"
                }
                PendingCode::PublicationIncomplete | PendingCode::ForgeRetry | PendingCode::ForgeRefused => " (publication pending)",
            }
            .to_owned()
        });
    let tokens = if summary.tokens_unknown {
        format!("{} known, total unknown", summary.known_tokens)
    } else {
        summary.known_tokens.to_string()
    };
    let reason = serde_json::to_string(&summary.reason).unwrap_or_default();
    format!(
        "{}  #{}  {}{advice}{pending}  {minutes} min, {cost}, {} fix rounds, {tokens} tokens, reason {reason}, cleanup {}",
        run.key().as_str(),
        run.item(),
        describe(record),
        summary.rounds,
        summary.cleanup,
    )
}

/// Adds a line to `text` for each stage of the run, for a program to read.
pub(super) fn write_stages(text: &mut String, record: &Record) {
    for metric in &record.stages {
        if let Ok(metric) = serde_json::to_string(metric) {
            let _ = writeln!(text, "{metric}");
        }
    }
}

/// Whether the run `now` stands elsewhere than it `was`, for its log to say so. Two steps of its
/// pipeline can have one state.
pub(super) fn stands_elsewhere(was: &Run, now: &Run) -> bool {
    was.state() != now.state()
        || was.held_up() != now.held_up()
        || was.place_in_pipeline() != now.place_in_pipeline()
}

/// Where a run stands, as a person reads it: with the step it is at, when its pipeline is one of its
/// own. What to do about it is not in here, for a log and a process at work say this too.
pub(in crate::commands::run) fn describe(record: &Record) -> String {
    let step = record
        .progress
        .run
        .place_in_pipeline()
        .map_or_else(String::new, |place| {
            format!(
                " ({}, step {} of {} of {})",
                place.step(),
                place.number(),
                place.of(),
                place.name()
            )
        });
    match record.progress.run.state() {
        State::WaitingForCi(pull_request) => {
            format!("waits for the checks on {pull_request}")
        }
        State::WaitingForPerson(pull_request) => format!(
            "waits for you on {pull_request}{}{}{}{}",
            ci_told::describe(record),
            if due_text(record).is_some() {
                "; its text still tells of an earlier commit"
            } else {
                ""
            },
            record
                .progress
                .run
                .unfinished()
                .map_or_else(String::new, |why| format!(
                    "; its work {}",
                    unfinished(why, record)
                )),
            record
                .progress
                .run
                .looked_over()
                .map_or_else(String::new, |ended| format!(
                    "; the review you asked for {}",
                    looked_over(ended, record.safe_diagnostics)
                )),
        ),
        State::WaitingForAnswer(_) if record.saved_answer().is_some() => {
            format!("has your answer and has yet to go on with it{step}")
        }
        State::WaitingForAnswer(_) if !record.told => {
            format!("has something to ask you that is not known to be on its item{step}")
        }
        State::WaitingForAnswer(questions) => match questions.all().len() {
            1 => format!("waits for your answer to its question{step}"),
            many => format!("waits for your answer to its {many} questions{step}"),
        },
        State::Merged(pull_request) => format!("merged as {pull_request}"),
        State::Rejected(pull_request) => format!("{pull_request} was closed without a merge"),
        State::Failed(failure) => failed(failure, record.safe_diagnostics) + &left_there(record),
        State::Answered if record.hands_over() => {
            "answered; its item is not handed over to you yet".to_owned()
        }
        State::Answered => "answered in a note on its item, without a pull request".to_owned(),
        state @ (State::Preparing
        | State::Implementing(_)
        | State::Checking
        | State::Reviewing
        | State::Publishing
        | State::Rechecking
        | State::LookingOver
        | State::Stopped) => {
            let state = if record.progress.run.review_request().is_none() {
                state.name().replace('_', " ") + &step
            } else if matches!(state, State::Preparing) {
                "has its tree made ready for the review you asked for".to_owned()
            } else {
                "has a reviewer look at its work, as you asked".to_owned()
            };
            match record.progress.run.held_up() {
                Some(why) if record.safe_diagnostics => format!("{state}, held up: {why}"),
                Some(_) => format!("{state}, held up: see its private records"),
                None => state + &left_there(record),
            }
        }
    }
}

/// What the run left at the remote, as the end of a line about it.
fn left_there(record: &Record) -> String {
    left(record).map_or_else(String::new, |left| format!("; {left}"))
}

/// That the run stands where nothing goes on from, for whoever asks more of it.
pub(super) fn at_rest(record: &Record) -> String {
    let run = &record.progress.run;
    match run.state() {
        State::Answered => format!("Run {} {}{}", run.key(), describe(record), advice(record)),
        state @ (State::Preparing
        | State::Implementing(_)
        | State::Checking
        | State::Reviewing
        | State::Publishing
        | State::Rechecking
        | State::LookingOver
        | State::WaitingForAnswer(_)
        | State::WaitingForCi(_)
        | State::WaitingForPerson(_)
        | State::Merged(_)
        | State::Rejected(_)
        | State::Failed(_)
        | State::Stopped) => format!("Run {} is {}", run.key(), state.name()),
    }
}

#[cfg(test)]
#[path = "telling_tests.rs"]
mod tests;
