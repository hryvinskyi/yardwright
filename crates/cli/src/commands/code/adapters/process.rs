//! A program outside while it runs: talked to by JSON-RPC over its standard input and output, and held to
//! its limits while its bytes are read.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use yw_code_graph::ports::AdapterFault;
use yw_code_model::adapter::{Fault, Incoming, MOST_LINE_BYTES, Request};

use super::group::{Group, Groups};

/// The most of its standard error that is kept.
const MOST_SAID: usize = 64 * 1024;

/// How much of that is told, in characters from its end.
const MOST_TOLD: usize = 300;

/// How many messages wait for a program that does not read them.
const MOST_WAITING: usize = 64;

/// How long a program has to end by itself once it was asked to.
const FAREWELL: Duration = Duration::from_millis(300);

/// How often it is looked, while an answer is awaited, what the program started meanwhile.
const LOOK: Duration = Duration::from_millis(500);

/// How one message is told from the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Framing {
    /// Each stands on a line.
    Lines,
    /// Each has its length before it, as the language server protocol has it.
    Headers,
}

/// What a program does while the answer to something else is awaited.
pub(super) trait Listener {
    /// Answers a question of the program.
    fn question(&mut self, method: &str, params: &Value) -> Value;

    /// Hears what is only told.
    fn notice(&mut self, message: &[u8]);
}

/// The answer to one question: its number, and what came of it.
pub(super) type Answered = (u64, Result<Value, Fault>);

/// A program that runs.
pub(super) struct Process {
    group: Group,
    framing: Framing,
    /// Gone once it was asked to end.
    input: Option<SyncSender<Vec<u8>>>,
    output: Receiver<Result<Vec<u8>, Broken>>,
    said: Arc<Mutex<Vec<u8>>>,
    /// Hears when the standard error ended.
    said_all: Receiver<()>,
    last: u64,
    /// Whether an answer can still come.
    is_usable: bool,
}

/// Why nothing more is read of a program.
#[derive(Debug, Clone, Copy)]
enum Broken {
    TooLong,
    NoFrame,
}

