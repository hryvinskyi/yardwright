//! Where a run stands and what it did, told to the server by the process at its work: from a thread
//! of its own, so that the run never waits for the server, and until the server has the latest.

use std::collections::BTreeSet;
use std::fmt::Display;
use std::io;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tokio::sync::watch;

use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::run::listener::RunMachine;
use yw_domain::run::spending::{Amount, Measure, RunSpending};
use yw_domain::run::{ChecksTally, RunItem, RunItems, RunKey, RunReason, RunReport, RunStanding};

use super::journal::driving::Driving;
use super::journal::record::Record;
use super::journal::{Journal, LastReport, ReportFate};
use super::wording::why;
use crate::context::Connection;
use changes::ToldChanges;

mod changes;

/// The pauses before a report the server did not hear is sent again; the last one repeats.
const AGAIN: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
    Duration::from_secs(30),
];

/// The most steps sent at once.
const STEPS_AT_ONCE: usize = 100;

/// The most of them in bytes, unless one step alone is longer.
const BYTES_AT_ONCE: u64 = 1024 * 1024;

/// How many more bytes go at once after a batch the server took, up to the most. A batch that took
/// too long is halved, so a slow connection comes to carry about as much as it can.
const BYTES_MORE: u64 = 64 * 1024;

/// How long fewer steps than are sent at once wait for others to go with them.
const STEPS_EVERY: Duration = Duration::from_secs(1);

/// How long the end of a run's work waits for the server to hear the last report.
pub(super) const LAST_WORD: Duration = Duration::from_secs(10);

/// How long a process that only settles a run may hold it: the last report, and some time to tell the
/// server how its pull request ended.
pub(super) const SETTLING: Duration = LAST_WORD.saturating_add(Duration::from_secs(5));

/// The hold on a run's work, during which the server is told where the run stands. The last report
/// is sent before the run is free for another process, which numbers its own after it.
pub(super) struct ReportedWork {
    // Dropped in this order.
    teller: Option<Teller>,
    _driving: Driving,
}

impl ReportedWork {
    /// Tells the server of the run while `driving` is held. A run whose reports cannot be sent at
    /// all goes on without them.
    pub(super) fn new(connection: &Connection, journal: &Journal, driving: Driving) -> Self {
        let teller = Teller::start(connection, journal)
            .inspect_err(|error| tracing::debug!(error = %error, "the run is not reported"))
            .ok();
        Self {
            teller,
            _driving: driving,
        }
    }

    /// The hold for this process, as [`Journal::drive`] gives it.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub(super) fn take(connection: &Connection, journal: &Journal) -> io::Result<Option<Self>> {
        Ok(journal
            .drive()?
            .map(|driving| Self::new(connection, journal, driving)))
    }

    /// The hold for this process, as [`Journal::drive_within`] gives it: another process that only
    /// tells the server of the run is waited for.
    ///
    /// # Errors
    /// When the hold's file cannot be opened or written.
    pub(super) async fn take_in_turn(
        connection: &Connection,
        journal: &Journal,
    ) -> io::Result<Option<Self>> {
        let driving = journal.drive_within(SETTLING).await?;
        Ok(driving.map(|driving| Self::new(connection, journal, driving)))
    }

    /// Frees the run once the server heard the last report, or `patience` is over. What is left of
    /// it for the reports of other runs: none when the server takes no reports from here.
    pub(super) fn finish(mut self, patience: Duration) -> Duration {
        self.teller
            .take()
            .map_or(patience, |mut teller| teller.finish(patience))
    }
}

/// Whether the server has yet to hear where the run stands, what it did or what it changed. A run
/// that was over before anything was reported of it is no news. One that goes on and whose machine
/// was not named is due, as this may be the time it can be.
pub(super) fn is_due(journal: &Journal, record: &Record) -> bool {
    let goes_on = || !record.progress.run.state().plain().is_over();
    match journal.last_report() {
        Some(last) => {
            let machine = last.report.machine.as_ref();
            last.fate == ReportFate::Unheard
                || (machine.is_none() && goes_on())
                || news(Some(&last), record, machine).is_some()
                || journal.steps().is_due()
                || journal.unheard_changes().is_some()
        }
        None => goes_on(),
    }
}

