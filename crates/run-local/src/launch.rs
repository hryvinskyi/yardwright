//! Starting an agent and reading what it answered.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use yw_run::{
    AgentIsolation, AgentIsolationError, AgentProfile, AgentProgram, Answer, Argument, Exit, Order,
    RunKey,
};

use crate::environment::{Environment, RUN_VAR};
use crate::rounds::HOOKS_SEEN;
use crate::supervise::{Ended, follow};

/// Where an agent works.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    /// The run it works for.
    pub run: &'a RunKey,
    /// The directory it is started in: the run's tree.
    pub tree: &'a Path,
    /// The directory its prompt and what it prints are kept in, outside the tree and private to the
    /// person: they hold whatever the agent read.
    pub records: &'a Path,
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

/// Starts agents.
pub struct Agents<'a> {
    environment: Environment<'a>,
    grace: Duration,
    stop: Arc<AtomicBool>,
    isolations: Option<&'a BTreeMap<&'static str, AgentIsolation>>,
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
        }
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

    /// Has `program` carry out `order` at `place`, until the shorter of the role's timeout and
    /// the run's remaining `time`.
    pub fn launch(
        &self,
        program: &dyn AgentProgram,
        order: &Order<'_>,
        place: Place<'_>,
        time: Duration,
    ) -> Launched {
        let started = Instant::now();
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
            self.run(program, order, place, time, role_time, &mut reported_model)
        };
        Launched {
            took: started.elapsed(),
            outcome,
            reported_model,
        }
    }

    fn run(
        &self,
        program: &dyn AgentProgram,
        order: &Order<'_>,
        place: Place<'_>,
        time: Duration,
        role_time: Option<Duration>,
        reported_model: &mut Option<String>,
    ) -> Outcome {
        let started = Instant::now();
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
            self.carry_out(program, order, place, isolation.as_ref(), remaining)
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
            Ok(None) if self.stop.load(std::sync::atomic::Ordering::Relaxed) => Outcome::Stopped,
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
        program: &dyn AgentProgram,
        order: &Order<'_>,
        place: Place<'_>,
        isolation: Option<&AgentIsolation>,
        time: Duration,
    ) -> io::Result<Option<Exit>> {
        let invocation = program.invocation(order);
        let [input, stdout, stderr] =
            ["prompt", "stdout", "stderr"].map(|name| place.records.join(name));
        use std::io::Write as _;
        private_record(&input)?.write_all(invocation.input.as_bytes())?;
        let mut arguments = Vec::with_capacity(invocation.arguments.len());
        for argument in invocation.arguments {
            arguments.push(match argument {
                Argument::Text(text) => OsString::from(text),
                Argument::File { name, content } => {
                    let file = place.records.join("files").join(name);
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
        let mut command = if let Some(isolated) = isolation {
            (isolated.unchanged)().map_err(io::Error::other)?;
            let mut command = Command::new(&isolated.program);
            command
                .env_clear()
                .envs(isolated.environment.iter().cloned())
                .env(RUN_VAR, place.run.as_str());
            command
        } else {
            let mut command = Command::new(&invocation.program);
            command
                .env_clear()
                .envs(self.environment.of_command(place.run, program.variables()));
            command
        };
        let mut child = command
            .args(&arguments)
            .current_dir(place.tree)
            .stdin(File::open(&input)?)
            .stdout(private_record(&stdout)?)
            .stderr(private_record(&stderr)?)
            .spawn()?;
        let Ended::Exited(status) = follow(&mut child, time, self.grace, &self.stop)? else {
            return Ok(None);
        };
        let read = |path| fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        Ok(Some(Exit {
            success: status.success(),
            stdout: read(&stdout)?,
            stderr: read(&stderr)?,
        }))
    }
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
    let records = place
        .records
        .parent()
        .ok_or_else(|| io::Error::other("no run records directory"))?;
    let file = records.join(HOOKS_SEEN);
    match fs::remove_file(&file) {
        Ok(()) => Ok(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(file),
        Err(error) => Err(error),
    }
}

pub(crate) fn fresh_hook_proof(file: &Path) -> bool {
    fs::symlink_metadata(file).is_ok_and(|metadata| metadata.is_file() && metadata.len() == 0)
}
