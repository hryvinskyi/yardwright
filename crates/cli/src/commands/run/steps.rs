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

use yw_domain::run::KeptSteps;
use yw_domain::run::sessions::{RunSessions, SessionNumber};
use yw_domain::run::step::{HelperEnd, RunStep, RunStepBody, StepId};
use yw_domain::run::turns::TurnNumber;
use yw_run::{StepSink, ToldStep};

use super::journal::record::Record;

mod own;

use own::{OwnStep, own_steps};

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
    /// It holds the run, and has not needed the file yet. The run was written down since in this
    /// session; `None` before that.
    Unopened(Option<SessionNumber>),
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
    /// The session the next steps belong to: that of the last one, until the run is written down.
    session: SessionNumber,
    /// The text of all of them, in bytes.
    weight: u64,
    /// Some steps before the next one were not written.
    missed: bool,
    /// The helpers nobody told the end of, each with the helper that started it.
    helpers: BTreeMap<StepId, Option<StepId>>,
}

/// A step before it has its number and its time.
struct ToWrite {
    /// The helper that did it; `None` for the agent the program was started for, and for the run.
    agent: Option<StepId>,
    /// The turn of the agent that ended with it.
    turn: Option<TurnNumber>,
    body: RunStepBody,
}

impl ToWrite {
    /// One that an agent's program told of.
    fn told(ToldStep { agent, body }: ToldStep) -> Self {
        Self {
            agent,
            turn: None,
            body,
        }
    }