/// The next report of the run, when it says anything `last` did not. What the run took goes with it
/// and is no news alone. The machine alone is no news of a run that is over: nobody asks anything
/// more of it there.
fn news(
    last: Option<&LastReport>,
    record: &Record,
    machine: Option<&RunMachine>,
) -> Option<LastReport> {
    let said = last.map(|last| &last.report);
    let mut report = report(record, said.map_or(0, |said| said.seq), machine)?;
    let heard = said.is_some_and(|said| {
        let mut said = said.clone();
        said.spending = report.spending;
        if report.standing.state.is_over() {
            said.machine.clone_from(&report.machine);
        }
        said == report
    });
    if heard {
        return None;
    }
    report.seq += 1;
    Some(LastReport {
        report,
        fate: ReportFate::Unheard,
    })
}

/// What `machine`, when it can be named, says of the run under the number `seq`.
fn report(record: &Record, seq: u64, machine: Option<&RunMachine>) -> Option<RunReport> {
    let run = &record.progress.run;
    let first = RunItem {
        item: run.item(),
        claimed_at: record.primary.as_ref().map(|claim| claim.claimed_at),
    };
    let mut named = BTreeSet::new();
    let items = std::iter::once(first)
        .chain(record.related.iter().map(|claim| RunItem {
            item: claim.item,
            claimed_at: Some(claim.claimed_at),
        }))
        .filter(|item| named.insert(item.item))
        .take(RunItems::MAX)
        .collect();
    let checks = run.last_checks().and_then(|checks| {
        let count = |checks: usize| u32::try_from(checks).unwrap_or(u32::MAX);
        let all = checks.all();
        let passed = all.iter().filter(|check| check.passed).count();
        ChecksTally::new(count(passed), count(all.len())).ok()
    });
    Some(RunReport {
        seq,
        standing: RunStanding {
            state: run.state().plain(),
            held_up: run.held_up().is_some(),
            round: run.fixes().saturating_add(1),
            checks,
        },
        reason: why(record).as_deref().and_then(RunReason::of),
        items: RunItems::new(items).ok()?,
        machine: machine.cloned(),
        spending: Some(spending(record)),
        story: record.published_story(),
        pipeline: run.place_in_pipeline(),
    })
}

/// What the run took so far of what it may take.
fn spending(record: &Record) -> RunSpending {
    let run = &record.progress.run;
    let (spent, limits) = (run.accounted(), run.limits());
    let ms = |time: time::Duration| {
        Amount::from(u64::try_from(time.whole_milliseconds()).unwrap_or_default())
    };
    RunSpending {
        time_ms: Measure {
            taken: ms(spent.worked()),
            partial: false,
            limit: Some(ms(limits.time())),
        },
        cost_micros: Measure {
            taken: spent.known_cost().micros().into(),
            partial: spent.cost().is_none(),
            limit: limits.budget().map(|budget| budget.micros().into()),
        },
        tokens: Measure {
            taken: spent.known_tokens().into(),
            partial: spent.tokens_unknown() || !record.safe_diagnostics,
            limit: limits.tokens().map(Amount::from),
        },
        fixes: Measure {
            taken: u64::from(run.fixes()).into(),
            partial: false,
            limit: Some(u64::from(limits.fix_rounds()).into()),
        },
    }
}

/// The thread that tells the server.
struct Teller {
    /// Until when it may go on once the work is over; none while the work goes on.
    leave: watch::Sender<Option<Instant>>,
    /// Ends with whether the server takes reports from here at all.
    thread: Option<JoinHandle<bool>>,
}

impl Teller {
    fn start(connection: &Connection, journal: &Journal) -> io::Result<Self> {
        let client = connection
            .client
            .separate(ClientOptions::default())
            .map_err(io::Error::other)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (leave, leaving) = watch::channel(None);
        let telling = Telling {
            machine: connection.machine(),
            ..Telling::new(client, journal, leaving.clone())
        };
        let thread = thread::Builder::new()
            .name("yw-run-reports".to_owned())
            .spawn(move || {
                let heard = runtime.block_on(async {
                    tokio::select! {
                        biased;
                        () = over(leaving) => true,
                        heard = telling.tell() => heard,
                    }
                });
                // A name still being looked up would hold the end of the run's work back.
                runtime.shutdown_background();
                heard
            })?;
        Ok(Self {
            leave,
            thread: Some(thread),
        })
    }

