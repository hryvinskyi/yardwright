//! What a run did, step by step, as this machine keeps it for the server: in a file of the run's
//! directory that only its user reads, written by the one process that holds the run.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use time::OffsetDateTime;
use tokio::sync::watch;

use yw_domain::run::step::{HelperEnd, RunStep, RunStepBody, StepId, StepLine, StepText};
use yw_domain::run::{KeptSteps, RunState};
use yw_run::{Expect, Run, State, StepSink, ToldStep};

use super::journal::record::Record;

const STEPS: &str = "steps.jsonl";
const HEARD: &str = "steps.heard";

/// The steps of one run, each a line of its file under the number the server takes it by.
#[derive(Debug)]
pub struct StepLog {
    file: PathBuf,
    /// Holds how long the file was when the server had heard all of it.
    heard: PathBuf,
    held: Mutex<Held>,
    /// The number of the last step written.
    last: watch::Sender<u64>,
}

/// What the process at the run's work has of the file.
#[derive(Debug)]
enum Held {
    /// Another process may hold the run: nothing is written.
    No,
    /// It holds the run, and has not needed the file yet.
    Unopened,
    /// The file, as this process goes on with it.
    Open(Lines),
}

/// The whole lines of the file.
#[derive(Debug)]
struct Lines {
    file: File,
    /// The number of each step and where its line begins.
    begins: Vec<(u64, u64)>,
    /// Where the last line ends.
    end: u64,
    /// How many of them an earlier process wrote.
    earlier: usize,
    /// The number of the last step.
    last: u64,
    /// The text of all of them, in bytes.
    weight: u64,
    /// Some steps before the next one were not written.
    missed: bool,
    /// The helpers nobody told the end of, each with the helper that started it.
    helpers: BTreeMap<StepId, Option<StepId>>,
}

impl StepLog {
    /// The steps of the run kept in the directory `dir`.
    pub fn of(dir: &Path) -> Self {
        Self {
            file: dir.join(STEPS),
            heard: dir.join(HEARD),
            held: Mutex::new(Held::No),
            last: watch::Sender::new(0),
        }
    }

    /// Lets this process write, which holds the run now. When the one before it was `cut_off` at its
    /// work, what that one did not write is told as lost.
    pub fn hold(&self, cut_off: bool) {
        *self.held() = Held::Unopened;
        if cut_off && fs::metadata(&self.file).is_ok_and(|file| file.len() > 0) {
            let mut steps = self.helpers_left();
            steps.push(ToldStep {
                agent: None,
                body: RunStepBody::Lost,
            });
            self.add(steps);
        }
    }

    /// Writes nothing more: another process may hold the run next.
    pub fn release(&self) {
        *self.held() = Held::No;
    }

    /// Writes what the run came to since it was `before`. The program of the agent that worked until
    /// then is over, and the helpers it left at work are over with it.
    pub fn follow(&self, before: Option<&Record>, now: &Record) {
        let own = own_steps(before, now);
        if !own.is_empty() {
            let mut steps = self.helpers_left();
            steps.extend(own);
            self.add(steps);
        }
    }

    /// The end of each helper nobody told the end of.
    fn helpers_left(&self) -> Vec<ToldStep> {
        let left = self.lines(|lines| {
            let left = lines.helpers.iter().map(|(helper, caller)| ToldStep {
                agent: caller.clone(),
                body: RunStepBody::HelperEnded {
                    helper: helper.clone(),
                    state: HelperEnd::Stopped,
                    summary: None,
                },
            });
            Ok(left.collect())
        });
        left.unwrap_or_default()
    }

    /// The number of the last step each time more of them are written; 0 before the first is read
    /// or written.
    pub fn written(&self) -> watch::Receiver<u64> {
        self.last.subscribe()
    }

    /// Whether the server has yet to hear some of the steps.
    pub fn is_due(&self) -> bool {
        let length = fs::metadata(&self.file).map_or(0, |file| file.len());
        let heard = fs::read_to_string(&self.heard).ok();
        length != heard.and_then(|heard| heard.parse().ok()).unwrap_or(0)
    }

    /// Notes that the server needs to hear none of the steps written so far.
    ///
    /// # Errors
    /// An [`io::Error`] when it cannot be written.
    pub fn all_heard(&self) -> io::Result<()> {
        let Some(length) = self.lines(|lines| Ok(Some(lines.end)))? else {
            return Ok(());
        };
        let mut file = private(&self.heard)?;
        file.set_len(0)?;
        io::Write::write_all(&mut file, length.to_string().as_bytes())
    }

    /// Goes on from the step `after`, the last one the server has: when the file lost the end of
    /// what an earlier process wrote, what this one wrote is numbered after it.
    ///
    /// # Errors
    /// An [`io::Error`] when the file cannot be read or written.
    pub fn go_on_after(&self, after: u64) -> io::Result<()> {
        let result = self.lines(|lines| lines.go_on_after(after));
        self.tell_last();
        result
    }

