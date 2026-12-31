//! Starting an agent and reading what it answered.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use yw_run::output::OutputStream;
use yw_run::{
    AgentIsolation, AgentIsolationError, AgentProfile, AgentProgram, Answer, Argument, Exit, Order,
    StepReader, StepSink,
};
use yw_supervise::{Ended, capture, follow};

use crate::environment::{Environment, Owner};
use crate::outputs::{StageRecords, end_of};
use crate::rounds::HOOKS_SEEN;
use crate::settings::AgentEnvironment;
use crate::tail::Tail;

/// How often what a working agent printed is read.
const READ_EVERY: Duration = Duration::from_millis(250);

/// How long a program has to print its help.
const HELP_TIME: Duration = Duration::from_secs(10);

/// Where an agent or a command works.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    /// Whose work it does.
    pub owner: Owner<'a>,
    /// The directory it is started in: the tree with the work.
    pub tree: &'a Path,
    /// Where its prompt and what it prints are kept, outside the tree and private to the person: they
    /// hold whatever the agent read.
    pub records: &'a StageRecords,
}

/// Who carries out an order.
#[derive(Clone, Copy)]
pub struct Agent<'a> {
    /// The program it works in.
    pub program: &'a dyn AgentProgram,
    /// The variables a person has it given. They are no part of the order, so that the program cannot put
    /// what they hold on a command line or in a file.
    pub environment: &'a AgentEnvironment,
}

/// What became of an order.
#[derive(Debug)]
pub struct Launched {
    /// How long it took.
    pub took: Duration,
    /// How it ended.
    pub outcome: Outcome,
    /// The model explicitly identified by the command's structured output.
    pub reported_model: Option<String>,
}

/// How an order ended.
#[derive(Debug)]
pub enum Outcome {
    /// The program ended by itself and answered.
    Answered(Answer),
    /// Its time was up; it was ended with everything it started. What it cost is not known, since a
    /// program tells that at its end.
    OutOfTime,
    /// The role's own timeout was shorter than the run's remaining time and elapsed.
    RoleTimedOut,
    /// A person stopped it; it was ended with everything it started.
    Stopped,
    /// It could not be started or followed; the sentence says why.
    NotRun(String),
    /// Isolation could not be verified. An answer from a completed command is retained for accounting.
    IsolationRefused {
        /// Why the command or its output was refused.
        reason: String,
        /// The unverified response, when the program reported usage.
        answer: Option<Answer>,
    },
}

impl Outcome {
    /// What the program answered, whether or not that can be relied on.
    pub(crate) const fn answer(&self) -> Option<&Answer> {
        match self {
            Self::Answered(answer)
            | Self::IsolationRefused {
                answer: Some(answer),
                ..
            } => Some(answer),
            Self::IsolationRefused { answer: None, .. }
            | Self::OutOfTime
            | Self::RoleTimedOut
            | Self::Stopped
            | Self::NotRun(_) => None,
        }
    }
}

/// Starts agents.
pub struct Agents<'a> {
    environment: Environment<'a>,
    grace: Duration,
    stop: Arc<AtomicBool>,
    isolations: Option<&'a BTreeMap<&'static str, AgentIsolation>>,
    sink: Option<&'a dyn StepSink>,
    /// Which of its optional options each program has, asked once.
    options: Mutex<BTreeMap<&'static str, Vec<&'static str>>>,
}

impl<'a> Agents<'a> {
    /// How long an agent has to end by itself once it is asked to.
    pub const GRACE: Duration = Duration::from_secs(10);

    /// Starts agents with `environment`, giving one whose time is up, or that `stop` stops,
    /// `grace` to end by itself.
    pub fn new(environment: Environment<'a>, grace: Duration, stop: Arc<AtomicBool>) -> Self {
        Self {
            environment,
            grace,
            stop,
            isolations: None,
            sink: None,
            options: Mutex::default(),
        }
    }

    /// Where an agent looks for the programs it starts: no agent is given a path of its own.
    pub(crate) fn path(&self) -> Option<OsString> {
        (self.environment.operator())("PATH")
    }

    /// Tells `sink` every step of the agents while they work.
    #[must_use]
    pub fn telling(mut self, sink: &'a dyn StepSink) -> Self {
        self.sink = Some(sink);
        self
    }

    /// Requires every launch to agree with the profiles checked when the run was opened.
    #[must_use]
    pub fn with_isolations(
        mut self,
        isolations: &'a BTreeMap<&'static str, AgentIsolation>,
    ) -> Self {
        self.isolations = Some(isolations);
        self
    }

