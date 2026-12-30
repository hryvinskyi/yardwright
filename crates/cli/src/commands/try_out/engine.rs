//! The container programs a server can be started with. Nothing outside this module names one.
//!
//! The program is asked first where it is connected, and is used only when that is this computer. Every
//! later command is given that address, so that nothing of the environment leads it elsewhere meanwhile.

mod docker;
mod podman;

use std::ffi::OsStr;
use std::io;
use std::process::{Output, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::time::timeout;

use super::address::Address;
use crate::failure::{Failure, sentence};
use docker::Docker;
use podman::Podman;

/// A variable of the environment by its name.
type Lookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The programs, in the order they are tried in.
const PROGRAMS: [&'static dyn Program; 2] = [&Docker, &Podman];

/// The code of the failure to find the program of an earlier use.
pub const GONE: &str = "engine_gone";

/// The label of everything made here; its value is the id of the try it was made for.
const LABEL: &str = "yw.try";

/// What the server keeps its data in, as the program calls it.
const VOLUME: &str = "volume";

/// The one platform the server's image is built for.
const PLATFORM: &str = "linux/amd64";

/// The port the server listens on inside its container.
const SERVER_PORT: u16 = 8080;

/// The server's program inside its container, which has no shell to find it.
const SERVER: &str = "/yw-server";

/// How long the program may take to answer a question.
const ANSWERS_WITHIN: Duration = Duration::from_secs(20);

/// How long it may take to do something.
const WORKS_WITHIN: Duration = Duration::from_secs(120);

/// How many lines of the server's log are shown when it does not start.
const LOG_LINES: &str = "5";

/// The most characters of the program's own words that are repeated.
const REPEATED: usize = 400;

/// What differs from one container program to another.
trait Program: Sync {
    /// The executable, found on the search path.
    fn name(&self) -> &'static str;

    /// The name people know it by.
    fn title(&self) -> &'static str;

    /// Whether `version`, what `--version` prints, is this program's own answer.
    fn answers_as_itself(&self, version: &str) -> bool;

    /// The variables that lead the program to a service.
    fn led_by(&self) -> &'static [&'static str];

    /// The question whose answer [`Program::address`] reads.
    fn asks_address(&self) -> &'static [&'static str];

    /// Where the program is connected, under this environment.
    fn address(&self, answer: &str, var: Lookup<'_>) -> Option<Address>;

    /// Where an address that was used earlier leads now.
    fn address_again(&self, used: &Address, answer: &str) -> Option<Address>;

    /// What a person is told when there is no address.
    fn without_address(&self) -> &'static str;

    /// Whether what is started at `address` runs on this computer.
    fn is_here(&self, address: &Address) -> bool;

    /// The arguments that lead a command to `address`.
    fn towards(&self, address: &Address) -> Vec<String>;

    /// The question whose answer [`Program::machine`] reads.
    fn asks_machine(&self) -> &'static [&'static str];

    fn machine(&self, answer: &str) -> Option<Machine>;
}

/// What runs the containers.
struct Machine {
    /// Whether a service does, and not the program itself.
    is_a_service: bool,
    os: String,
    arch: String,
}

/// A program and the address it was used at, to be found again by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    program: String,
    address: Address,
}

/// What the parts of one try are found by: the id in their label, and the name they all have.
#[derive(Debug, Clone, Copy)]
pub struct Tag<'a> {
    pub id: &'a str,
    pub name: &'a str,
}

/// A container program that is connected to this computer and answers.
pub struct Engine {
    program: &'static dyn Program,
    address: Address,
    arch: String,
}

/// Why a program is not used.
enum Unusable {
    NotInstalled,
    Because(Failure),
}

impl From<Failure> for Unusable {
    fn from(failure: Failure) -> Self {
        Self::Because(failure)
    }
}

impl Engine {
    /// The first program that is installed, connected to this computer and running.
    ///
    /// # Errors
    /// `no_container_program` when none is installed; otherwise why the first installed one cannot be
    /// used: `engine_elsewhere`, `engine_silent` or `engine_unclear`.
    pub async fn find(var: Lookup<'_>) -> Result<Self, Failure> {
        let mut first = None;
        for program in PROGRAMS {
            match Self::of(program, var).await {
                Ok(engine) => return Ok(engine),
                Err(Unusable::NotInstalled) => {}
                Err(Unusable::Because(failure)) => {
                    first.get_or_insert(failure);
                }
            }
        }
        Err(first.unwrap_or_else(none_installed))
    }