    /// The steps after the step `after`, up to `most` of them and `most_bytes` of their lines, but
    /// one at least when there is any.
    ///
    /// # Errors
    /// An [`io::Error`] when the file cannot be read.
    pub fn after(&self, after: u64, most: usize, most_bytes: u64) -> io::Result<Vec<RunStep>> {
        self.lines(|lines| {
            let from = lines.begins.partition_point(|(seq, _)| *seq <= after);
            let start = lines.start_of(from);
            let mut to = (from + 1).min(lines.begins.len());
            while to < lines.begins.len()
                && to - from < most
                && lines.start_of(to + 1) - start <= most_bytes
            {
                to += 1;
            }
            lines.read(from, to)
        })
    }

    fn add(&self, steps: Vec<ToldStep>) {
        let added = self.lines(|lines| {
            let now = OffsetDateTime::now_utc();
            steps.into_iter().try_for_each(|step| lines.add(now, step))
        });
        if let Err(error) = added {
            tracing::debug!(%error, "a run's steps could not be written");
        }
        self.tell_last();
    }

    fn tell_last(&self) {
        let last = match &*self.held() {
            Held::Open(lines) => lines.last,
            Held::No | Held::Unopened => return,
        };
        self.last.send_if_modified(|told| {
            let more = *told != last;
            *told = last;
            more
        });
    }