    /// Has `agent` carry out `order` at `place`, until the shorter of the role's timeout and
    /// the run's remaining `time`.
    pub fn launch(
        &self,
        agent: Agent<'_>,
        order: &Order<'_>,
        place: Place<'_>,
        time: Duration,
    ) -> Launched {
        let started = Instant::now();
        let program = agent.program;
        let mut reported_model = None;
        let role_time = order
            .profile
            .timeout
            .and_then(|time| Duration::try_from(time).ok());
        let outcome = if time.is_zero() {
            Outcome::OutOfTime
        } else if let Err(error) = program.validate_profile(order.profile) {
            Outcome::NotRun(format!(
                "{} cannot use its profile: {error}",
                program.name()
            ))
        } else {
            self.run(agent, order, place, time, role_time, &mut reported_model)
        };
        Launched {
            took: started.elapsed(),
            outcome,
            reported_model,
        }
    }

    fn run(
        &self,
        agent: Agent<'_>,
        order: &Order<'_>,
        place: Place<'_>,
        time: Duration,
        role_time: Option<Duration>,
        reported_model: &mut Option<String>,
    ) -> Outcome {
        let started = Instant::now();
        let program = agent.program;
        let limit = time.min(role_time.unwrap_or(time));
        let isolation = match program.isolation(place.tree, self.environment.operator(), limit) {
            Ok(isolation) => isolation,
            Err(error) => return refused(format!("{} {error}", program.name()), None),
        };
        if let Some(expected) = self.isolations
            && expected
                .get(program.command())
                .map(|profile| &profile.identity)
                != isolation.as_ref().map(|profile| &profile.identity)
        {
            return refused(
                "the agent isolation changed since the run was opened".to_owned(),
                None,
            );
        }
        let proof = match isolation
            .as_ref()
            .map(|_| clear_hook_proof(place))
            .transpose()
        {
            Ok(proof) => proof,
            Err(_) => {
                return refused(
                    "could not clear the previous invocation's hook proof".to_owned(),
                    None,
                );
            }
        };
        let remaining = limit.saturating_sub(started.elapsed());
        let exit = if remaining.is_zero() {
            Ok(None)
        } else {
            self.carry_out(agent, order, place, isolation.as_ref(), remaining)
        };
        match exit {
            Ok(Some(exit)) => {
                *reported_model = program.reported_model(&exit).filter(|model| {
                    model.len() <= 128
                        && AgentProfile {
                            model: Some(model.clone()),
                            ..AgentProfile::DEFAULT
                        }
                        .validate()
                        .is_ok()
                });
                let answer = program.read(order, &exit);
                if let Some(isolation) = isolation {
                    if let Err(error) = (isolation.unchanged)() {
                        return refused(format!("{} {error}", program.name()), Some(answer));
                    }
                    if proof.is_none_or(|file| !fresh_hook_proof(&file)) {
                        return refused(
                            format!(
                                "{} gave no fresh hook evidence for this invocation. {}",
                                program.name(),
                                program.without_hooks()
                            ),
                            Some(answer),
                        );
                    }
                }
                Outcome::Answered(answer)
            }
            Ok(None) if self.stop.load(Ordering::Relaxed) => Outcome::Stopped,
            Ok(None) if role_time.is_some_and(|role| role < time) => Outcome::RoleTimedOut,
            Ok(None) => Outcome::OutOfTime,
            Err(error)
                if error
                    .get_ref()
                    .is_some_and(|cause| cause.is::<AgentIsolationError>()) =>
            {
                refused(format!("{} {error}", program.name()), None)
            }
            Err(error) => Outcome::NotRun(format!("{} could not be run: {error}", program.name())),
        }
    }

    /// Runs the command of `order` to its end, or ends it after `time` and answers none.
    ///
    /// What it reads and prints goes through files rather than pipes: a process it leaves behind
    /// can hold a pipe open long after it ended.
    fn carry_out(
        &self,
        agent: Agent<'_>,
        order: &Order<'_>,
        place: Place<'_>,
        isolation: Option<&AgentIsolation>,
        time: Duration,
    ) -> io::Result<Option<Exit>> {
        let program = agent.program;
        let options = self.options_of(agent, place, isolation)?;
        let invocation = program.invocation(order, &options);
        let records = place.records.dir();
        let input = records.join("prompt");
        use std::io::Write as _;
        private_record(&input)?.write_all(invocation.input.as_bytes())?;
        let mut arguments = Vec::with_capacity(invocation.arguments.len());
        for argument in invocation.arguments {
            arguments.push(match argument {
                Argument::Text(text) => OsString::from(text),
                Argument::File { name, content } => {
                    let file = records.join("files").join(name);
                    if let Some(dir) = file.parent() {
                        fs::DirBuilder::new()
                            .recursive(true)
                            .mode(0o700)
                            .create(dir)?;
                    }
                    private_record(&file)?.write_all(content.as_bytes())?;
                    file.into_os_string()
                }
            });
        }
        let mut command = self.command(agent, &invocation.program, place, isolation)?;
        let begin = |stream, kind| place.records.begin(program.name(), stream, kind);
        let out = begin(OutputStream::Out, "stdout")?;
        let err = begin(OutputStream::Err, "stderr")?;
        let mut child = command
            .args(&arguments)
            .stdin(File::open(&input)?)
            .stdout(out.file()?)
            .stderr(err.file()?)
            .spawn()?;
        let ended = match self.sink {
            None => follow(&mut child, time, self.grace, &self.stop),
            Some(sink) => while_read(
                out.path(),
                program.steps(place.tree, order.work.tool_servers()),
                sink,
                || follow(&mut child, time, self.grace, &self.stop),
            ),
        }?;
        let (stdout, stderr) = (out.path().to_owned(), err.path().to_owned());
        for recording in [out, err] {
            recording.end(end_of(&ended));
        }
        let Ended::Exited(status) = ended else {
            return Ok(None);
        };
        let read = |path| fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        Ok(Some(Exit {
            success: status.success(),
            stdout: read(&stdout)?,
            stderr: read(&stderr)?,
        }))
    }

