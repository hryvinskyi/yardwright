//! The thread that tells the server of a run: each report until the server has it, and between them
//! the steps, the changes and the pictures.

use std::fmt::Display;
use std::io;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tokio::sync::watch;
use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::run::RunKey;
use yw_domain::run::listener::RunMachine;

use super::super::journal::record::Record;
use super::super::journal::{Journal, LastReport, ReportFate};
use super::LastWord;
use super::changes::ToldChanges;
use super::content::news;
use super::pictures::ToldPictures;
use crate::context::Connection;

/// The pauses before a report the server did not hear is sent again; the last one repeats.
pub(super) const AGAIN: [Duration; 5] = [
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

/// The thread that tells the server.
pub(super) struct Teller {
    /// Until when it may go on once the work is over; none while the work goes on.
    leave: watch::Sender<Option<Instant>>,
    /// The same while the server still waits for pictures, said before `leave` is.
    pictures: watch::Sender<Option<PicturesTime>>,
    /// Ends with whether the server takes reports from here at all.
    thread: Option<JoinHandle<bool>>,
}

/// How the end of the work goes on for pictures.
#[derive(Debug, Clone, Copy)]
struct PicturesTime {
    until: Instant,
    /// Whether the person at the terminal is told.
    is_said: bool,
}

impl Teller {
    pub(super) fn start(connection: &Connection, journal: &Journal) -> io::Result<Self> {
        let client = |options| {
            let client = connection.client.separate(options);
            client.map_err(io::Error::other)
        };
        let files = client(ClientOptions::for_files())?;
        let client = client(ClientOptions::default())?;
        Self::spawn(client, files, connection.machine(), journal)
    }

    /// Tells by `client`, and sends the pictures by `files`, of a run on `machine`.
    fn spawn(
        client: Client,
        files: Client,
        machine: Option<RunMachine>,
        journal: &Journal,
    ) -> io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (leave, leaving) = watch::channel(None);
        let (pictures, for_pictures) = watch::channel(None);
        let telling = Telling {
            machine,
            for_pictures: for_pictures.clone(),
            ..Telling::new(client, files, journal, leaving.clone())
        };
        let ends = all_over(leaving, for_pictures, journal.clone());
        let thread = thread::Builder::new()
            .name("yw-run-reports".to_owned())
            .spawn(move || {
                let heard = runtime.block_on(async {
                    tokio::select! {
                        biased;
                        () = ends => true,
                        heard = telling.tell() => heard,
                    }
                });
                // A name still being looked up would hold the end of the run's work back.
                runtime.shutdown_background();
                heard
            })?;
        Ok(Self {
            leave,
            pictures,
            thread: Some(thread),
        })
    }

    pub(super) fn finish(&mut self, patience: LastWord) -> LastWord {
        let Some(thread) = self.thread.take() else {
            return patience;
        };
        let from = Instant::now();
        self.pictures.send_replace(Some(PicturesTime {
            until: from + patience.pictures,
            is_said: patience.is_said,
        }));
        self.leave.send_replace(Some(from + patience.word));
        match thread.join() {
            Ok(true) => patience.after(from.elapsed()),
            Ok(false) => patience.after(Duration::MAX),
            Err(_) => {
                tracing::debug!("the thread that reports the run ended early");
                patience.after(from.elapsed())
            }
        }
    }
}

impl Drop for Teller {
    fn drop(&mut self) {
        self.finish(LastWord::USUAL);
    }
}

/// Ends when the time given for the last report is over.
async fn over(leaving: watch::Receiver<Option<Instant>>) {
    if let Some(until) = given(leaving).await {
        tokio::time::sleep_until(until.into()).await;
    }
}

/// Ends when the time given for the last report is over, and that for the pictures too where the server
/// still waits for some of them by then.
async fn all_over(
    leaving: watch::Receiver<Option<Instant>>,
    pictures: watch::Receiver<Option<PicturesTime>>,
    journal: Journal,
) {
    over(leaving).await;
    let time = *pictures.borrow();
    if let Some(time) = time
        && journal.wants_pictures()
    {
        tokio::time::sleep_until(time.until.into()).await;
    }
}