    async fn of(program: &'static dyn Program, var: Lookup<'_>) -> Result<Self, Unusable> {
        is_installed(program).await?;
        let answer = asked(program, program.asks_address()).await?;
        let address = program
            .address(&answer, var)
            .ok_or_else(|| unclear(program))?;
        Ok(Self::at(program, address).await?)
    }

    /// The program of an earlier use, at the same address.
    ///
    /// # Errors
    /// [`GONE`] when it is no longer installed; those of [`Engine::find`].
    pub async fn again(used: &Used) -> Result<Self, Failure> {
        let gone = || {
            let message = format!("yw used {} here and does not find it.", used.program);
            Failure::config(GONE, message)
        };
        let known = PROGRAMS
            .into_iter()
            .find(|program| program.name() == used.program);
        let program = known.ok_or_else(gone)?;
        is_installed(program).await.map_err(|error| match error {
            Unusable::NotInstalled => gone(),
            Unusable::Because(failure) => failure,
        })?;
        let answer = asked(program, program.asks_address()).await?;
        let address = program
            .address_again(&used.address, &answer)
            .ok_or_else(|| unclear(program))?;
        Self::at(program, address).await
    }

    /// The program at `address`, once that is known to be this computer.
    async fn at(program: &'static dyn Program, address: Address) -> Result<Self, Failure> {
        if !program.is_here(&address) {
            return Err(elsewhere(program, &address.to_string()));
        }
        let mut engine = Self {
            program,
            address,
            arch: String::new(),
        };
        let output = engine
            .run(program.asks_machine(), ANSWERS_WITHIN)
            .await
            .map_err(|error| silent(program, &error.to_string()))?;
        if !output.status.success() {
            return Err(silent(program, &words(&output)));
        }
        let machine = program
            .machine(&String::from_utf8_lossy(&output.stdout))
            .ok_or_else(|| unclear(program))?;
        if machine.is_a_service && engine.address == Address::Itself {
            return Err(elsewhere(program, "a service"));
        }
        if machine.os != "linux" {
            let title = program.title();
            return Err(Failure::config(
                "engine_unclear",
                format!(
                    "{title} runs {} containers here, and the server's is a Linux one; switch {title} to Linux containers.",
                    machine.os
                ),
            ));
        }
        engine.arch = machine.arch;
        Ok(engine)
    }

    /// What it is found by again.
    pub fn used(&self) -> Used {
        Used {
            program: self.program.name().to_owned(),
            address: self.address.clone(),
        }
    }