    /// The command named `name` of the `agent`, in the tree and with the variables it works with. One that
    /// is kept apart has those of its isolation alone.
    fn command(
        &self,
        agent: Agent<'_>,
        name: &str,
        place: Place<'_>,
        isolation: Option<&AgentIsolation>,
    ) -> io::Result<Command> {
        let mut command;
        if let Some(isolated) = isolation {
            (isolated.unchanged)().map_err(io::Error::other)?;
            command = Command::new(&isolated.program);
            command
                .env_clear()
                .envs(isolated.environment.iter().cloned())
                .envs([place.owner.variable()]);
        } else {
            command = Command::new(name);
            command.env_clear().envs(self.environment.of_agent(
                place.owner,
                agent.program.variables(),
                agent.environment,
            ));
        }
        command.current_dir(place.tree);
        Ok(command)
    }

    /// Which of its optional options the installed program of the `agent` has, as its help names them. None
    /// are used when nobody hears the steps they add to.
    fn options_of(
        &self,
        agent: Agent<'_>,
        place: Place<'_>,
        isolation: Option<&AgentIsolation>,
    ) -> io::Result<Vec<&'static str>> {
        let program = agent.program;
        let wanted = program.optional();
        if wanted.is_empty() || self.sink.is_none() {
            return Ok(Vec::new());
        }
        let mut known = self.options.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(options) = known.get(program.command()) {
            return Ok(options.clone());
        }
        let mut command = self.command(agent, program.command(), place, isolation)?;
        command.arg("--help");
        let help = capture(command, None, Instant::now() + HELP_TIME, &self.stop)
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
            .unwrap_or_default();
        let named: Vec<&str> = help
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .collect();
        let options: Vec<_> = wanted
            .iter()
            .copied()
            .filter(|option| named.contains(option))
            .collect();
        known.insert(program.command(), options.clone());
        Ok(options)
    }
}

/// Runs `work` while the lines that come to the file at `printed` are read as steps and told to
/// `sink`. Steps that cannot be read do not stop the work.
fn while_read<T>(
    printed: &Path,
    mut reader: Box<dyn StepReader>,
    sink: &dyn StepSink,
    work: impl FnOnce() -> T,
) -> T {
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let reading = scope.spawn(|| {
            let mut tell = |line: &str| {
                for step in reader.read(line) {
                    sink.told(step);
                }
            };
            let read = Tail::of(printed).and_then(|mut tail| {
                while !over.load(Ordering::Acquire) {
                    tail.lines(&mut tell)?;
                    std::thread::park_timeout(READ_EVERY);
                }
                tail.finish(&mut tell)
            });
            if let Err(error) = read {
                tracing::debug!(%error, "what the agent printed could not be read while it worked");
            }
        });
        let done = work();
        over.store(true, Ordering::Release);
        reading.thread().unpark();
        done
    })
}

pub(crate) fn private_record(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt as _};
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.set_len(0)?;
    Ok(file)
}

fn refused(reason: String, answer: Option<Answer>) -> Outcome {
    Outcome::IsolationRefused { reason, answer }
}

fn clear_hook_proof(place: Place<'_>) -> io::Result<std::path::PathBuf> {
    let file = place.records.root().join(HOOKS_SEEN);
    match fs::remove_file(&file) {
        Ok(()) => Ok(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(file),
        Err(error) => Err(error),
    }
}

pub(crate) fn fresh_hook_proof(file: &Path) -> bool {
    fs::symlink_metadata(file).is_ok_and(|metadata| metadata.is_file() && metadata.len() == 0)
}