/// Ends when half of the time there is for the last report is over: what waits no longer than this
/// leaves the other half to the server.
pub(super) async fn half_over(leaving: watch::Receiver<Option<Instant>>) {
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
    pictures: ToldPictures,
    /// How the end of the work goes on for them, once it is over.
    for_pictures: watch::Receiver<Option<PicturesTime>>,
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
pub(super) enum Told {
    /// There is nothing to tell now.
    All,
    /// There may be more.
    Part,
    /// It did not hear.
    Unheard,
}

impl Telling {
    fn new(
        client: Client,
        files: Client,
        journal: &Journal,
        leaving: watch::Receiver<Option<Instant>>,
    ) -> Self {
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
            pictures: ToldPictures::new(files),
            for_pictures: watch::channel(None).1,
        }
    }

    /// Sends each new report, and when there is none the steps, the changes and the pictures, until the
    /// work is over and the server has them all. Whether the server takes reports from here at all.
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
                keep(&self.journal, &news);
                last = Some(news);
            }
            let Some((record, unsent)) = record.as_ref().zip(
                last.as_mut()
                    .filter(|last| last.fate == ReportFate::Unheard),
            ) else {
                let known = last.as_ref().map(|last| last.fate) == Some(ReportFate::Taken);
                let mut told = self
                    .tell_work(record.as_ref().filter(|_| known), is_leaving)
                    .await;
                if told == Told::All {
                    told = self.tell_pictures(last.as_mut().filter(|_| known)).await;
                }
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
                Ok(answer) if answer.taken => {
                    unsent.fate = ReportFate::Taken;
                    unsent.wanted = answer.wanted;
                }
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
                        // Of a run it refuses to hear of it takes no pictures either.
                        unsent.wanted.clear();
                    }
                    Deaf::ToThisMachine => {
                        self.journal
                            .note(&format!("report_unsupported {}", error.code()));
                        return false;
                    }
                },
            }
            unheard = 0;
            keep(&self.journal, unsent);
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

    /// Sends one of the pictures that the server waits for after it took the report `last`; none
    /// when it took none.
    async fn tell_pictures(&mut self, last: Option<&mut LastReport>) -> Told {
        let Some(last) = last else {
            self.pictures.let_go();
            return Told::All;
        };
        let time = self.for_pictures.clone();
        if time
            .borrow()
            .is_some_and(|time| time.until <= Instant::now())
        {
            return Told::All;
        }
        let say = || {
            let is_said = time.borrow().is_some_and(|time| time.is_said);
            if is_said {
                eprintln!(
                    "Run {} still sends its pictures to the server; that takes a minute at most.",
                    self.journal.key()
                );
            }
        };
        self.pictures
            .tell(&self.journal, last, &self.leaving, say)
            .await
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

    /// Waits until there may be something to tell. Whether the work is over with nothing left
    /// instead: when it `was_leaving` before that was looked at, or nothing was put off.
    async fn nothing_more(&mut self, was_leaving: bool) -> bool {
        let put_off = [self.changes.put_off(), self.pictures.put_off()];
        let put_off = put_off.into_iter().flatten().min();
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

/// Writes down what was said. Lost, it is said again under a later number.
pub(super) fn keep(journal: &Journal, report: &LastReport) {
    if let Err(error) = journal.write_report(report) {
        tracing::debug!(error = %error, "a run's report could not be written down");
    }
}

/// How far a failure to report reaches.
pub(super) enum Deaf {
    /// The same report may be heard a moment later.
    ForNow,
    /// The server refuses this one.
    ToThisReport,
    /// The server takes none from this machine as it is: it keeps no runs, or serves neither this
    /// client nor its sign-in.
    ToThisMachine,
}

impl Deaf {
    pub(super) fn of(error: &ClientError) -> Self {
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
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;
    use yw_client::private_file::Principal;
    use yw_domain::report::MachineId;
    use yw_domain::run::step::{RunStepBody, StepText};
    use yw_fake_endpoints::{FakeHttp, HttpAnswer, HttpRequest};
    use yw_run::{RunKey, Spent, Step, StepSink, ToldStep};

    use super::super::changes::tests::{Repository, client_of};
    use super::super::content::{is_due, report};
    use super::super::pictures::tests::{journal_in, known_by, showing, taken, write_picture};
    use super::*;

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
        let client = client_of(&server);
        let mut telling = Telling::new(client.clone(), client, &journal, leaving);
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
            ..Telling::new(client_of(&server), client_of(&server), journal, leaving)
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
            wanted: Vec::new(),
        };
        journal.write_report(&refused).unwrap();
        assert!(is_due(&journal, &record));
        telling.tell_work(None, false).await;
        assert_eq!(telling.changes.put_off(), None);
        leave.send_replace(Some(Instant::now()));
        assert!(telling.tell().await);
        assert!(!is_due(&journal, &record));
    }

    /// A run on the machine of [`telling_to`] that published a story with two pictures, which are both
    /// here.
    fn pictured(repository: &Repository, journal: &Journal) -> Record {
        write_picture(journal, "before", "before");
        write_picture(journal, "after", "after");
        showing(repository.record(), "before", "after")
    }

    /// What was asked of the run itself and of its pictures, in order.
    fn told_of(server: &FakeHttp) -> Vec<String> {
        let requests = server.requests();
        let last = requests
            .iter()
            .map(|request| request.path.rsplit('/').next().unwrap());
        last.filter(|last| !["steps", "changes"].contains(last))
            .map(str::to_owned)
            .collect()
    }

    #[tokio::test]
    async fn pictures_follow_the_report_that_names_them_and_a_new_state_goes_between_two_of_them() {
        let repository = Repository::new();
        let dir = tempfile::tempdir().unwrap();
        let journal = journal_in(dir.path());
        let _driving = journal.drive().unwrap().unwrap();
        let record = pictured(&repository, &journal);
        journal.write(&record).unwrap();
        let mut later = record.clone();
        let run = &record.progress.run;
        later.progress.run = run.after(Step::Implemented, Spent::default()).unwrap();

        let (before, after) = (known_by("before"), known_by("after"));
        let (first, both) = (before.to_string(), json!([before, after]));
        let (working, state) = (journal.clone(), later.clone());
        let is_sent = AtomicUsize::new(0);
        let server = FakeHttp::responding(Arc::new(move |request: &HttpRequest| {
            if request.path.ends_with(&first) {
                is_sent.store(1, Ordering::Relaxed);
                working.write(&state).unwrap();
            }
            if request.path.contains("/pictures/") {
                return HttpAnswer::new(204, "");
            }
            let wanted = if is_sent.load(Ordering::Relaxed) == 0 {
                both.clone()
            } else {
                json!([after])
            };
            let answer = json!({
                "seq": 1, "taken": true, "after": 9, "full": true, "wanted": wanted,
            });
            HttpAnswer::new(200, &answer.to_string())
        }))
        .unwrap();
        let (_leave, leaving) = watch::channel(Some(Instant::now()));
        let client = client_of(&server);
        let telling = Telling::new(client.clone(), client, &journal, leaving);
        assert!(telling.tell().await);
        let run = "r-0123456789ab".to_owned();
        let expected = [
            run.clone(),
            known_by("before").to_string(),
            run,
            known_by("after").to_string(),
        ];
        assert_eq!(told_of(&server), expected);
        assert_eq!(journal.last_report().unwrap().wanted, []);
    }

    #[tokio::test]
    async fn a_picture_the_server_could_not_take_is_sent_again_while_the_work_goes_on() {
        let repository = Repository::new();
        let dir = tempfile::tempdir().unwrap();
        let journal = journal_in(dir.path());
        let _driving = journal.drive().unwrap().unwrap();
        let record = pictured(&repository, &journal);
        journal.write(&record).unwrap();
        journal.write_report(&taken(&record, &["after"])).unwrap();
        let (leave, leaving) = watch::channel(None);
        let is_refused = AtomicUsize::new(0);
        let server = FakeHttp::responding(Arc::new(move |request: &HttpRequest| {
            if !request.path.contains("/pictures/") {
                let answer = json!({"seq": 1, "taken": true, "after": 9, "full": true});
                return HttpAnswer::new(200, &answer.to_string());
            }
            if is_refused.swap(1, Ordering::Relaxed) == 0 {
                let busy = json!({"error": {"code": "too_many_uploads", "message": "Later."}});
                return HttpAnswer::new(503, &busy.to_string());
            }
            // It came again with nothing new to tell: that is all this work was for.
            leave.send_replace(Some(Instant::now()));
            HttpAnswer::new(204, "")
        }))
        .unwrap();
        let client = client_of(&server);
        let telling = Telling::new(client.clone(), client, &journal, leaving).tell();
        let heard = tokio::time::timeout(Duration::from_secs(30), telling).await;
        assert_eq!(heard, Ok(true));
        assert!(!journal.wants_pictures());
    }

    #[tokio::test]
    async fn a_run_whose_report_the_server_refused_has_no_picture_to_send() {
        let repository = Repository::new();
        let dir = tempfile::tempdir().unwrap();
        let journal = journal_in(dir.path());
        let _driving = journal.drive().unwrap().unwrap();
        let mut record = pictured(&repository, &journal);
        journal.write_report(&taken(&record, &["after"])).unwrap();
        let run = &record.progress.run;
        record.progress.run = run.after(Step::Implemented, Spent::default()).unwrap();
        journal.write(&record).unwrap();
        let refusal = json!({"error": {"code": "invalid_request", "message": "No."}});
        let server = FakeHttp::start(HttpAnswer::new(422, &refusal.to_string())).unwrap();
        let (_leave, leaving) = watch::channel(Some(Instant::now()));
        let client = client_of(&server);
        let telling = Telling::new(client.clone(), client, &journal, leaving);
        assert!(telling.tell().await);
        assert_eq!(told_of(&server), ["r-0123456789ab"]);
        assert!(!journal.wants_pictures());
    }

    #[tokio::test]
    async fn with_no_time_for_pictures_the_rest_is_told_and_none_is_sent() {
        let repository = Repository::new();
        let dir = tempfile::tempdir().unwrap();
        let journal = journal_in(dir.path());
        let _driving = journal.drive().unwrap().unwrap();
        let mut record = pictured(&repository, &journal);
        journal.write_report(&taken(&record, &["after"])).unwrap();
        let run = &record.progress.run;
        record.progress.run = run.after(Step::Implemented, Spent::default()).unwrap();
        journal.write(&record).unwrap();
        let answer = json!({
            "seq": 2, "taken": true, "after": 9, "full": true, "wanted": [known_by("after")],
        });
        let server = FakeHttp::start(HttpAnswer::new(200, &answer.to_string())).unwrap();
        let (_leave, leaving) = watch::channel(Some(Instant::now()));
        let no_time = PicturesTime {
            until: Instant::now(),
            is_said: false,
        };
        let client = client_of(&server);
        let telling = Telling {
            for_pictures: watch::channel(Some(no_time)).1,
            ..Telling::new(client.clone(), client, &journal, leaving)
        };
        assert!(telling.tell().await);
        assert_eq!(told_of(&server), ["r-0123456789ab"]);
        assert!(journal.wants_pictures());
    }

    #[test]
    fn the_end_of_the_work_waits_longer_for_the_pictures_and_no_longer_than_it_may() {
        let word = Duration::from_millis(20);
        // How long the pictures may take, how long the server does, and whether the picture is still
        // wanted then.
        for (most, answers_after, is_wanted) in [
            (Duration::from_secs(60), Duration::from_millis(200), false),
            (word, Duration::from_secs(60), true),
        ] {
            let repository = Repository::new();
            let dir = tempfile::tempdir().unwrap();
            let journal = journal_in(dir.path());
            let _driving = journal.drive().unwrap().unwrap();
            let record = pictured(&repository, &journal);
            journal.write(&record).unwrap();
            journal.write_report(&taken(&record, &["after"])).unwrap();
            let server = FakeHttp::responding(Arc::new(move |request: &HttpRequest| {
                if request.path.contains("/pictures/") {
                    return HttpAnswer::new(204, "").delayed(answers_after);
                }
                let answer = json!({"seq": 1, "taken": true, "after": 9, "full": true});
                HttpAnswer::new(200, &answer.to_string())
            }))
            .unwrap();
            let client = client_of(&server);
            let mut teller = Teller::spawn(client.clone(), client, None, &journal).unwrap();
            let from = Instant::now();
            teller.finish(LastWord {
                word,
                pictures: most,
                is_said: false,
            });
            assert_eq!(journal.wants_pictures(), is_wanted);
            assert!(from.elapsed() < Duration::from_secs(30));
        }
    }
}
