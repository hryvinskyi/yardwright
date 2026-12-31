//! A computer with a stand-in container program: `yw try` reaches no other, and the server that program
//! "starts" is the test server, passed on at the port that was asked for.

use std::fs::{self, File, Permissions};
use std::io::{self, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use nix::pty::openpty;
use serde_json::{Value, json};

use crate::support::{Setup, git, text};

/// The address of a container program that is connected to this computer.
const HERE: &str = "unix:///run/containers.sock";

/// The project the folder's name makes, and the person at the desk.
pub const PROJECT: &str = "my-widgets";
pub const PERSON: &str = "carol";

pub struct Desk {
    pub setup: Setup,
    /// The repository.
    pub folder: PathBuf,
    /// What the container program holds.
    pub engine: PathBuf,
    bin: PathBuf,
    door: Door,
}

impl Desk {
    /// A desk with Docker, and a program under Podman's name that does not run.
    pub fn new() -> Self {
        Self::with("docker", "podman")
    }

    /// A desk with the container program `works`, and one named `broken` that does not run: a real one of
    /// that name, which this computer may have, is never reached.
    pub fn with(works: &str, broken: &str) -> Self {
        let setup = Setup::new();
        let carol = setup.server.project(PROJECT, PERSON).unwrap();
        let root = setup.root.path();
        let [folder, engine, bin] = ["My Widgets", "engine", "bin"].map(|name| root.join(name));
        for dir in ["volumes", "containers", "running", "published"] {
            fs::create_dir_all(engine.join(dir)).unwrap();
        }
        fs::write(engine.join("address"), HERE).unwrap();
        fs::write(engine.join("token"), format!("{}\n", carol.token)).unwrap();
        fs::create_dir_all(&bin).unwrap();
        program(&bin.join(works), include_str!("container_program.sh"));
        program(&bin.join(broken), "#!/bin/sh\nexit 1\n");
        fs::create_dir_all(&folder).unwrap();
        git(&folder, &["init", "-q", "-b", "main"]);
        git(&folder, &["config", "user.name", "Carol Example"]);
        let door = Door::to(&setup.server.url(), engine.clone());
        Self {
            setup,
            folder,
            engine,
            bin,
            door,
        }
    }

    /// `yw <args>` as the person in the repository, where no browser opens.
    pub fn yw(&self, args: &[&str]) -> Command {
        let mut yw = self.setup.process_as(PERSON, &self.folder);
        let path = format!("{}:{}", self.bin.display(), std::env::var("PATH").unwrap());
        yw.args(args)
            .env("PATH", path)
            .env("ENGINE", &self.engine)
            .env("USER", "Carol")
            .env("SSH_CONNECTION", "192.0.2.7 50022 192.0.2.8 22")
            .stdin(Stdio::null());
        for name in [
            "DOCKER_HOST",
            "CONTAINER_HOST",
            "CONTAINER_CONNECTION",
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "WSL_DISTRO_NAME",
        ] {
            yw.env_remove(name);
        }
        // The program's own answer has it in already, so no later command may be led by it again.
        yw.env("DOCKER_CONTEXT", "desk");
        yw
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.yw(args).output().unwrap()
    }

    /// A search path that leads to git and to no other program.
    pub fn git_alone(&self) -> PathBuf {
        let alone = self.setup.root.path().join("git-alone");
        fs::create_dir_all(&alone).unwrap();
        let path = std::env::var_os("PATH").unwrap();
        let git = std::env::split_paths(&path)
            .map(|dir| dir.join("git"))
            .find(|git| git.is_file())
            .unwrap();
        symlink(git, alone.join("git")).unwrap();
        alone
    }

    /// `yw <args>` at a terminal where the person types `line`.
    pub fn answered(&self, args: &[&str], line: &str) -> Output {
        let terminal = openpty(None, None).unwrap();
        let mut typing = File::from(terminal.master);
        writeln!(typing, "{line}").unwrap();
        self.yw(args).stdin(terminal.slave).output().unwrap()
    }

    /// The names of what the container program holds of one kind.
    pub fn held(&self, kind: &str) -> Vec<String> {
        let entries = fs::read_dir(self.engine.join(kind)).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Every command the container program was given; empty when it was given none.
    pub fn asked(&self) -> String {
        fs::read_to_string(self.engine.join("asked")).unwrap_or_default()
    }

    /// Has the container program behave as `how` says from now on.
    pub fn set(&self, how: &str) {
        fs::write(self.engine.join(how), "").unwrap();
    }

    pub fn unset(&self, how: &str) {
        fs::remove_file(self.engine.join(how)).unwrap();
    }

    /// Has the noted try be one that was not made to its end, as after a `yw try` that was killed.
    pub fn leave_unfinished(&self) {
        let noted = self.setup.home_of(PERSON).join("state/tries");
        let file = fs::read_dir(noted).unwrap().next().unwrap().unwrap().path();
        let text = fs::read_to_string(&file).unwrap();
        let mut record: Value = serde_json::from_str(&text).unwrap();
        record["is_whole"] = json!(false);
        fs::write(file, record.to_string()).unwrap();
    }

    /// The directory of what yw keeps of one `kind` for the server of the try.
    pub fn kept(&self, kind: &str) -> PathBuf {
        let state = self.setup.home_of(PERSON).join("state");
        let scope = fs::read_dir(state.join("cache")).unwrap().next();
        let dir = state.join(kind).join(scope.unwrap().unwrap().file_name());
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Has a `yw run listen` work with the try until the answer is dropped.
    pub fn listens(&self) -> File {
        let lock = self.kept("cache").join("run-listen-0a1b.lock");
        fs::write(&lock, "4711").unwrap();
        let listener = File::open(lock).unwrap();
        listener.lock().unwrap();
        listener
    }

    /// The paths of the repository git lists as not committed.
    pub fn listed_by_git(&self) -> String {
        git(&self.folder, &["status", "--porcelain"])
    }

    /// What this computer holds of yw for the person and the repository, apart from what the container
    /// program holds: the settings file, the ignored files, the sign-ins and the noted tries.
    pub fn traces(&self) -> Vec<Option<String>> {
        let home = self.setup.home_of(PERSON);
        let noted = fs::read_dir(home.join("state/tries"));
        let noted = noted.map_or(0, Iterator::count);
        let mut traces = [
            self.folder.join(".yw.toml"),
            self.folder.join(".git/info/exclude"),
            home.join("config/credentials.toml"),
        ]
        .map(|file| {
            fs::read_to_string(file)
                .ok()
                .filter(|text| !text.is_empty())
        })
        .to_vec();
        traces.push((noted > 0).then(|| noted.to_string()));
        traces
    }

    /// Takes the container `name` away without yw, and comes back once its port is closed.
    pub fn tidy_up(&self, name: &str) {
        for kind in ["containers", "running", "published"] {
            fs::remove_file(self.engine.join(kind).join(name)).unwrap();
        }
        let is_open = || self.engine.join(OPEN).exists();
        for _ in 0..2000 {
            if !is_open() {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the port of {name} stays open");
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.door.close();
    }
}

fn program(at: &Path, script: &str) {
    fs::write(at, script).unwrap();
    fs::set_permissions(at, Permissions::from_mode(0o755)).unwrap();
}

/// What the command printed anywhere.
pub fn said(out: &Output) -> String {
    format!("{}{}", text(&out.stdout), text(&out.stderr))
}

/// The file that is there while the port of the container is open.
const OPEN: &str = "open";

/// Passes connections on to the test server at the port of the container that runs, while one does.
struct Door {
    is_closed: Arc<AtomicBool>,
    keeper: Option<JoinHandle<()>>,
}

impl Door {
    fn to(server: &str, engine: PathBuf) -> Self {
        let server = server.strip_prefix("http://").unwrap().to_owned();
        let is_closed = Arc::new(AtomicBool::new(false));
        let closed = is_closed.clone();
        let keeper = thread::spawn(move || {
            let mut open: Option<(String, TcpListener)> = None;
            let mut taken = Vec::new();
            while !closed.load(Ordering::SeqCst) {
                taken.extend(take_a_port(&engine));
                let port = published(&engine);
                if open.as_ref().map(|(port, _)| port) != port.as_ref() {
                    if open.take().is_some() {
                        fs::remove_file(engine.join(OPEN)).unwrap();
                    }
                    open = port.and_then(|port| Some((port.clone(), listen(&port)?)));
                    if open.is_some() {
                        fs::write(engine.join(OPEN), "").unwrap();
                    }
                }
                if let Some((_, listener)) = &open {
                    while let Ok((client, _)) = listener.accept() {
                        let server = TcpStream::connect(&server).unwrap();
                        client.set_nonblocking(false).unwrap();
                        thread::spawn(move || pass_on(client, server));
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        Self {
            is_closed,
            keeper: Some(keeper),
        }
    }

    fn close(&mut self) {
        self.is_closed.store(true, Ordering::SeqCst);
        if let Some(keeper) = self.keeper.take() {
            let _ = keeper.join();
        }
    }
}

/// The port of the container that runs.
fn published(engine: &Path) -> Option<String> {
    let running = fs::read_dir(engine.join("running")).ok()?.next()?.ok()?;
    let port = fs::read_to_string(engine.join("published").join(running.file_name())).ok()?;
    (!port.is_empty()).then_some(port)
}

/// Takes the port the container program asks to have taken, as another program would, and says so.
fn take_a_port(engine: &Path) -> Option<TcpListener> {
    let entries = fs::read_dir(engine).ok()?;
    let wish = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .find(|name| name.starts_with("hold-"))?;
    let listener = listen(wish.strip_prefix("hold-")?)?;
    fs::remove_file(engine.join(&wish)).ok()?;
    fs::write(engine.join("held"), "").ok()?;
    Some(listener)
}

fn listen(port: &str) -> Option<TcpListener> {
    let listener = TcpListener::bind(format!("127.0.0.1:{port}")).ok()?;
    listener.set_nonblocking(true).ok()?;
    Some(listener)
}

fn pass_on(client: TcpStream, server: TcpStream) {
    let copy = |mut from: TcpStream, mut to: TcpStream| {
        let _ = io::copy(&mut from, &mut to);
        let _ = to.shutdown(Shutdown::Write);
    };
    let (asks, answers) = (client.try_clone().unwrap(), server.try_clone().unwrap());
    let asking = thread::spawn(move || copy(asks, server));
    copy(answers, client);
    let _ = asking.join();
}