    /// One of the run itself.
    fn own(OwnStep { body, turn }: OwnStep) -> Self {
        Self {
            agent: None,
            turn,
            body,
        }
    }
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
        *self.held() = Held::Unopened(None);
        if cut_off && fs::metadata(&self.file).is_ok_and(|file| file.len() > 0) {
            let lost = ToWrite::own(OwnStep::of(RunStepBody::Lost));
            self.add(self.helpers_left().into_iter().chain([lost]));
        }
    }

    /// Writes nothing more: another process may hold the run next.
    pub fn release(&self) {
        *self.held() = Held::No;
    }

    /// Writes what the run came to since it was `before`. The program of the agent that worked until
    /// then is over once the run has something to tell or goes on in another session, and the helpers it
    /// left at work are over with it, in the session they worked in. What is told from here on belongs to
    /// the session the run works in `now`.
    pub fn follow(&self, before: Option<&Record>, now: &Record) {
        let own = own_steps(before, now);
        let session = session_of(now);
        if !own.is_empty() || before.is_some_and(|before| session_of(before) != session) {
            self.add(self.helpers_left());
        }
        match &mut *self.held() {
            Held::No => {}
            Held::Unopened(written) => *written = Some(session),
            Held::Open(lines) => lines.session = session,
        }
        if !own.is_empty() {
            self.add(own.into_iter().map(ToWrite::own));
        }
    }

    /// The end of each helper nobody told the end of.
    fn helpers_left(&self) -> Vec<ToWrite> {
        let left = self.lines(|lines| {
            let left = lines.helpers.iter().map(|(helper, caller)| {
                ToWrite::told(ToldStep {
                    agent: caller.clone(),
                    body: RunStepBody::HelperEnded {
                        helper: helper.clone(),
                        state: HelperEnd::Stopped,
                        summary: None,
                    },
                })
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

    fn add(&self, steps: impl IntoIterator<Item = ToWrite>) {
        let added = self.lines(|lines| {
            let now = OffsetDateTime::now_utc();
            let session = lines.session;
            let mut steps = steps.into_iter();
            steps.try_for_each(|step| lines.add(now, session, step))
        });
        if let Err(error) = added {
            tracing::debug!(%error, "a run's steps could not be written");
        }
        self.tell_last();
    }

    fn tell_last(&self) {
        let last = match &*self.held() {
            Held::Open(lines) => lines.last,
            Held::No | Held::Unopened(_) => return,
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
        if let Held::Unopened(session) = *held {
            let mut lines = Lines::of(private(&self.file)?)?;
            lines.session = session.unwrap_or(lines.session);
            *held = Held::Open(lines);
        }
        match &mut *held {
            Held::Open(lines) => work(lines),
            Held::No | Held::Unopened(_) => Ok(T::default()),
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The session that the run of `record` works in.
fn session_of(record: &Record) -> SessionNumber {
    let sessions = record.progress.sessions.as_ref();
    sessions.map_or(SessionNumber::FIRST, RunSessions::current)
}

impl StepSink for StepLog {
    fn told(&self, step: ToldStep) {
        self.add([ToWrite::told(step)]);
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
            session: SessionNumber::FIRST,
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
            lines.session = step.in_session();
        }
        if lines.end < length {
            lines.file.set_len(lines.end)?;
        }
        lines.earlier = lines.begins.len();
        Ok(lines)
    }

    /// Writes `step` of `session` under the next number, with what was missed before it told as lost.
    /// One that goes past the most the server keeps is the last: it tells the server that there was
    /// more.
    fn add(&mut self, at: OffsetDateTime, session: SessionNumber, step: ToWrite) -> io::Result<()> {
        if self.missed && step.body != RunStepBody::Lost {
            let lost = ToWrite::own(OwnStep::of(RunStepBody::Lost));
            self.write(at, session, lost)?;
        }
        self.write(at, session, step)?;
        self.missed = false;
        Ok(())
    }

    fn write(
        &mut self,
        at: OffsetDateTime,
        session: SessionNumber,
        ToWrite { agent, turn, body }: ToWrite,
    ) -> io::Result<()> {
        if self.last > KeptSteps::MAX_STEPS || self.weight > KeptSteps::MAX_WEIGHT {
            return Ok(());
        }
        let step = RunStep {
            seq: self.last + 1,
            at,
            agent,
            session: (session != SessionNumber::FIRST).then_some(session),
            turn,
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
            RunStepBody::Entered { .. }
            | RunStepBody::Said { .. }
            | RunStepBody::Thought { .. }
            | RunStepBody::Planned { .. }
            | RunStepBody::Called { .. }
            | RunStepBody::Answered { .. }
            | RunStepBody::Edited { .. }
            | RunStepBody::Checked { .. }
            | RunStepBody::Asked { .. }
            | RunStepBody::Told { .. }
            | RunStepBody::NotReviewed { .. }
            | RunStepBody::WentBack { .. }
            | RunStepBody::CutOff
            | RunStepBody::Lost => {}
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
            let session = step.in_session();
            let again = ToWrite {
                agent: step.agent,
                turn: step.turn,
                body: step.body,
            };
            self.add(step.at, session, again)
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

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use yw_domain::run::step::{StepLine, StepText};
    use yw_domain::run::turns::TurnNumber;
    use yw_run::Step;

    use super::*;
    use crate::commands::run::sample::{after_turns, in_session, record};

    /// The session each of the steps after `after` names.
    fn sessions(log: &StepLog, after: u64) -> Vec<Option<u32>> {
        let steps = log.after(after, 99, u64::MAX).unwrap();
        let named = steps.iter().map(|step| step.session);
        named
            .map(|session| session.map(SessionNumber::get))
            .collect()
    }

    /// Has `log` hear that its run was written down in the session `current`, and nothing else new.
    fn works_in(log: &StepLog, current: u32) {
        let written = in_session(record(vec![], true), current, 40);
        log.follow(Some(&written), &written);
    }

    fn helper(name: &str) -> ToldStep {
        let line = |text: &str| StepLine::of(text).unwrap();
        ToldStep {
            agent: None,
            body: RunStepBody::HelperStarted {
                helper: StepId::parse(name).unwrap(),
                call: None,
                role: line("Explore"),
                title: line("Find the rounding"),
                task: StepText::of("Name the file."),
            },
        }
    }

    fn said(text: &str) -> ToldStep {
        let text = StepText::of(text);
        ToldStep {
            agent: None,
            body: RunStepBody::Said { text, review: None },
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
            RunStepBody::Said { text, .. } => (step.seq, text.start().to_owned()),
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
    fn a_step_keeps_the_turn_that_ended_with_it_when_it_is_numbered_anew() {
        let dir = TempDir::new().unwrap();
        let log = held(&dir, &[]);
        let at_work = record(vec![], true);
        let ended = after_turns(at_work.clone(), &[(1, "Did one.")]);
        log.follow(Some(&at_work), &ended);
        log.go_on_after(5).unwrap();
        let steps = log.after(5, 9, 9999).unwrap();
        let turns = steps.iter().map(|step| step.turn.map(TurnNumber::get));
        assert_eq!(turns.collect::<Vec<_>>(), [None, Some(1)], "{steps:?}");
    }

    #[test]
    fn a_step_names_the_session_its_run_was_last_written_down_in_unless_that_is_the_first() {
        let dir = TempDir::new().unwrap();
        let log = held(&dir, &["a"]);
        works_in(&log, 2);
        log.told(said("b"));
        works_in(&log, 1);
        log.told(said("c"));
        log.release();
        // The next process hears of the session before it needs the file.
        log.hold(false);
        works_in(&log, 2);
        log.told(said("d"));
        assert_eq!(sessions(&log, 0), [None, Some(2), None, Some(2)]);
    }

    #[test]
    fn a_helper_ends_in_the_session_it_was_left_in_when_its_run_goes_on_in_another() {
        // Whether the run itself has something to tell by then or not.
        for (came_to, ended) in [
            (vec![Step::Implemented], &[None, Some(2)][..]),
            (vec![], &[None]),
        ] {
            let dir = TempDir::new().unwrap();
            let log = held(&dir, &[]);
            log.told(helper("h-1"));
            let before = in_session(record(vec![], true), 1, 40);
            let now = in_session(record(came_to, true), 2, 40);
            log.follow(Some(&before), &now);
            assert_eq!(sessions(&log, 1), ended);
        }
    }

    #[test]
    fn steps_numbered_again_after_the_servers_stay_in_their_sessions() {
        let dir = TempDir::new().unwrap();
        held(&dir, &["a"]).release();
        let log = held(&dir, &["b"]);
        works_in(&log, 2);
        log.told(said("c"));
        works_in(&log, 1);
        log.go_on_after(5).unwrap();
        log.told(said("d"));
        let texts = numbered(&[(1, "a"), (6, ""), (7, "b"), (8, "c"), (9, "d")]);
        assert_eq!(read(&log, 0, 9, 9999), texts);
        assert_eq!(sessions(&log, 0), [None, None, None, Some(2), None]);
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
        works_in(&log, 2);
        let id = |name: &str| StepId::try_from(name.to_owned()).unwrap();
        for (name, caller) in [("h-1", None), ("h-2", Some("h-1")), ("h-3", None)] {
            log.told(ToldStep {
                agent: caller.map(id),
                ..helper(name)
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
        assert_eq!(sessions(&log, 5), [Some(2); 3]);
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