    /// The program's name as people know it.
    pub fn title(&self) -> &'static str {
        self.program.title()
    }

    /// Whether this computer has to emulate the processor the server's image is built for.
    pub fn is_emulating(&self) -> bool {
        !matches!(self.arch.as_str(), "amd64" | "x86_64")
    }

    /// Downloads `image`, its progress shown on standard error, unless it is here already.
    ///
    /// # Errors
    /// `image_missing` when it cannot be downloaded; `engine_failed`.
    pub async fn fetch(&self, image: &str) -> Result<(), Failure> {
        let look = ["image", "inspect", "--format", "{{.Id}}", image];
        let known = self.run(&look, ANSWERS_WITHIN).await;
        if known
            .map_err(|error| self.failed("look for the image", &error.to_string()))?
            .status
            .success()
        {
            return Ok(());
        }
        let pulled = self
            .command(&["pull", "--platform", PLATFORM, image])
            .stdout(io::stderr())
            .stderr(Stdio::inherit())
            .status()
            .await;
        match pulled {
            Ok(status) if status.success() => Ok(()),
            Ok(_) | Err(_) => Err(Failure::refused(
                "image_missing",
                format!("{} could not download the image {image}.", self.title()),
            )),
        }
    }

    /// Makes the volume the server keeps its data in.
    ///
    /// # Errors
    /// `engine_failed`.
    pub async fn make_volume(&self, tag: Tag<'_>) -> Result<(), Failure> {
        let label = labelled(tag);
        let args = [VOLUME, "create", "--label", &label, tag.name];
        self.work("make the volume", &args).await.map(drop)
    }

    /// Starts a server of `image` over the volume, reached at `port` of this computer's loopback address
    /// and nowhere else.
    ///
    /// # Errors
    /// `engine_failed`, after which a container that never ran may be left.
    pub async fn start_server(&self, tag: Tag<'_>, image: &str, port: u16) -> Result<(), Failure> {
        let label = labelled(tag);
        let published = format!("127.0.0.1:{port}:{SERVER_PORT}");
        let data = format!("{}:/data", tag.name);
        let args = [
            "run",
            "--detach",
            "--name",
            tag.name,
            "--label",
            &label,
            "--platform",
            PLATFORM,
            "--publish",
            &published,
            "--volume",
            &data,
            image,
        ];
        self.work("start the server", &args).await.map(drop)
    }

    /// The container of a try, running or not; none when there is no container of that name with its label.
    ///
    /// # Errors
    /// `engine_failed`.
    pub async fn container<'a>(&'a self, tag: Tag<'a>) -> Result<Option<Container<'a>>, Failure> {
        let list = ["ps", "--all", "--format", "{{.Names}}"];
        let is_there = self.lists(&list, tag).await?;
        Ok(is_there.then_some(Container { engine: self, tag }))
    }

    /// The volume of a try; none when there is no volume of that name with its label.
    ///
    /// # Errors
    /// `engine_failed`.
    pub async fn volume<'a>(&'a self, tag: Tag<'a>) -> Result<Option<Volume<'a>>, Failure> {
        let list = [VOLUME, "ls", "--format", "{{.Name}}"];
        let is_there = self.lists(&list, tag).await?;
        Ok(is_there.then_some(Volume { engine: self, tag }))
    }

    /// Whether the names `list` prints, of what carries the try's label, hold the try's own.
    async fn lists(&self, list: &[&str], tag: Tag<'_>) -> Result<bool, Failure> {
        let filter = format!("label={}", labelled(tag));
        let args = [list, &["--filter", &filter]].concat();
        let names = self.work("list what it holds", &args).await?;
        Ok(names.lines().any(|name| name.trim() == tag.name))
    }

    /// What the program prints when it has done `what`.
    async fn work(&self, what: &str, args: &[&str]) -> Result<String, Failure> {
        let output = self
            .run(args, WORKS_WITHIN)
            .await
            .map_err(|error| self.failed(what, &error.to_string()))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(self.failed(what, &words(&output)))
        }
    }

    async fn run(&self, args: &[&str], limit: Duration) -> io::Result<Output> {
        within(limit, &mut self.command(args)).await
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = started(self.program, &self.program.towards(&self.address));
        command.args(args);
        for name in self.program.led_by() {
            command.env_remove(name);
        }
        command
    }

    fn failed(&self, what: &str, words: &str) -> Failure {
        let title = self.title();
        Failure::refused(
            "engine_failed",
            sentence(&format!("{title} could not {what}: {words}")),
        )
    }
}

/// A container that carries the label of its try, the only kind that is ever touched.
pub struct Container<'a> {
    engine: &'a Engine,
    tag: Tag<'a>,
}

impl Container<'_> {
    /// Whether it runs.
    ///
    /// # Errors
    /// `engine_failed`.
    pub async fn is_running(&self) -> Result<bool, Failure> {
        let list = ["ps", "--format", "{{.Names}}"];
        self.engine.lists(&list, self.tag).await
    }

    /// Starts it again.
    ///
    /// # Errors
    /// `engine_failed`.
    pub async fn start(&self) -> Result<(), Failure> {
        self.work("start the server", &["start"]).await
    }

    /// Stops it; its data stays.
    ///
    /// # Errors
    /// `engine_failed`.
    pub async fn stop(&self) -> Result<(), Failure> {
        self.work("stop the server", &["stop"]).await
    }

    /// Removes it with the nameless volumes that were made for it.
    ///
    /// # Errors
    /// `engine_failed`.
    pub async fn remove(&self) -> Result<(), Failure> {
        self.work("remove the container", &["rm", "--force", "--volumes"])
            .await
    }

    /// What the server's program prints for `args`, run beside the server.
    ///
    /// # Errors
    /// `engine_failed`.
    pub async fn server_prints(&self, what: &str, args: &[&str]) -> Result<String, Failure> {
        let args = [&["exec", self.tag.name, SERVER], args].concat();
        self.engine.work(what, &args).await
    }

    /// How its log ends, as a sentence.
    pub async fn end_of_log(&self) -> String {
        let args = ["logs", "--tail", LOG_LINES, self.tag.name];
        let printed = self.engine.run(&args, ANSWERS_WITHIN).await;
        let log = printed.map_or_else(
            |error| error.to_string(),
            |output| {
                let both = [output.stdout, output.stderr].concat();
                String::from_utf8_lossy(&both).trim().to_owned()
            },
        );
        if log.is_empty() {
            "Its log is empty.".to_owned()
        } else {
            format!("Its log ends:\n{log}")
        }
    }

    async fn work(&self, what: &str, args: &[&str]) -> Result<(), Failure> {
        let args = [args, &[self.tag.name]].concat();
        self.engine.work(what, &args).await.map(drop)
    }
}