impl Process {
    /// Starts a program in a directory with nothing but these variables.
    pub(super) fn start(
        file: &Path,
        arguments: &[String],
        environment: &[(String, String)],
        directory: &Path,
        framing: Framing,
        groups: &Arc<Groups>,
    ) -> Result<Self, AdapterFault> {
        let mut command = Command::new(file);
        command
            .args(arguments)
            .env_clear()
            .envs(environment.iter().map(|(name, value)| (name, value)))
            .current_dir(directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut group = Group::start(&mut command, groups)?;
        let (input, to_write) = sync_channel(MOST_WAITING);
        let (read, output) = sync_channel(4);
        let (ended, said_all) = channel();
        let said = Arc::new(Mutex::new(Vec::new()));
        if let Some(stdin) = group.child().stdin.take() {
            thread::spawn(move || write_all(stdin, &to_write));
        }
        if let Some(stdout) = group.child().stdout.take() {
            thread::spawn(move || read_all(BufReader::new(stdout), framing, &read));
        }
        if let Some(stderr) = group.child().stderr.take() {
            let said = Arc::clone(&said);
            thread::spawn(move || {
                keep(stderr, &said);
                // Whoever waited may have gone by now.
                let _ = ended.send(());
            });
        }
        Ok(Self {
            group,
            framing,
            input: Some(input),
            output,
            said,
            said_all,
            last: 0,
            is_usable: true,
        })
    }

    /// Remembers what the program started so far: once it ended, nobody could say whose it is.
    pub(super) fn look(&mut self) {
        self.group.look();
    }

    /// Tells the program something.
    pub(super) fn tell(&mut self, method: &str, params: &impl Serialize) {
        self.send(&Request::notice(method, params));
    }

    fn send(&self, message: &impl Serialize) {
        let Ok(text) = serde_json::to_vec(message) else {
            return;
        };
        let framed = match self.framing {
            Framing::Lines => [&text[..], b"\n"].concat(),
            Framing::Headers => {
                let head = format!("Content-Length: {}\r\n\r\n", text.len());
                [head.as_bytes(), &text].concat()
            }
        };
        if let Some(input) = &self.input {
            // A program that takes nothing any more is found by the answer that does not come. What is left
            // for it is not piled up meanwhile.
            let _ = input.try_send(framed);
        }
    }

    /// Asks the program something and waits for its answer, at most for as long as the limit says.
    pub(super) fn ask(
        &mut self,
        method: &str,
        params: &impl Serialize,
        limit: Duration,
        listener: &mut dyn Listener,
    ) -> Result<Result<Value, Fault>, AdapterFault> {
        self.last += 1;
        let asked = self.last;
        self.send(&Request::new(asked, method, params));
        let until = Instant::now() + limit;
        loop {
            match self.next(until, listener)? {
                // An answer to something that nobody waits for any more belongs to nothing.
                Some((id, result)) if id == asked => return Ok(result),
                Some(_) => {}
                None => {
                    self.is_usable = false;
                    let waited = limit.as_millis();
                    return Err(AdapterFault::silent(format!(
                        "it gave no answer to {method} within {waited} ms"
                    )));
                }
            }
        }
    }

    /// Hears what the program says until a moment, and gives the next answer; none when the moment is
    /// there.
    pub(super) fn next(
        &mut self,
        until: Instant,
        listener: &mut dyn Listener,
    ) -> Result<Option<Answered>, AdapterFault> {
        loop {
            // A program that talks and talks is held to the time too.
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            let message = match self.output.recv_timeout(left.min(LOOK)) {
                Ok(Ok(message)) => message,
                Ok(Err(Broken::TooLong)) => {
                    return Err(self.broken(&format!(
                        "it sent a message that is longer than {MOST_LINE_BYTES} bytes"
                    )));
                }
                Ok(Err(Broken::NoFrame)) => {
                    return Err(self.broken("it sent something that is no message"));
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.look();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Err(self.broken("it ended")),
            };
            match Incoming::read(&message) {
                Ok(Incoming::Answer { id, result }) => return Ok(Some((id, result))),
                Ok(Incoming::Question { id, method, params }) => {
                    let result = listener.question(&method, &params);
                    self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
                }
                Ok(Incoming::Notice) => listener.notice(&message),
                Err(error) => return Err(self.broken(&error.to_string())),
            }
        }
    }

    /// The program is of no use any more. What it wrote to its standard error may say why.
    fn broken(&mut self, what: &str) -> AdapterFault {
        self.is_usable = false;
        self.look();
        // What it wrote before it ended is still on its way.
        let _ = self.said_all.recv_timeout(FAREWELL);
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        let said = String::from_utf8_lossy(&said);
        let said = said.trim();
        let skipped = said.chars().count().saturating_sub(MOST_TOLD);
        let said: String = said.chars().skip(skipped).collect();
        let fault = AdapterFault::broken(what);
        if said.is_empty() {
            fault
        } else {
            fault.having_said(said)
        }
    }

    /// Asks the program to end by itself, where it still answers.
    pub(super) fn say_farewell(&mut self, then: Option<&str>, listener: &mut dyn Listener) {
        if self.is_usable
            && self
                .ask("shutdown", &json!({}), FAREWELL, listener)
                .is_err()
        {
            return;
        }
        if let Some(method) = then {
            self.tell(method, &json!({}));
        }
        self.input = None;
        self.look();
        let until = Instant::now() + FAREWELL;
        // Its output ends with it. It is not waited for yet: its number stays its own until it was killed.
        // One that goes on talking is not listened to for longer.
        while self.is_usable {
            let left = until.saturating_duration_since(Instant::now());
            self.is_usable = !left.is_zero() && matches!(self.output.recv_timeout(left), Ok(Ok(_)));
        }
    }
}

fn write_all(mut input: impl Write, messages: &Receiver<Vec<u8>>) {
    for message in messages {
        if input
            .write_all(&message)
            .and_then(|()| input.flush())
            .is_err()
        {
            return;
        }
    }
}

fn read_all(
    mut output: impl BufRead,
    framing: Framing,
    messages: &SyncSender<Result<Vec<u8>, Broken>>,
) {
    loop {
        let next = match framing {
            Framing::Lines => line(&mut output),
            Framing::Headers => headed(&mut output),
        };
        match next {
            Ok(None) => return,
            Ok(Some(message)) => {
                if messages.send(Ok(message)).is_err() {
                    return;
                }
            }
            Err(broken) => {
                // The output stays open until the program is ended: one that fails to write would end by
                // itself, and then nobody could tell what it started.
                while messages.send(Err(broken)).is_ok() {}
                return;
            }
        }
    }
}

/// A line without its end; none when there is no more. It is given up as soon as it is too long.
fn line(output: &mut impl BufRead) -> Result<Option<Vec<u8>>, Broken> {
    let most = u64::try_from(MOST_LINE_BYTES).unwrap_or(u64::MAX);
    let mut text = Vec::new();
    let read = output.take(most + 1).read_until(b'\n', &mut text);
    if read.is_err() || text.is_empty() {
        return Ok(None);
    }
    if text.last() == Some(&b'\n') {
        text.pop();
    }
    if text.len() > MOST_LINE_BYTES {
        return Err(Broken::TooLong);
    }
    Ok(Some(text))
}

/// A message with its length before it; none when there is no more.
fn headed(output: &mut impl BufRead) -> Result<Option<Vec<u8>>, Broken> {
    let mut length = None;
    loop {
        let Some(head) = line(output)? else {
            return Ok(None);
        };
        let head = String::from_utf8(head).map_err(|_| Broken::NoFrame)?;
        let head = head.trim();
        if head.is_empty() {
            break;
        }
        let (name, value) = head.split_once(':').ok_or(Broken::NoFrame)?;
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(value.trim().parse().map_err(|_| Broken::NoFrame)?);
        }
    }
    let length: usize = length.ok_or(Broken::NoFrame)?;
    if length > MOST_LINE_BYTES {
        return Err(Broken::TooLong);
    }
    let mut text = vec![0; length];
    Ok(output.read_exact(&mut text).ok().map(|()| text))
}

/// Keeps the beginning of what a program writes to its standard error, and reads all of it, so that the
/// program is never held up by it.
fn keep(mut output: impl Read, said: &Mutex<Vec<u8>>) {
    let mut part = [0; 4096];
    while let Ok(read) = output.read(&mut part) {
        if read == 0 {
            return;
        }
        let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
        let left = MOST_SAID.saturating_sub(said.len());
        said.extend(part.iter().take(read.min(left)));
    }
}
