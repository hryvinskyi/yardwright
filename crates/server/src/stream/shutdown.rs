//! How the open streams learn that the server stops.

use tokio::sync::watch;

/// Tells every open stream that the server is stopping.
#[derive(Debug)]
pub struct Shutdown {
    sender: watch::Sender<bool>,
}

impl Shutdown {
    /// A shutdown not yet given.
    pub fn new() -> Self {
        let (sender, _) = watch::channel(false);
        Self { sender }
    }

    /// The signal the streams wait on.
    pub fn signal(&self) -> StopSignal {
        StopSignal(self.sender.subscribe())
    }

    /// Ends every stream, open now or opened later.
    pub fn stop(&self) {
        self.sender.send_replace(true);
    }
}

impl Default for Shutdown {
    fn default() -> Self {
        Self::new()
    }
}

/// What a stream waits on to learn the server is stopping.
#[derive(Debug, Clone)]
pub struct StopSignal(watch::Receiver<bool>);

impl StopSignal {
    /// Whether the shutdown was given.
    pub fn is_given(&self) -> bool {
        *self.0.borrow()
    }

    /// Resolves once the shutdown is given. If the [`Shutdown`] is dropped without being given, it
    /// never resolves.
    pub async fn stopped(&mut self) {
        loop {
            if *self.0.borrow_and_update() {
                return;
            }
            if self.0.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}