    /// Has `work` done on the lines, when this process holds the run; nothing otherwise.
    fn lines<T: Default>(&self, work: impl FnOnce(&mut Lines) -> io::Result<T>) -> io::Result<T> {
        let mut held = self.held();
        if matches!(*held, Held::Unopened) {
            *held = Held::Open(Lines::of(private(&self.file)?)?);
        }
        match &mut *held {
            Held::Open(lines) => work(lines),
            Held::No | Held::Unopened => Ok(T::default()),
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl StepSink for StepLog {
    fn told(&self, step: ToldStep) {
        self.add(vec![step]);
    }
}

impl Lines {
    /// The whole lines of `file`. What follows them, which a process cut off while it wrote left
    /// behind, is cut away.
    fn of(file: File) -> io::Result<Self> {
        let mut lines = Self {
            file,
            begins: Vec::new(),
            end: 0,
            earlier: 0,
            last: 0,
            weight: 0,
            missed: false,
            helpers: BTreeMap::new(),
        };
        let length = lines.file.metadata()?.len();
        let mut text = vec![0; usize::try_from(length).map_err(io::Error::other)?];
        lines.file.read_exact_at(&mut text, 0)?;
        for line in text.split_inclusive(|byte| *byte == b'\n') {
            let step = serde_json::from_slice::<RunStep>(line).ok();
            let Some(step) = step.filter(|step| line.ends_with(b"\n") && step.seq > lines.last)
            else {
                break;
            };
            lines.count(&step, line.len());
        }
        if lines.end < length {
            lines.file.set_len(lines.end)?;
        }
        lines.earlier = lines.begins.len();
        Ok(lines)
    }

    /// Writes `step` under the next number, with what was missed before it told as lost. One that
    /// goes past the most the server keeps is the last: it tells the server that there was more.
    fn add(&mut self, at: OffsetDateTime, step: ToldStep) -> io::Result<()> {
        if self.missed && step.body != RunStepBody::Lost {
            self.write(at, None, RunStepBody::Lost)?;
        }
        self.write(at, step.agent, step.body)?;
        self.missed = false;
        Ok(())
    }

    fn write(
        &mut self,
        at: OffsetDateTime,
        agent: Option<StepId>,
        body: RunStepBody,
    ) -> io::Result<()> {
        if self.last > KeptSteps::MAX_STEPS || self.weight > KeptSteps::MAX_WEIGHT {
            return Ok(());
        }
        let step = RunStep {
            seq: self.last + 1,
            at,
            agent,
            body,
        };
        let mut line = serde_json::to_vec(&step).map_err(io::Error::other)?;
        line.push(b'\n');
        if let Err(error) = self.file.write_all_at(&line, self.end) {
            self.missed = true;
            // What did get written of the line would be read as a part of the next one.
            let _ = self.file.set_len(self.end);
            return Err(error);
        }
        self.count(&step, line.len());
        Ok(())
    }

    fn count(&mut self, step: &RunStep, length: usize) {
        self.begins.push((step.seq, self.end));
        self.end += u64::try_from(length).unwrap_or(u64::MAX);
        self.last = step.seq;
        self.weight = self.weight.saturating_add(step.weight());
        match &step.body {
            RunStepBody::HelperStarted { helper, .. } => {
                self.helpers.insert(helper.clone(), step.agent.clone());
            }
            RunStepBody::HelperEnded { helper, .. } => {
                self.helpers.remove(helper);
            }
            _ => {}
        }
    }

    fn start_of(&self, line: usize) -> u64 {
        self.begins.get(line).map_or(self.end, |(_, start)| *start)
    }

    fn read(&self, from: usize, to: usize) -> io::Result<Vec<RunStep>> {
        let start = self.start_of(from);
        let length = usize::try_from(self.start_of(to) - start).map_err(io::Error::other)?;
        let mut text = vec![0; length];
        self.file.read_exact_at(&mut text, start)?;
        text.split_inclusive(|byte| *byte == b'\n')
            .map(|line| serde_json::from_slice(line).map_err(io::Error::from))
            .collect()
    }

    fn go_on_after(&mut self, after: u64) -> io::Result<()> {
        let (earlier, _) = self.begins.split_at(self.earlier);
        if after <= earlier.last().map_or(0, |(seq, _)| *seq) {
            return Ok(());
        }
        let own = self.read(self.earlier, self.begins.len())?;
        self.weight -= own.iter().map(RunStep::weight).sum::<u64>();
        self.end = self.start_of(self.earlier);
        self.begins.truncate(self.earlier);
        self.file.set_len(self.end)?;
        self.last = after;
        self.missed = true;
        own.into_iter().try_for_each(|step| {
            let told = ToldStep {
                agent: step.agent,
                body: step.body,
            };
            self.add(step.at, told)
        })
    }
}

fn private(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
}

/// The steps the run itself took from `before` to `now`: what its checks said, what the person who
/// runs it said, where it stands, what its agent asked that person, and that the agent ended before
/// its answer.
fn own_steps(before: Option<&Record>, now: &Record) -> Vec<ToldStep> {
    let (was, is) = (before.map(|record| &record.progress.run), &now.progress.run);
    let mut steps = Vec::new();
    if let Some(checks) = is
        .last_checks()
        .filter(|checks| was.and_then(Run::last_checks) != Some(checks))
    {
        steps.extend(checks.all().iter().filter_map(|check| {
            Some(RunStepBody::Checked {
                name: StepLine::of(&check.name)?,
                passed: check.passed,
                had_to_fail: check.expect == Expect::Fail,
                output: StepText::of(&check.output),
                whole: check.whole,
            })
        }));
    }
    let said = is.heard().iter().chain(is.told());
    steps.extend(
        said.filter(|said| !was.is_some_and(|was| was.knows(&said.key)))
            .map(|said| RunStepBody::Told {
                text: StepText::of(said.text.as_str()),
            }),
    );
    if was.is_some_and(|was| has_done_its_turn(was, is)) {
        let reply = StepText::said(&now.progress.reply);
        steps.extend(reply.map(|text| RunStepBody::Said { text }));
    }
    let stands = |run: &Run| (run.state().plain(), run.fixes().saturating_add(1));
    let (state, round) = stands(is);
    if was.map(stands) != Some((state, round)) {
        steps.push(RunStepBody::Entered {
            state,
            round,
            program: program(state, now),
        });
        if let State::WaitingForAnswer(questions) = is.state() {
            steps.extend(questions.all().iter().map(|question| RunStepBody::Asked {
                text: StepText::of(&question.to_string()),
            }));
        }
    } else if was.is_some_and(|was| is.cuts() > was.cuts()) {
        steps.push(RunStepBody::CutOff);
    }
    let told = |body| ToldStep { agent: None, body };
    steps.into_iter().map(told).collect()
}

/// Whether the agent at work in `was` said what it did, and asked nothing: its work is checked in
/// `is`, or it left the pull request as it was.
fn has_done_its_turn(was: &Run, is: &Run) -> bool {
    matches!(was.state(), State::Implementing(_))
        && match is.state() {
            State::Checking => true,
            State::WaitingForPerson(_) => is.unfinished().is_none(),
            _ => false,
        }
}

/// The program at work in `state`.
fn program(state: RunState, record: &Record) -> Option<StepLine> {
    let policy = record.policy.as_ref()?;
    match state {
        RunState::Implementing => StepLine::of(&policy.implementer),
        RunState::Reviewing => StepLine::of(&policy.reviewer),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn said(text: &str) -> ToldStep {
        let text = StepText::of(text);
        ToldStep {
            agent: None,
            body: RunStepBody::Said { text },
        }
    }

    /// The log of the run in `dir`, held by a process that writes `texts` to it.
    fn held(dir: &TempDir, texts: &[&str]) -> StepLog {
        let log = StepLog::of(dir.path());
        log.hold(false);
        texts.iter().for_each(|text| log.told(said(text)));
        log
    }

    /// The steps after `after`, each as its number and what was said, or nothing for a lost one.
    fn read(log: &StepLog, after: u64, most: usize, most_bytes: u64) -> Vec<(u64, String)> {
        let steps = log.after(after, most, most_bytes).unwrap();
        let words = steps.into_iter().map(|step| match step.body {
            RunStepBody::Said { text } => (step.seq, text.start().to_owned()),
            RunStepBody::Lost => (step.seq, String::new()),
            other => panic!("{other:?}"),
        });
        words.collect()
    }

    fn numbered(steps: &[(u64, &str)]) -> Vec<(u64, String)> {
        let owned = |(seq, text): &(u64, &str)| (*seq, (*text).to_owned());
        steps.iter().map(owned).collect()
    }

    #[test]
    fn a_batch_ends_at_the_most_steps_or_bytes_but_holds_one_step_however_long() {
        let dir = TempDir::new().unwrap();
        let log = held(&dir, &["a", "b", "c"]);
        let text = fs::read_to_string(dir.path().join(STEPS)).unwrap();
        let two = u64::try_from(text.match_indices('\n').nth(1).unwrap().0 + 1).unwrap();
        for (after, most, most_bytes, numbers) in [
            (0, 2, two * 2, &[1, 2][..]),
            (0, 3, two, &[1, 2]),
            (0, 3, two - 1, &[1]),
            (1, 3, 1, &[2]),
            (3, 3, two, &[]),
        ] {
            let steps = read(&log, after, most, most_bytes);
            let told: Vec<_> = steps.iter().map(|(seq, _)| *seq).collect();
            assert_eq!(told, numbers, "{after} {most} {most_bytes}");
        }
    }

    #[test]
    fn what_this_process_wrote_goes_after_the_servers_last_when_the_file_lost_its_end() {
        let dir = TempDir::new().unwrap();
        held(&dir, &["a", "b"]).release();
        let log = held(&dir, &["d"]);
        log.go_on_after(2).unwrap();
        let mut steps = numbered(&[(1, "a"), (2, "b"), (3, "d")]);
        assert_eq!(read(&log, 0, 9, 9999), steps);
        log.go_on_after(3).unwrap();
        log.told(said("e"));
        steps.truncate(2);
        steps.extend(numbered(&[(4, ""), (5, "d"), (6, "e")]));
        assert_eq!(read(&log, 0, 9, 9999), steps);
        log.release();
        assert_eq!(read(&held(&dir, &[]), 0, 9, 9999), steps);
    }

    #[test]
    fn the_first_step_past_the_most_the_server_keeps_is_the_last_one_written() {
        let dir = TempDir::new().unwrap();
        let mut last = held(&dir, &["a"]).after(0, 1, 1).unwrap().remove(0);
        last.seq = KeptSteps::MAX_STEPS;
        let line = serde_json::to_string(&last).unwrap() + "\n";
        fs::write(dir.path().join(STEPS), line).unwrap();
        let log = held(&dir, &["b", "c"]);
        let past = KeptSteps::MAX_STEPS + 1;
        let end = numbered(&[(KeptSteps::MAX_STEPS, "a"), (past, "b")]);
        assert_eq!(read(&log, 0, 9, 9999), end);
    }

    #[test]
    fn a_helper_at_work_when_its_run_was_cut_off_is_told_as_stopped() {
        let dir = TempDir::new().unwrap();
        let log = held(&dir, &["a"]);
        let id = |name: &str| StepId::try_from(name.to_owned()).unwrap();
        let line = |text: &str| StepLine::of(text).unwrap();
        for (helper, caller) in [("h-1", None), ("h-2", Some("h-1")), ("h-3", None)] {
            log.told(ToldStep {
                agent: caller.map(id),
                body: RunStepBody::HelperStarted {
                    helper: id(helper),
                    call: None,
                    role: line("Explore"),
                    title: line("Find the rounding"),
                    task: StepText::of("Name the file."),
                },
            });
        }
        let ended = |helper: &str, state| RunStepBody::HelperEnded {
            helper: id(helper),
            state,
            summary: None,
        };
        log.told(ToldStep {
            agent: None,
            body: ended("h-3", HelperEnd::Done),
        });
        log.release();

        log.hold(true);
        let told: Vec<_> = (log.after(5, 9, 9999).unwrap().into_iter())
            .map(|step| (step.agent, step.body))
            .collect();
        let stopped = [
            (None, ended("h-1", HelperEnd::Stopped)),
            (Some(id("h-1")), ended("h-2", HelperEnd::Stopped)),
            (None, RunStepBody::Lost),
        ];
        assert_eq!(told, stopped);
    }

    #[test]
    fn nobody_writes_who_does_not_hold_the_run() {
        let dir = TempDir::new().unwrap();
        let log = held(&dir, &["a"]);
        log.release();
        log.told(said("b"));
        assert_eq!(read(&held(&dir, &[]), 0, 9, 9999), numbered(&[(1, "a")]));
    }
}