    fn finish(&mut self, patience: Duration) -> Duration {
        let Some(thread) = self.thread.take() else {
            return patience;
        };
        let from = Instant::now();
        self.leave.send_replace(Some(from + patience));
        match thread.join() {
            Ok(true) => patience.saturating_sub(from.elapsed()),
            Ok(false) => Duration::ZERO,
            Err(_) => {
                tracing::debug!("the thread that reports the run ended early");
                patience.saturating_sub(from.elapsed())
            }
        }
    }
}

impl Drop for Teller {
    fn drop(&mut self) {
        self.finish(LAST_WORD);
    }
}

/// Ends when the time given for the last report is over.
async fn over(leaving: watch::Receiver<Option<Instant>>) {
    if let Some(until) = given(leaving).await {
        tokio::time::sleep_until(until.into()).await;
    }
}

/// Ends when half of the time there is for the last report is over: what waits no longer than this
/// leaves the other half to the server.
async fn half_over(leaving: watch::Receiver<Option<Instant>>) {
    if let Some(until) = given(leaving).await {
        tokio::time::sleep(until.saturating_duration_since(Instant::now()) / 2).await;
    }
}

/// Until when the last report may be told, once the work is over.
async fn given(mut leaving: watch::Receiver<Option<Instant>>) -> Option<Instant> {
    let until = leaving.wait_for(Option::is_some).await.ok()?;
    *until
}

struct Telling {
    client: Client,
    /// The machine the run is on; the reports name none when it cannot be told.
    machine: Option<RunMachine>,
    journal: Journal,
    written: watch::Receiver<Option<Record>>,
    steps: watch::Receiver<u64>,
    leaving: watch::Receiver<Option<Instant>>,
    heard: Heard,
    /// When steps are sent again, however few there are.
    next_steps: Instant,
    /// How many bytes of them go at once.
    bytes_at_once: u64,
    changes: ToldChanges,
}

/// How far the server heard what the run did.
#[derive(Debug, Clone, Copy)]
enum Heard {
    /// It was not asked yet.
    Unknown,
    /// Up to this step.
    Through(u64),
    /// As far as it will: it has as many steps as it keeps of a run, or takes none from here.
    Enough,
}

/// What came of telling the server what the run did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    /// There is nothing to tell now.
    All,
    /// There may be more.
    Part,
    /// It did not hear.
    Unheard,
}

impl Telling {
    fn new(client: Client, journal: &Journal, leaving: watch::Receiver<Option<Instant>>) -> Self {
        Self {
            client,
            machine: None,
            written: journal.written(),
            steps: journal.steps().written(),
            journal: journal.clone(),
            leaving,
            heard: Heard::Unknown,
            next_steps: Instant::now(),
            bytes_at_once: BYTES_AT_ONCE,
            changes: ToldChanges::new(),
        }
    }

    /// Sends each new report, and the steps when there is none, until the work is over and the server
    /// has them all. Whether the server takes reports from here at all.
    async fn tell(mut self) -> bool {
        let mut last = self.journal.last_report();
        let mut unheard = 0;
        loop {
            let is_leaving = self.leaving.borrow().is_some();
            let record = self.written.borrow_and_update().clone();
            // Before this process writes the run, what an earlier one left of it is the news.
            let record = record.or_else(|| self.journal.read().ok());
            if let Some(news) = record
                .as_ref()
                .and_then(|record| news(last.as_ref(), record, self.machine.as_ref()))
            {
                self.keep(&news);
                last = Some(news);
            }
            let Some((record, unsent)) = record.as_ref().zip(
                last.as_mut()
                    .filter(|last| last.fate == ReportFate::Unheard),
            ) else {
                let known = last.as_ref().map(|last| last.fate) == Some(ReportFate::Taken);
                let told = self
                    .tell_work(record.as_ref().filter(|_| known), is_leaving)
                    .await;
                if told == Told::All && self.nothing_more(is_leaving).await {
                    if let Err(error) = self.journal.steps().all_heard() {
                        tracing::debug!(%error, "what the server heard could not be noted");
                    }
                    return true;
                }
                if told == Told::Unheard {
                    self.pause(AGAIN[unheard.min(AGAIN.len() - 1)]).await;
                    unheard += 1;
                } else {
                    unheard = 0;
                }
                continue;
            };
            let answer = self
                .client
                .report_run(record.progress.run.key(), &unsent.report)
                .await;
            match answer {
                Ok(answer) if answer.taken => unsent.fate = ReportFate::Taken,
                // The server has one as late already, from before this machine lost its own record
                // of it or the answer to it.
                Ok(answer) => unsent.report.seq = answer.seq.saturating_add(1),
                Err(error) => match Deaf::of(&error) {
                    Deaf::ForNow => {
                        tracing::debug!(code = error.code(), "the server did not hear of the run");
                        self.pause(AGAIN[unheard.min(AGAIN.len() - 1)]).await;
                        unheard += 1;
                        continue;
                    }
                    Deaf::ToThisReport => {
                        self.journal
                            .note(&format!("report_refused {}", error.code()));
                        unsent.fate = ReportFate::Refused;
                    }
                    Deaf::ToThisMachine => {
                        self.journal
                            .note(&format!("report_unsupported {}", error.code()));
                        return false;
                    }
                },
            }
            unheard = 0;
            let said = unsent.clone();
            self.keep(&said);
        }
    }

