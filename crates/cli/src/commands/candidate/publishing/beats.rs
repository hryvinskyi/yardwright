//! The sign of life of a process that leads a publication. The program and the time between two looks hold up
//! the thread that leads it, so another one gives the sign.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tokio::runtime::{Builder, Runtime};

use yw_client::Client;
use yw_domain::ids::ProposalId;
use yw_domain::proposal::Hand;

/// The time between two signs. The server takes a process for gone after two minutes without one.
pub(super) const EVERY: Duration = Duration::from_secs(30);
/// What the server refuses a sign for when there is nothing more to lead for this process.
const OVER: [&str; 2] = ["publication_led_elsewhere", "proposal_closed"];
/// The next try after a sign that the server did not hear.
const AGAIN: Duration = Duration::from_secs(5);
const LIMIT: Duration = Duration::from_secs(5);

/// Gives the signs until it is dropped, or the server says that another process leads or that the proposal is
/// closed. Any other refusal may pass while the program still works.
pub(super) struct Beats {
    done: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl Beats {
    /// Begins to say, by this `client` and `every` so often, that `hand` leads the publication of the
    /// `proposal`.
    ///
    /// # Errors
    /// The system gives no thread for it.
    pub(super) fn start(
        client: Client,
        proposal: ProposalId,
        hand: Hand,
        every: Duration,
    ) -> io::Result<Self> {
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let (done, is_done) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("yw-publication-heartbeat".to_owned())
            .spawn(move || beat(&runtime, &client, (proposal, &hand), every, &is_done))?;
        Ok(Self {
            done,
            thread: Some(thread),
        })
    }
}

impl Drop for Beats {
    fn drop(&mut self) {
        let _ = self.done.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn beat(
    runtime: &Runtime,
    client: &Client,
    (proposal, hand): (ProposalId, &Hand),
    every: Duration,
    is_done: &Receiver<()>,
) {
    let mut next = every;
    while is_done.recv_timeout(next) == Err(RecvTimeoutError::Timeout) {
        let sign = client.beat_publication(proposal, hand);
        let heard = runtime.block_on(async { tokio::time::timeout(LIMIT, sign).await });
        next = match heard {
            Ok(Ok(_)) => every,
            Ok(Err(error)) if OVER.contains(&error.code()) => {
                tracing::debug!(%error, "the publication is not led by this process any more");
                return;
            }
            Ok(Err(error)) if !error.is_unavailable() => {
                tracing::debug!(%error, "the server refused a sign of life");
                every
            }
            Ok(Err(_)) | Err(_) => AGAIN.min(every),
        };
    }
}

#[cfg(test)]
#[path = "beats_tests.rs"]
mod tests;