/// A volume that carries the label of its try.
pub struct Volume<'a> {
    engine: &'a Engine,
    tag: Tag<'a>,
}

impl Volume<'_> {
    /// Removes it and what is in it.
    ///
    /// # Errors
    /// `engine_failed`.
    pub async fn remove(&self) -> Result<(), Failure> {
        let args = [VOLUME, "rm", self.tag.name];
        self.engine.work("remove the volume", &args).await.map(drop)
    }
}

fn labelled(tag: Tag<'_>) -> String {
    format!("{LABEL}={}", tag.id)
}

/// The program with these arguments, reading nothing, and ended when nobody waits for it any more.
fn started<S: AsRef<OsStr>>(program: &dyn Program, args: &[S]) -> Command {
    let mut command = Command::new(program.name());
    command.args(args).stdin(Stdio::null()).kill_on_drop(true);
    command
}

async fn within(limit: Duration, command: &mut Command) -> io::Result<Output> {
    timeout(limit, command.output())
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

async fn is_installed(program: &dyn Program) -> Result<(), Unusable> {
    let answered = within(ANSWERS_WITHIN, &mut started(program, &["--version"])).await;
    let is_it = answered.is_ok_and(|output| {
        output.status.success()
            && program.answers_as_itself(&String::from_utf8_lossy(&output.stdout))
    });
    is_it.then_some(()).ok_or(Unusable::NotInstalled)
}

/// The answer to a question about where the program is connected, asked in the person's own environment.
async fn asked(program: &dyn Program, question: &[&str]) -> Result<String, Failure> {
    let answered = within(ANSWERS_WITHIN, &mut started(program, question)).await;
    let output = answered.map_err(|_| unclear(program))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(unclear(program).followed_by(&sentence(&words(&output))))
    }
}

/// What the program said about a failure, without its advice to read its help.
fn words(output: &Output) -> String {
    let said = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = said
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.contains("--help"))
        .collect();
    if lines.is_empty() {
        return "it did not say why".to_owned();
    }
    lines.join(" ").chars().take(REPEATED).collect()
}

fn none_installed() -> Failure {
    let titles = PROGRAMS.map(Program::title).join(" nor ");
    Failure::config(
        "no_container_program",
        format!(
            "yw try starts its server in a container, and neither {titles} was found on this computer; install one of them and run yw try again."
        ),
    )
}

fn elsewhere(program: &dyn Program, address: &str) -> Failure {
    let title = program.title();
    let variables = program.led_by().join(", ");
    Failure::config(
        "engine_elsewhere",
        format!(
            "{title} is connected to {address}, which may be another computer, and yw try starts its server on this one only. Nothing was made. Connect {title} to this computer ({variables} and its own settings say where it is connected) and run yw try again."
        ),
    )
}

fn silent(program: &dyn Program, words: &str) -> Failure {
    let title = program.title();
    Failure::unreachable(
        "engine_silent",
        sentence(&format!(
            "{title} does not answer; start it and run yw try again. It said: {words}"
        )),
    )
}

fn unclear(program: &dyn Program) -> Failure {
    let title = program.title();
    let advice = program.without_address();
    Failure::config(
        "engine_unclear",
        format!("yw cannot tell where {title} runs its containers. {advice}"),
    )
}
