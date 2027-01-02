//! The documents that people have open in their editors, and the connections they have them open on.
//!
//! A connection carries any number of documents. Each document that somebody has open has a room, a task that holds
//! its text in memory and passes on what each of them writes once it is stored. The truth is in the database: a room
//! can be lost at any time, and whoever was in it opens the document again. What changes a document in another way
//! knows nothing of its room, which looks at the database after every event of the project and now and then.

mod connection;
pub mod frames;
mod line;
mod pen;
mod room;
mod watching;

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::extract::ws::WebSocket;
use tokio::sync::{Semaphore, broadcast, mpsc, watch};
use tokio::time::Instant;

use yw_app::public_url::PublicUrl;
use yw_app::use_cases::{LivePerson, SignedIn, UseCases};
use yw_domain::ids::{DocumentId, ProjectId};
use yw_joint_text::GuestId;

use crate::adapters::Wakeup;
use crate::stream::{OpenPerMember, StopSignal};

pub use connection::MOST_MESSAGE;

use frames::Closing;
use pen::Pen;
use room::{Inside, RoomTask};

/// How many messages to one room may wait. Whoever brings another one waits.
const ROOM_INBOX: usize = 256;

/// How open documents are served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveOptions {
    /// The address people open yw at. A browser of another site may not connect; without an address, one whose
    /// site is not the host it asks.
    pub public_url: Option<PublicUrl>,
    /// How many connections may be open.
    pub connections: usize,
    /// How many of them one member may have.
    pub connections_of_member: usize,
    /// How many documents a connection may have open.
    pub documents_of_connection: usize,
    /// How many documents one member may have open on all of theirs.
    pub documents_of_member: usize,
    /// How many documents may be open.
    pub documents: usize,
    /// How many whole texts may set out at once. One that is taken slowly soon counts for its connection only.
    pub exchanges: usize,
    /// How many bytes may wait for a connection that takes them slowly.
    pub most_waiting: usize,
    /// How many messages a connection may send in a second, and twice as many in a row.
    pub messages_a_second: u32,
    /// How long what people write is gathered before it is stored.
    pub beat: Duration,
    /// How often a connection is asked whether it is there.
    pub ping: Duration,
    /// How long nothing may be heard of one.
    pub silence: Duration,
    /// How often it is asked again whether the person may still write, and where the documents stand.
    pub look_again: Duration,
    /// How long a document that nobody has open stays in memory.
    pub idle: Duration,
}

impl Default for LiveOptions {
    fn default() -> Self {
        Self {
            public_url: None,
            connections: 128,
            connections_of_member: 8,
            documents_of_connection: 64,
            documents_of_member: 128,
            documents: 512,
            exchanges: 4,
            most_waiting: 8 * 1024 * 1024,
            messages_a_second: 200,
            beat: Duration::from_millis(200),
            ping: Duration::from_secs(20),
            silence: Duration::from_secs(60),
            look_again: Duration::from_secs(30),
            idle: Duration::from_secs(60),
        }
    }
}

/// The open documents of a server.
#[derive(Clone)]
pub struct LiveDocuments(Arc<Shared>);

/// What the tasks that serve open documents share.
struct Shared {
    app: Arc<UseCases>,
    options: LiveOptions,
    stop: StopSignal,
    pen: Pen,
    /// How each room is reached.
    rooms: Mutex<BTreeMap<(ProjectId, DocumentId), mpsc::Sender<Inside>>>,
    guests: AtomicU64,
    /// What the beats of all rooms are counted from, so that they store what they have together.
    began: Instant,
    connections: Arc<Semaphore>,
    of_members: Arc<OpenPerMember>,
    documents_of_members: Arc<OpenPerMember>,
    exchanges: Arc<Semaphore>,
    /// How many rooms and connections there are.
    running: watch::Sender<usize>,
}

impl LiveDocuments {
    /// Serves documents until `stop` is given.
    pub fn new(app: Arc<UseCases>, stop: StopSignal, options: LiveOptions) -> Self {
        Self(Arc::new(Shared {
            pen: Pen::new(Arc::clone(&app)),
            app,
            stop,
            rooms: Mutex::default(),
            guests: AtomicU64::new(0),
            began: Instant::now(),
            connections: Arc::new(Semaphore::new(options.connections)),
            of_members: Arc::default(),
            documents_of_members: Arc::default(),
            exchanges: Arc::new(Semaphore::new(options.exchanges)),
            running: watch::Sender::new(0),
            options,
        }))
    }

    /// The address people open yw at, when the operator named it.
    pub fn public_url(&self) -> Option<&PublicUrl> {
        self.0.options.public_url.as_ref()
    }

    /// Looks where the open documents stand, each time `wakeups` tells of an event and now and then, until the
    /// server stops.
    pub async fn watch(self, wakeups: broadcast::Receiver<Wakeup>) {
        watching::watch(&self.0, wakeups).await;
    }

    /// Serves the connection of somebody until it ends.
    pub async fn serve(self, socket: WebSocket, by: SignedIn, who: LivePerson) {
        let _running = Running::begun(&self.0);
        let most = self.0.options.connections_of_member;
        let place = self
            .0
            .of_members
            .take(by.actor.project, by.actor.member, most);
        let permit = Arc::clone(&self.0.connections).try_acquire_owned();
        match (place, permit) {
            (Some(_place), Ok(_permit)) => connection::serve(&self.0, socket, by, who).await,
            (None, _) | (_, Err(_)) => {
                connection::refuse(socket, Closing::TooManyConnections).await
            }
        }
    }

    /// Resolves once every room has stored what it had and every connection is closed, after the stop was given.
    pub async fn ended(&self) {
        let mut running = self.0.running.subscribe();
        // The sender is among what is shared, so waiting does not fail.
        drop(running.wait_for(|running| *running == 0).await);
    }
}

impl Shared {
    fn new_guest(&self) -> GuestId {
        GuestId(self.guests.fetch_add(1, Ordering::Relaxed))
    }

    fn rooms(&self) -> MutexGuard<'_, BTreeMap<(ProjectId, DocumentId), mpsc::Sender<Inside>>> {
        self.rooms.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The way into the room of a document, which is opened when there is none; `None` when there are too many.
    fn room(
        self: &Arc<Self>,
        project: ProjectId,
        document: DocumentId,
    ) -> Option<mpsc::Sender<Inside>> {
        let mut rooms = self.rooms();
        let count = rooms.len();
        match rooms.entry((project, document)) {
            Entry::Occupied(room) => Some(room.get().clone()),
            Entry::Vacant(_) if count >= self.options.documents => None,
            Entry::Vacant(place) => {
                let (way_in, inbox) = mpsc::channel(ROOM_INBOX);
                place.insert(way_in.clone());
                let task = RoomTask::new(Arc::clone(self), project, document, inbox);
                let running = Running::begun(self);
                tokio::spawn(async move {
                    task.run().await;
                    drop(running);
                });
                Some(way_in)
            }
        }
    }

    /// When what was written by now is stored.
    fn next_beat(&self) -> Instant {
        let beat = self.options.beat.as_nanos().max(1);
        let past = self.began.elapsed().as_nanos() % beat;
        let left = u64::try_from(beat - past).unwrap_or(u64::MAX);
        Instant::now() + Duration::from_nanos(left)
    }
}

/// Counts a room or a connection for as long as it is there.
struct Running(Arc<Shared>);

impl Running {
    fn begun(shared: &Arc<Shared>) -> Self {
        shared.running.send_modify(|running| *running += 1);
        Self(Arc::clone(shared))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.running.send_modify(|running| *running -= 1);
    }
}
