//! What waits to go out to one connection. Nobody who puts something there waits for the connection, so one that
//! takes nothing holds up nobody; once too much waits for it, it is closed.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::ws::Message as Frame;
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot, watch};
use tokio::time::timeout;

use yw_joint_text::{GuestId, Message};

use super::frames::{Closing, Tells};

/// The right to have one whole text on its way, which is given back once the text has gone.
#[derive(Debug)]
pub(super) struct Exchange {
    /// Among those of the connection.
    _own: OwnedSemaphorePermit,
    /// Dropped when it has gone.
    _gone: oneshot::Sender<()>,
}

impl Exchange {
    /// One of the connection's and one of the server's. The server's is given back after `most` at the latest, so
    /// that whoever takes their text slowly holds up no other.
    pub(super) fn new(
        own: OwnedSemaphorePermit,
        of_server: OwnedSemaphorePermit,
        most: Duration,
    ) -> Self {
        let (gone, has_gone) = oneshot::channel();
        tokio::spawn(async move {
            // Either way the turn is over.
            drop(timeout(most, has_gone).await);
            drop(of_server);
        });
        Self {
            _own: own,
            _gone: gone,
        }
    }
}

/// One thing that waits.
#[derive(Debug)]
pub(super) enum Waiting {
    /// A message, and what it counts for.
    Frame(Frame, usize),
    /// What was sent before this was a whole text.
    Sent(Exchange),
    /// The document of the channel is closed, for this opening of it.
    Closed(u32, GuestId, Closing),
    /// The channel is free again. Its program was told so in other words.
    Free(u32, GuestId),
    /// The connection ends.
    Last(Closing),
}

/// The end at which things are put.
#[derive(Debug, Clone)]
pub(super) struct Line {
    out: mpsc::UnboundedSender<Waiting>,
    /// How many bytes wait.
    bytes: Arc<AtomicUsize>,
    most: usize,
    end: Arc<watch::Sender<Option<Closing>>>,
}

/// The end at which they are taken.
#[derive(Debug)]
pub(super) struct LineEnd {
    waiting: mpsc::UnboundedReceiver<Waiting>,
    bytes: Arc<AtomicUsize>,
}

impl Line {
    /// A line on which `most` bytes may wait, and what tells that the connection is to end.
    pub(super) fn new(most: usize) -> (Self, LineEnd, watch::Receiver<Option<Closing>>) {
        let (out, waiting) = mpsc::unbounded_channel();
        let (end, ended) = watch::channel(None);
        let bytes = Arc::new(AtomicUsize::new(0));
        let line = Self {
            out,
            bytes: Arc::clone(&bytes),
            most,
            end: Arc::new(end),
        };
        (line, LineEnd { waiting, bytes }, ended)
    }

    pub(super) fn tell(&self, tells: &Tells) {
        if let Some(frame) = text(tells) {
            self.put(frame);
        }
    }

    pub(super) fn ping(&self) {
        self.put(Frame::Ping(Vec::new().into()));
    }

    /// Sends a message about the text of a channel. A whole text that has an `exchange` counts for nothing: a
    /// connection has one of them at a time.
    pub(super) fn say(&self, channel: u32, message: &Message, exchange: Option<Exchange>) {
        let frame = Frame::Binary(message.bytes(channel).into());
        match exchange {
            None => self.put(frame),
            Some(exchange) => {
                self.push(Waiting::Frame(frame, 0));
                self.push(Waiting::Sent(exchange));
            }
        }
    }

    pub(super) fn close(&self, channel: u32, guest: GuestId, why: Closing) {
        self.push(Waiting::Closed(channel, guest, why));
        if why == Closing::SignedOut {
            self.end(why);
        }
    }

    /// Frees the channel of somebody who did not get the document open.
    pub(super) fn let_go(&self, channel: u32, guest: GuestId) {
        self.push(Waiting::Free(channel, guest));
    }

    /// The last thing that goes out.
    pub(super) fn finish(&self, why: Closing) {
        self.push(Waiting::Last(why));
    }

    /// Has the connection end.
    pub(super) fn end(&self, why: Closing) {
        self.end.send_if_modified(|end| {
            let is_first = end.is_none();
            end.get_or_insert(why);
            is_first
        });
    }

    fn put(&self, frame: Frame) {
        let size = size_of(&frame);
        let before = self.bytes.fetch_add(size, Ordering::Relaxed);
        if before.saturating_add(size) > self.most {
            self.end(Closing::TooSlow);
        } else {
            self.push(Waiting::Frame(frame, size));
        }
    }

    fn push(&self, waiting: Waiting) {
        // Once nobody takes things any more, the connection is over.
        drop(self.out.send(waiting));
    }
}

impl LineEnd {
    pub(super) async fn next(&mut self) -> Option<Waiting> {
        self.waiting.recv().await
    }

    /// Something that counted for so much has gone.
    pub(super) fn gone(&self, size: usize) {
        self.bytes.fetch_sub(size, Ordering::Relaxed);
    }
}

fn size_of(frame: &Frame) -> usize {
    match frame {
        Frame::Text(text) => text.len(),
        Frame::Binary(bytes) | Frame::Ping(bytes) | Frame::Pong(bytes) => bytes.len(),
        Frame::Close(_) => 0,
    }
}

/// The message that says this.
pub(super) fn text(tells: &Tells) -> Option<Frame> {
    match serde_json::to_string(tells) {
        Ok(text) => Some(Frame::Text(text.into())),
        Err(error) => {
            tracing::error!(error = %error, "a message to an open document could not be written");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::Semaphore;

    use super::*;

    #[tokio::test]
    async fn whoever_takes_a_text_slowly_holds_up_no_other_connection() {
        let [own, server] = [1, 1].map(|permits| Arc::new(Semaphore::new(permits)));
        let take = async |all: &Arc<Semaphore>| Arc::clone(all).acquire_owned().await.unwrap();
        for (most, is_taken) in [(10, false), (3_600_000, true)] {
            let most = Duration::from_millis(most);
            let exchange = Exchange::new(take(&own).await, take(&server).await, most);
            if is_taken {
                drop(exchange);
            } else {
                drop(take(&server).await);
                assert_eq!(own.available_permits(), 0, "its own next text waits");
                drop(exchange);
            }
            let next = timeout(Duration::from_secs(10), server.acquire()).await;
            assert!(next.is_ok());
        }
    }
}
