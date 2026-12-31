//! A server that stands in for one that an extension asks, by HTTP/1.1 on this machine alone.

use std::io::{self, ErrorKind, Read as _, Write as _};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::cases::ServiceAnswer;

/// The longest head of a request, in bytes.
const LONGEST_HEAD: usize = 64 * 1024;

/// How long a request may take to come, and what follows its head to be sent.
const PATIENCE: Duration = Duration::from_secs(10);

/// How long one that says nothing holds a connection before it closes it.
const SILENCE: Duration = Duration::from_secs(2);

const POLL: Duration = Duration::from_millis(5);

/// What it does with a request.
#[derive(Debug, Clone)]
pub(crate) enum Conduct {
    /// It gives the answer for the method and the path, and else the status 404.
    Answers(Vec<ServiceAnswer>),
    /// It says nothing, and closes the connection after a while.
    Silent,
}

/// One that listens until this is gone.
pub(crate) struct Service {
    address: String,
    seen: Arc<Seen>,
}

#[derive(Default)]
struct Seen {
    has_ended: AtomicBool,
    was_asked: AtomicBool,
    unanswered: Mutex<Vec<String>>,
}

impl Service {
    pub(crate) fn begin(conduct: Conduct) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        // The listener is looked at in turn with the wish that it ends.
        listener.set_nonblocking(true)?;
        let address = address_of(&listener)?;
        let seen = Arc::new(Seen::default());
        let its = Arc::clone(&seen);
        thread::Builder::new().spawn(move || {
            let conduct = Arc::new(conduct);
            while !its.has_ended.load(Ordering::Relaxed) {
                let Ok((stream, _)) = listener.accept() else {
                    thread::sleep(POLL);
                    continue;
                };
                its.was_asked.store(true, Ordering::Relaxed);
                let (conduct, its) = (Arc::clone(&conduct), Arc::clone(&its));
                // Whoever asked and went away has no use for an answer.
                let serves = move || serve(stream, &conduct, &its).unwrap_or_default();
                if thread::Builder::new().spawn(serves).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self { address, seen })
    }

    /// Its address, such as `http://127.0.0.1:50000`.
    pub(crate) fn address(&self) -> &str {
        &self.address
    }

    /// Whether anybody connected to it.
    pub(crate) fn was_asked(&self) -> bool {
        self.seen.was_asked.load(Ordering::Relaxed)
    }

    /// What it was asked for and has no answer to: the method and the path, each once.
    pub(crate) fn unanswered(&self) -> Vec<String> {
        let unanswered = self.seen.unanswered.lock();
        let mut unanswered = unanswered.unwrap_or_else(PoisonError::into_inner).clone();
        unanswered.sort();
        unanswered.dedup();
        unanswered
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.seen.has_ended.store(true, Ordering::Relaxed);
    }
}

/// An address on this machine at which nobody listens.
pub(crate) fn nobody() -> io::Result<String> {
    address_of(&TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?)
}

fn address_of(listener: &TcpListener) -> io::Result<String> {
    Ok(format!("http://{}", listener.local_addr()?))
}

fn serve(mut stream: TcpStream, conduct: &Conduct, seen: &Seen) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    let answers = match conduct {
        Conduct::Answers(answers) => answers,
        Conduct::Silent => {
            let end = Instant::now() + SILENCE;
            while Instant::now() < end && !seen.has_ended.load(Ordering::Relaxed) {
                thread::sleep(POLL);
            }
            return stream.shutdown(Shutdown::Both);
        }
    };
    let Some((method, path)) = asked(&mut stream)? else {
        return Ok(());
    };
    let answer = answers
        .iter()
        .find(|answer| answer.method == method && answer.path == path);
    if answer.is_none() {
        let mut unanswered = seen.unanswered.lock();
        let unanswered = unanswered.as_deref_mut();
        if let Ok(unanswered) = unanswered {
            unanswered.push(format!("{method} {path}"));
        }
    }
    stream.write_all(&written(answer, &method))?;
    stream.shutdown(Shutdown::Write)?;
    // To close it with something unread would take the answer back from whoever still sends a body.
    let end = Instant::now() + PATIENCE;
    let mut rest = [0; 8 * 1024];
    while Instant::now() < end && stream.read(&mut rest)? > 0 {}
    Ok(())
}

/// The method and the path that are asked for, when the head of a request comes.
fn asked(stream: &mut TcpStream) -> io::Result<Option<(String, String)>> {
    stream.set_read_timeout(Some(PATIENCE))?;
    let mut head = Vec::new();
    let mut buffer = [0; 1024];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        let length = match stream.read(&mut buffer) {
            Ok(0) => return Ok(None),
            Ok(length) => length,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        head.extend(buffer.iter().take(length));
        if head.len() > LONGEST_HEAD {
            return Ok(None);
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut words = head.lines().next().unwrap_or_default().split(' ');
    let asked = words.next().zip(words.next());
    Ok(asked.map(|(method, path)| (method.to_owned(), path.to_owned())))
}

/// The bytes of the `answer` to a request with this `method`.
fn written(answer: Option<&ServiceAnswer>, method: &str) -> Vec<u8> {
    let status = answer.map_or(404, |answer| answer.status);
    let body = answer.map_or("", |answer| answer.body.as_str());
    let mut text = format!("HTTP/1.1 {status} \r\nconnection: close\r\n");
    for (name, value) in answer.iter().flat_map(|answer| &answer.headers) {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    // By HTTP these two have no body, and nothing tells its length.
    if matches!(status, 204 | 304) {
        text.push_str("\r\n");
        return text.into_bytes();
    }
    text.push_str(&format!("content-length: {}\r\n\r\n", body.len()));
    if method != "HEAD" {
        text.push_str(body);
    }
    text.into_bytes()
}
