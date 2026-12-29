//! One connection: a hello, one request and its answer.

use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;

use yw_secret::model::{ProcessId, ProcessIdentity};
use yw_secret::ports::Withdrawal;
use yw_secret::wire::{Answer, ErrorCode, PROTOCOL, Problem, Request};

use super::answers::failed;
use super::channel::{Channel, Unheard, malformed};
use super::requests::kind;
use super::seats::{Seat, Work};
use super::{Server, busy, peer};

/// Wakes the one who watches a connection when the work for it is over, also when it panicked.
struct Wake<'a> {
    stream: &'a UnixStream,
    over: &'a AtomicBool,
}

impl Drop for Wake<'_> {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        // Nothing more is read, and the answer can still be written.
        let _ = self.stream.shutdown(Shutdown::Read);
    }
}

impl Server {
    /// Talks to the one at the other end of `stream`, who has `seat`.
    pub(super) fn talk(&self, stream: &UnixStream, seat: &Seat) {
        let channel = Channel::new(stream);
        let answer = match self.request(&channel, stream) {
            Err(Unheard::Gone) => return,
            Err(Unheard::Wrong(problem)) => Answer::Failed(problem),
            Ok((request, _)) if !seat.begin(&work(&request)) => busy(),
            Ok((request, caller)) => self.work(&channel, stream, &request, caller),
        };
        channel.say(&answer, self.limits.answering);
    }

    /// The request, and the process it is from when that is certain.
    ///
    /// The system tells the number of the process that used the other end last. That can be one the
    /// connection was handed to, and the number of one that ended can be another's by now. So it is
    /// looked at twice, and between the two the one at the other end has to wait for the hello's answer:
    /// the process that read that and the one that wrote the request are then the same, or it is none.
    fn request(
        &self,
        channel: &Channel<'_>,
        stream: &UnixStream,
    ) -> Result<(Request, Option<ProcessId>), Unheard> {
        let until = Instant::now() + self.limits.asking;
        match channel.hear(until)? {
            Request::Hello { protocol: PROTOCOL } => {}
            Request::Hello { .. } => {
                return Err(Unheard::Wrong(Problem {
                    code: ErrorCode::OtherProtocol,
                    message: format!("the host process speaks version {PROTOCOL} of the protocol"),
                }));
            }
            Request::List
            | Request::Set { .. }
            | Request::Check(_)
            | Request::Run(_)
            | Request::Rules
            | Request::Revoke { .. }
            | Request::Log
            | Request::Summary { .. }
            | Request::OpenOutput { .. } => return Err(malformed("the first message is a hello")),
        }
        let first = self.process(stream);
        if !channel.is_quiet() {
            return Err(malformed("a request comes after the answer to the hello"));
        }
        let hello = Answer::Hello { protocol: PROTOCOL };
        channel.say(&hello, until.saturating_duration_since(Instant::now()));
        let request = channel.hear(until)?;
        let caller = first
            .zip(self.process(stream))
            .filter(|(first, now)| first.is_same_process(now))
            .and_then(|(_, now)| self.started_by_its_asker(&request, &now));
        Ok((request, caller))
    }

    fn process(&self, stream: &UnixStream) -> Option<ProcessIdentity> {
        self.processes.identify(peer::process(stream)?)
    }

    /// The number of `caller`, when the process `request` names as the one that asks started it. It is
    /// asked for by its number, so `caller` has to be there still when that is answered: the number was
    /// its own until then.
    fn started_by_its_asker(
        &self,
        request: &Request,
        caller: &ProcessIdentity,
    ) -> Option<ProcessId> {
        let request = match request {
            Request::Run(run) => &run.request,
            Request::Check(request) => request,
            Request::Hello { .. }
            | Request::List
            | Request::Set { .. }
            | Request::Rules
            | Request::Revoke { .. }
            | Request::Log
            | Request::Summary { .. }
            | Request::OpenOutput { .. } => return None,
        };
        (self.processes.is_ancestor(request.asker()?, caller.id) && self.processes.is_alive(caller))
            .then_some(caller.id)
    }

    /// Does what `request` asks for, and withdraws it when the one who asked is gone before it is done.
    fn work(
        &self,
        channel: &Channel<'_>,
        stream: &UnixStream,
        request: &Request,
        caller: Option<ProcessId>,
    ) -> Answer {
        let withdrawal = Withdrawal::default();
        let over = AtomicBool::new(false);
        thread::scope(|scope| {
            let worker = thread::Builder::new()
                .name(kind(request).to_owned())
                .spawn_scoped(scope, || {
                    let _wake = Wake {
                        stream,
                        over: &over,
                    };
                    self.requests.answer(request, caller, &withdrawal)
                });
            let worker = match worker {
                Ok(worker) => worker,
                Err(error) => {
                    self.log.problem("starting a thread", &error);
                    return busy();
                }
            };
            channel.watch();
            if !over.load(Ordering::SeqCst) {
                withdrawal.withdraw();
            }
            worker.join().unwrap_or_else(|_| {
                // Where it failed is on standard error already. With what is left out, since it can
                // hold anything.
                self.log
                    .note(&format!("{}: its thread failed", kind(request)));
                failed(ErrorCode::Internal, "the host process failed at that")
            })
        })
    }
}

/// How much of the host process `request` takes. One that reads programs or the whole journal, or waits
/// for a program, can take long without the person having a part in it.
fn work(request: &Request) -> Work {
    match request {
        Request::Run(_) | Request::Check(_) | Request::Log | Request::Summary { .. } => Work::Long,
        Request::Hello { .. }
        | Request::List
        | Request::Set { .. }
        | Request::Rules
        | Request::Revoke { .. }
        | Request::OpenOutput { .. } => Work::Short,
    }
}