    /// Sends what the run did, and then what it changed. The server takes neither of a run it was not
    /// told of, for which there is no `record`.
    async fn tell_work(&mut self, record: Option<&Record>, is_leaving: bool) -> Told {
        let Some(record) = record else {
            self.changes.let_go(&self.journal);
            return Told::All;
        };
        match self.tell_steps(record.progress.run.key()).await {
            Told::All => {
                let Self {
                    client,
                    journal,
                    leaving,
                    changes,
                    ..
                } = self;
                changes
                    .tell(client, journal, record, is_leaving, leaving)
                    .await
            }
            told => told,
        }
    }

    /// Sends the next steps the server has not heard.
    async fn tell_steps(&mut self, run: &RunKey) -> Told {
        self.steps.mark_unchanged();
        let steps = match self.heard {
            Heard::Enough => return Told::All,
            Heard::Unknown => Vec::new(),
            Heard::Through(after) => {
                let log = self.journal.steps();
                match log.after(after, STEPS_AT_ONCE, self.bytes_at_once) {
                    Ok(steps) if steps.is_empty() => return Told::All,
                    Ok(steps) => steps,
                    Err(error) => return self.no_more_steps("steps_unreadable", &error),
                }
            }
        };
        let early = self.next_steps.saturating_duration_since(Instant::now());
        if (1..STEPS_AT_ONCE).contains(&steps.len())
            && !early.is_zero()
            && self.leaving.borrow().is_none()
        {
            self.pause(early).await;
            return Told::Part;
        }
        let answer = self.client.send_run_steps(run, &steps).await;
        self.next_steps = Instant::now() + STEPS_EVERY;
        let taken = match answer {
            Ok(taken) => taken,
            Err(error) => {
                return match Deaf::of(&error) {
                    Deaf::ForNow => {
                        tracing::debug!(code = error.code(), "the server did not hear the steps");
                        if matches!(error, ClientError::Timeout { .. }) {
                            self.bytes_at_once /= 2;
                        }
                        Told::Unheard
                    }
                    Deaf::ToThisReport => self.no_more_steps("steps_refused", &error.code()),
                    Deaf::ToThisMachine => self.no_more_steps("steps_unsupported", &error.code()),
                };
            }
        };
        self.bytes_at_once = (self.bytes_at_once + BYTES_MORE).min(BYTES_AT_ONCE);
        if let Heard::Unknown = self.heard
            && let Err(error) = self.journal.steps().go_on_after(taken.after)
        {
            return self.no_more_steps("steps_unreadable", &error);
        }
        self.heard = match self.heard {
            _ if taken.full => Heard::Enough,
            // It has a step this machine lost, and takes none of those after it.
            Heard::Through(after) if after == taken.after => Heard::Enough,
            Heard::Unknown | Heard::Through(_) | Heard::Enough => Heard::Through(taken.after),
        };
        Told::Part
    }

    /// Goes on without telling the steps, which `why` names in the run's log.
    fn no_more_steps(&mut self, why: &str, detail: &dyn Display) -> Told {
        self.journal.note(&format!("{why} {detail}"));
        self.heard = Heard::Enough;
        Told::All
    }

    /// Writes down what was said. Lost, it is said again under a later number.
    fn keep(&self, report: &LastReport) {
        if let Err(error) = self.journal.write_report(report) {
            tracing::debug!(error = %error, "a run's report could not be written down");
        }
    }

