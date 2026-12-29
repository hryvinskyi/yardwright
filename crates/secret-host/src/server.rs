//! Who connects to the socket, and how long they stay.

mod answers;
mod channel;
mod conversation;
mod peer;
mod requests;
mod seats;

use std::io::ErrorKind;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use nix::unistd::Uid;

use yw_secret::ports::Processes;
use yw_secret::use_cases::{Dependencies, Ports};
use yw_secret::wire::{Answer, ErrorCode};

use crate::descriptors;
use crate::station::{Socket, Station};
use crate::{End, Limits, Log};

use answers::failed;
use channel::Channel;
use requests::Requests;
use seats::Seats;

/// How long it takes no connection after the system had no room for one.
const PAUSE: Duration = Duration::from_millis(100);

/// How long those who are worked on have when the host process ends. A program that does not end when
/// it is told to is killed sooner.
const TO_LEAVE: Duration = Duration::from_secs(12);

/// What every connection of one host process shares.
pub(crate) struct Server {
    requests: Requests,
    processes: Arc<dyn Processes>,
    log: Log,
    limits: Limits,
    seats: Arc<Seats>,
}

impl Server {
    pub(crate) fn new(ports: Ports, log: Log, limits: Limits) -> Self {
        Self {
            processes: ports.processes.clone(),
            requests: Requests::new(&Dependencies::new(ports), log.clone()),
            log,
            limits,
            seats: Arc::new(Seats::default()),
        }
    }

    /// Takes connections from `socket` until there is something to read from `told`, or until the places
    /// are not `station`'s any more. Then nobody new is let in, every request is withdrawn and waited for.
    pub(crate) fn run(
        self: Arc<Self>,
        station: &Station,
        socket: Socket,
        told: &UnixStream,
    ) -> End {
        let end = self.listen(station, &socket, told);
        if end == End::Displaced {
            self.log
                .note("the lock file or the socket is not this process's any more, so it ends");
        }
        station.close_socket(socket);
        if !self.seats.close(TO_LEAVE) {
            self.log.note("a request did not end in time");
        }
        end
    }

    fn listen(self: &Arc<Self>, station: &Station, socket: &Socket, told: &UnixStream) -> End {
        let mut look = Instant::now() + self.limits.looking;
        let mut fails = false;
        loop {
            // While the system has no room, the connection that waits would wake this again at once.
            let until = if fails {
                look.min(Instant::now() + PAUSE)
            } else {
                look
            };
            let listener = (!fails).then(|| socket.listener.as_fd());
            if channel::wait_for_any(told.as_fd(), listener, until) {
                return End::Told;
            }
            if Instant::now() >= look {
                if !station.still_holds(socket) {
                    return End::Displaced;
                }
                look = Instant::now() + self.limits.looking;
            }
            match descriptors::accept(&socket.listener) {
                Ok(stream) => {
                    fails = false;
                    self.receive(stream);
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => fails = false,
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::Interrupted | ErrorKind::ConnectionAborted
                    ) => {}
                Err(error) => {
                    if !fails {
                        self.log.problem("taking a connection", &error);
                    }
                    fails = true;
                }
            }
        }
    }

    /// Gives a connection a seat and a thread. One of another user gets neither, nor an answer.
    fn receive(self: &Arc<Self>, stream: UnixStream) {
        if !peer::is_of(&stream, Uid::effective()) || stream.set_nonblocking(true).is_err() {
            return;
        }
        let stream = Arc::new(stream);
        let Some(seat) = self.seats.take(&stream) else {
            Channel::new(&stream).say(&busy(), Duration::ZERO);
            return;
        };
        let server = self.clone();
        let started = thread::Builder::new()
            .name("request".to_owned())
            .spawn(move || server.talk(&stream, &seat));
        if let Err(error) = started {
            self.log.problem("starting a thread", &error);
        }
    }
}

/// The answer to one too many.
fn busy() -> Answer {
    failed(
        ErrorCode::Busy,
        "the host process has too many requests at once, so ask again later",
    )
}