    /// Waits until there may be something to tell. Whether the work is over with nothing left
    /// instead: when it `was_leaving` before that was looked at, or nothing was put off.
    async fn nothing_more(&mut self, was_leaving: bool) -> bool {
        let put_off = self.changes.put_off();
        let again = async {
            match put_off {
                Some(until) => tokio::time::sleep_until(until.into()).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            written = self.written.changed() => written.is_err(),
            written = self.steps.changed() => written.is_err(),
            _ = self.leaving.wait_for(Option::is_some) => was_leaving || put_off.is_none(),
            () = again => false,
        }
    }

    /// Waits before a report is sent again: less when there is a later one, or the work ends.
    async fn pause(&mut self, pause: Duration) {
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            _ = self.written.changed() => {}
            _ = self.leaving.changed() => {}
        }
    }
}

/// How far a failure to report reaches.
enum Deaf {
    /// The same report may be heard a moment later.
    ForNow,
    /// The server refuses this one.
    ToThisReport,
    /// The server takes none from this machine as it is: it keeps no runs, or serves neither this
    /// client nor its sign-in.
    ToThisMachine,
}

impl Deaf {
    fn of(error: &ClientError) -> Self {
        match error {
            ClientError::Network { .. } | ClientError::Timeout { .. } => Self::ForNow,
            ClientError::Refused { status, .. } | ClientError::Unexpected { status, .. }
                if *status == 429 || *status >= 500 =>
            {
                Self::ForNow
            }
            ClientError::Unauthorized { .. }
            | ClientError::Outdated { .. }
            | ClientError::ServerTooOld { .. }
            | ClientError::Unexpected { .. } => Self::ToThisMachine,
            ClientError::Refused { .. } | ClientError::Conflict { .. } => Self::ToThisReport,
        }
    }
}

#[cfg(test)]
mod pipeline_tests;

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;
    use yw_client::private_file::Principal;
    use yw_domain::ids::ItemId;
    use yw_domain::report::MachineId;
    use yw_domain::run::RunState;
    use yw_domain::run::step::{HelperEnd, RunStepBody, StepId, StepLine, StepText};
    use yw_fake_endpoints::{FakeHttp, HttpAnswer, HttpRequest};
    use yw_run::{Check, Checks, Expect, Failure, Money, RunKey, Spent, Step, StepSink, ToldStep};

    use super::changes::tests::{Repository, client_of};
    use super::*;
    use crate::commands::run::journal::record::tests::{attempt, found};
    use crate::commands::run::sample::record;

    fn checked(results: &[bool]) -> Step {
        let check = |passed: &bool| Check {
            name: "tests".to_owned(),
            expect: Expect::Pass,
            passed: *passed,
            output: String::new(),
            whole: None,
        };
        Step::Checked(Checks::new(results.iter().map(check).collect()).unwrap())
    }

    #[test]
    fn an_agent_that_broke_off_leaves_no_helper_at_work_and_says_that_it_did() {
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let _driving = journal.drive().unwrap().unwrap();
        journal.write(&record(vec![], true)).unwrap();
        let helper = StepId::parse("h-1").unwrap();
        journal.steps().told(ToldStep {
            agent: None,
            body: RunStepBody::HelperStarted {
                helper: helper.clone(),
                call: None,
                role: StepLine::of("Explore").unwrap(),
                title: StepLine::of("Find the rounding").unwrap(),
                task: StepText::of("Name the file."),
            },
        });
        let ended = RunStepBody::HelperEnded {
            helper,
            state: HelperEnd::Stopped,
            summary: None,
        };
        let mut before = 2;
        for (cuts, told) in [
            (1, vec![ended, RunStepBody::CutOff]),
            (2, vec![RunStepBody::CutOff]),
            (2, vec![]),
        ] {
            let cut = record(vec![Step::CutOff; cuts], true);
            journal.write(&cut).unwrap();
            let steps = journal.steps().after(before, 99, u64::MAX).unwrap();
            before = steps.last().map_or(before, |step| step.seq);
            let bodies: Vec<_> = steps.into_iter().map(|step| step.body).collect();
            assert_eq!(bodies, told, "{cuts}");
        }
    }

    #[tokio::test]
    async fn steps_a_slow_connection_cannot_carry_at_once_go_in_smaller_batches() {
        let server = FakeHttp::responding(Arc::new(|request: &HttpRequest| {
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            let last = body["steps"].as_array().and_then(|steps| steps.last());
            let after = last.map_or(0, |step| step["seq"].as_u64().unwrap());
            let answer = HttpAnswer::new(200, &json!({"after": after, "full": false}).to_string());
            if request.body.len() > 300_000 {
                answer.delayed(Duration::from_secs(30))
            } else {
                answer
            }
        }))
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let _driving = journal.drive().unwrap().unwrap();
        for _ in 0..40 {
            journal.steps().told(ToldStep {
                agent: None,
                body: RunStepBody::Said {
                    text: StepText::of(&"a".repeat(StepText::MAX_BYTES)),
                },
            });
        }
        // The work is over, so no batch waits for others to go with it.
        let (_leave, leaving) = watch::channel(Some(Instant::now()));
        let mut telling = Telling::new(client_of(&server), &journal, leaving);
        let mut tries = 0;
        while !matches!(telling.tell_steps(&key).await, Told::All) {
            tries += 1;
            assert!(tries < 30, "{:?}", telling.heard);
        }
        assert!(matches!(telling.heard, Heard::Through(40)));
    }

    /// What a server answers a run that tells it all: reports and steps are taken, and what the run
    /// changed when `takes_changes` says so of the number of the try.
    fn telling_to(
        journal: &Journal,
        leaving: watch::Receiver<Option<Instant>>,
        takes_changes: impl Fn(usize) -> bool + Send + Sync + 'static,
    ) -> (FakeHttp, Telling) {
        let tries = AtomicUsize::new(0);
        let server = FakeHttp::responding(Arc::new(move |request: &HttpRequest| {
            if request.path.ends_with("/steps") {
                let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
                let last = body["steps"].as_array().and_then(|steps| steps.last());
                let after = last.map_or(0, |step| step["seq"].as_u64().unwrap());
                return HttpAnswer::new(200, &json!({"after": after, "full": false}).to_string());
            }
            if request.path.ends_with("/changes") {
                let is_taken = takes_changes(tries.fetch_add(1, Ordering::Relaxed) + 1);
                return HttpAnswer::new(if is_taken { 200 } else { 503 }, "{}");
            }
            HttpAnswer::new(200, &json!({"seq": 1, "taken": true}).to_string())
        }))
        .unwrap();
        let telling = Telling {
            // A run whose machine was not named is always due.
            machine: Some(RunMachine {
                id: MachineId::from_bits(7),
                host: "alice-mac".parse().unwrap(),
            }),
            ..Telling::new(client_of(&server), journal, leaving)
        };
        (server, telling)
    }

    #[tokio::test]
    async fn a_change_the_server_missed_is_told_when_the_work_ends_and_is_due_until_it_is_heard() {
        let repository = Repository::new();
        repository.git(&["switch", "-q", "-c", "alice/1-work"]);
        repository.commit("Second");
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let _driving = journal.drive().unwrap().unwrap();
        let record = repository.record();
        journal.write(&record).unwrap();

        // The work of each process ends once the server missed the change.
        for (is_heard, patience) in [(false, 300), (true, 9_000)] {
            let (leave, leaving) = watch::channel(None);
            let (server, telling) = telling_to(&journal, leaving.clone(), move |tries| {
                is_heard && tries > 1
            });
            let told = |request: &&HttpRequest| request.path.ends_with("/changes");
            let missed = async {
                while server.requests().iter().find(told).is_none() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                leave.send_replace(Some(Instant::now() + Duration::from_millis(patience)));
            };
            let telling = async {
                tokio::select! {
                    biased;
                    () = over(leaving) => {}
                    _ = telling.tell() => {}
                }
            };
            tokio::join!(telling, missed);
            if is_heard {
                assert_eq!(server.requests().iter().filter(told).count(), 2);
            }
            assert_eq!(is_due(&journal, &record), !is_heard);
        }
    }

    /// How git answers a process that is to tell what the run changed.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Git {
        Says,
        Fails,
        /// It does not answer while the process waits.
        Hangs,
    }

    #[tokio::test]
    async fn changes_git_does_not_say_as_the_work_ends_are_left_to_the_next_processes_and_not_for_ever()
     {
        use Git::{Fails, Hangs, Says};
        // Of each process: what git does, and whether the run is due after it.
        let cases: [&[(Git, bool)]; 3] = [
            &[(Fails, true), (Says, false)],
            &[(Fails, true), (Fails, true), (Fails, false)],
            &[(Hangs, true), (Hangs, true), (Hangs, false)],
        ];
        for processes in cases {
            let repository = Repository::new();
            repository.git(&["switch", "-q", "-c", "alice/1-work"]);
            repository.commit("Second");
            let dir = tempfile::tempdir().unwrap();
            let key = RunKey::parse("r-0123456789ab").unwrap();
            let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
            let _driving = journal.drive().unwrap().unwrap();
            let record = repository.record();
            journal.write(&record).unwrap();
            for (git, due) in processes {
                let hanging = (*git == Hangs).then(|| repository.hang());
                if *git == Fails {
                    repository.hide(true);
                }
                let (leave, leaving) = watch::channel(None);
                let (server, telling) = telling_to(&journal, leaving.clone(), |_| true);
                let patience = Duration::from_secs(if *git == Hangs { 1 } else { 9 });
                // The work ends while git is waited for.
                let ends = async {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    leave.send_replace(Some(Instant::now() + patience));
                };
                let told = async {
                    tokio::select! {
                        biased;
                        () = over(leaving) => false,
                        _ = telling.tell() => true,
                    }
                };
                let (is_told_in_time, ()) = tokio::join!(told, ends);
                drop(hanging);
                if *git == Fails {
                    repository.hide(false);
                }
                assert!(is_told_in_time, "{processes:?}");
                let told = |request: &HttpRequest| request.path.ends_with("/changes");
                assert_eq!(server.requests().iter().any(told), *git == Says);
                assert_eq!(is_due(&journal, &record), *due, "{processes:?}");
            }
        }
    }

    #[tokio::test]
    async fn a_run_the_server_refused_waits_for_nothing_and_is_not_due_for_what_it_changed() {
        let repository = Repository::new();
        repository.git(&["switch", "-q", "-c", "alice/1-work"]);
        repository.commit("Second");
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let _driving = journal.drive().unwrap().unwrap();
        let record = repository.record();
        journal.write(&record).unwrap();
        let (leave, leaving) = watch::channel(None);
        let (_server, mut telling) = telling_to(&journal, leaving, |_| false);
        while telling.changes.put_off().is_none() {
            telling.tell_work(Some(&record), false).await;
        }
        let refused = LastReport {
            report: report(&record, 1, telling.machine.as_ref()).unwrap(),
            fate: ReportFate::Refused,
        };
        journal.write_report(&refused).unwrap();
        assert!(is_due(&journal, &record));
        telling.tell_work(None, false).await;
        assert_eq!(telling.changes.put_off(), None);
        leave.send_replace(Some(Instant::now()));
        assert!(telling.tell().await);
        assert!(!is_due(&journal, &record));
    }

    #[test]
    fn what_another_process_wrote_of_the_run_meanwhile_is_not_told_again() {
        let dir = tempfile::tempdir().unwrap();
        let journal = || {
            let key = RunKey::parse("r-0123456789ab").unwrap();
            Journal::of(dir.path(), &key, Principal::from_env(&|_| None))
        };
        let begun = record(vec![], true);
        let reviewed = record(vec![Step::Implemented, checked(&[true])], true);
        let (first, second) = (journal(), journal());
        let mut told = Vec::new();
        for (process, record) in [(&first, &begun), (&second, &reviewed), (&first, &reviewed)] {
            let _driving = process.drive().unwrap().unwrap();
            process.write(record).unwrap();
            told.push(process.steps().after(0, 99, u64::MAX).unwrap());
        }
        assert!(told[0].len() < told[1].len(), "{told:?}");
        assert_eq!(told[1], told[2]);
    }

    #[test]
    fn work_the_checks_sent_back_is_on_its_second_round_with_the_tally_that_sent_it_back() {
        let sent_back = record(vec![Step::Implemented, checked(&[true, false, true])], true);
        let report = report(&sent_back, 4, None).unwrap();
        assert_eq!(report.seq, 4);
        assert_eq!(report.standing.state, RunState::Implementing);
        assert_eq!(report.standing.round, 2);
        assert_eq!(report.standing.checks, ChecksTally::new(2, 3).ok());
        assert_eq!(report.reason, None);
        let items: Vec<_> = report.items.all().iter().map(|item| item.item).collect();
        assert_eq!(items, [ItemId(1), ItemId(2)]);
        assert!(
            report
                .items
                .all()
                .iter()
                .all(|item| item.claimed_at.is_some())
        );
    }

    #[test]
    fn a_machine_named_for_the_first_time_is_news_of_a_run_that_goes_on_and_not_of_one_over() {
        let dir = tempfile::tempdir().unwrap();
        let key = RunKey::parse("r-0123456789ab").unwrap();
        let journal = Journal::of(dir.path(), &key, Principal::from_env(&|_| None));
        let _driving = journal.drive().unwrap().unwrap();
        let machine = RunMachine {
            id: MachineId::from_bits(7),
            host: "alice-mac".parse().unwrap(),
        };
        let broken = Step::Failed(Failure::Broken("the disk is full".to_owned()));
        for (step, goes_on) in [(Step::Implemented, true), (broken, false)] {
            let record = record(vec![step], true);
            let unnamed = LastReport {
                fate: ReportFate::Taken,
                ..news(None, &record, None).unwrap()
            };
            journal.write_report(&unnamed).unwrap();
            assert_eq!(is_due(&journal, &record), goes_on);
            let named = news(Some(&unnamed), &record, Some(&machine));
            let named = named.map(|news| (news.report.seq, news.report.machine));
            assert_eq!(named, goes_on.then(|| (2, Some(machine.clone()))));
        }
    }

    #[test]
    fn a_story_the_server_was_not_told_is_news_by_itself() {
        let mut record = record(vec![], true);
        record.publication = Some(attempt("Bills were a cent off.", found()));
        let mut told = news(None, &record, None).unwrap();
        assert!(news(Some(&told), &record, None).is_none());
        let story = told.report.story.take();
        assert!(story.is_some());
        let again = news(Some(&told), &record, None);
        assert_eq!(again.map(|news| news.report.story), Some(story));
    }

    #[test]
    fn what_a_run_took_goes_with_what_else_is_told_of_it_and_is_no_news_alone() {
        let measure = |taken: u64, partial, limit: Option<u64>| Measure {
            taken: taken.into(),
            partial,
            limit: limit.map(Amount::from),
        };
        for (cost, tokens) in [(Some(40), None), (None, Some(7))] {
            let mut record = record(vec![], true);
            let took = Spent::agent(time::Duration::MINUTE, cost.map(Money::from_micros), tokens);
            let run = &record.progress.run;
            record.progress.run = run.after(Step::Implemented, took).unwrap();
            let mut told = news(None, &record, None).unwrap();
            let spending = RunSpending {
                time_ms: measure(60_000, false, Some(3_600_000)),
                cost_micros: measure(cost.unwrap_or_default(), cost.is_none(), None),
                tokens: measure(tokens.unwrap_or_default(), tokens.is_none(), None),
                fixes: measure(0, false, Some(3)),
            };
            assert_eq!(told.report.spending, Some(spending));

            told.report.spending = None;
            assert!(news(Some(&told), &record, None).is_none());

            record.progress.run.mark_agent_in_flight();
            let at_work = news(None, &record, None).unwrap().report.spending;
            assert_eq!(
                at_work,
                Some(spending),
                "an agent at work kept nothing back yet"
            );
        }
    }

    #[test]
    fn a_reason_holds_what_a_program_said_only_where_the_journal_keeps_its_output_out() {
        let broken = || Step::Failed(Failure::Broken("the disk is\nfull".to_owned()));
        let held = || Step::HeldUp("the disk is\nfull".to_owned());
        for (step, safe, state, held_up, reason) in [
            (broken(), true, RunState::Failed, false, "the disk is full"),
            (
                broken(),
                false,
                RunState::Failed,
                false,
                "see its private records",
            ),
            (held(), true, RunState::Checking, true, "the disk is full"),
            (
                held(),
                false,
                RunState::Checking,
                true,
                "see its private records",
            ),
        ] {
            let report = report(&record(vec![Step::Implemented, step], safe), 1, None).unwrap();
            assert_eq!(report.standing.state, state);
            assert_eq!(report.standing.held_up, held_up);
            assert_eq!(report.reason, RunReason::of(reason));
        }
    }
}
