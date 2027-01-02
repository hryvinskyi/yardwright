//! One connection: what comes on it goes to the rooms of the documents it has open, and what they tell goes out.

use std::collections::BTreeMap;
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message as Frame, WebSocket, close_code};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::time::{Instant, MissedTickBehavior, interval, timeout};

use yw_app::AppError;
use yw_app::error::DocumentRefused;
use yw_app::use_cases::{LivePerson, SignedIn};
use yw_domain::ids::DocumentId;
use yw_joint_text::{GuestId, Message, Writer};

use super::Shared;
use super::frames::{Closing, Open, Person, Said, Tells};
use super::line::{Exchange, Line, LineEnd, Waiting, text};
use super::room::{Inside, Joining};
use crate::stream::{MemberSlot, StopSignal};

/// The longest message, which a whole text may come in.
pub const MOST_MESSAGE: usize = 16 * 1024 * 1024;

/// The longest message that is not a whole text.
const MOST_CHANGE: usize = 2 * 1024 * 1024;

/// How long one message may take to go out.
const SENT_WITHIN: Duration = Duration::from_secs(60);

/// How long a document waits for its turn to be opened.
const OPENED_WITHIN: Duration = Duration::from_secs(20);

/// How long a whole text on its way counts among those of the server.
const SENT_MOSTLY_WITHIN: Duration = Duration::from_secs(5);

/// How long the rooms have to store and tell everything once the server stops.
const STOPPED_WITHIN: Duration = Duration::from_secs(5);

/// How long the last words may take to go out.
const SAID_WITHIN: Duration = Duration::from_secs(3);

/// How often it is looked whether the rooms are done once the server stops.
const STOPPED_YET: Duration = Duration::from_millis(20);

/// A document that is open on the connection.
struct Channel {
    guest: GuestId,
    room: mpsc::Sender<Inside>,
    /// Whether what was missing here has come, which may be as long as a whole text.
    has_caught_up: bool,
    _place: MemberSlot,
}

/// The documents that are open, by their channels.
#[derive(Clone, Default)]
struct Channels(Arc<Mutex<BTreeMap<u32, Channel>>>);

impl Channels {
    fn all(&self) -> MutexGuard<'_, BTreeMap<u32, Channel>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, channel: u32) -> Option<(GuestId, mpsc::Sender<Inside>)> {
        let all = self.all();
        let channel = all.get(&channel)?;
        Some((channel.guest, channel.room.clone()))
    }

    /// Whether this may be longer than a change: once for each opening of a document, when it is what was
    /// missing here.
    fn may_be_whole(&self, channel: u32, message: &Message) -> bool {
        match message {
            Message::Missing(_) => {
                let mut all = self.all();
                let channel = all.get_mut(&channel);
                channel.is_none_or(|channel| !std::mem::replace(&mut channel.has_caught_up, true))
            }
            Message::AskMissing(_)
            | Message::Change(_)
            | Message::Presence(_)
            | Message::AskPresence => false,
        }
    }

    /// Frees the channel, unless it is free already; whether it did.
    fn free(&self, channel: u32, guest: GuestId) -> bool {
        let mut all = self.all();
        let is_theirs = all.get(&channel).is_some_and(|one| one.guest == guest);
        if is_theirs {
            all.remove(&channel);
        }
        is_theirs
    }
}

/// How many messages may still come now.
struct Allowance {
    left: u32,
    most: u32,
    a_second: u32,
    counted: Instant,
}

impl Allowance {
    fn of(a_second: u32) -> Self {
        let most = a_second.saturating_mul(2);
        Self {
            left: most,
            most,
            a_second,
            counted: Instant::now(),
        }
    }

    /// Whether one more may come.
    fn take(&mut self) -> bool {
        let each = Duration::from_secs(1) / self.a_second.max(1);
        let passed = self.counted.elapsed().as_nanos() / each.as_nanos().max(1);
        let back = u32::try_from(passed).unwrap_or(self.most).min(self.most);
        if back > 0 {
            self.left = self.left.saturating_add(back).min(self.most);
            self.counted = if self.left == self.most {
                Instant::now()
            } else {
                self.counted + each * back
            };
        }
        let may = self.left > 0;
        self.left = self.left.saturating_sub(1);
        may
    }
}

/// Serves a connection until it ends.
pub(super) async fn serve(shared: &Arc<Shared>, socket: WebSocket, by: SignedIn, who: LivePerson) {
    let (sink, stream) = socket.split();
    let (line, line_end, ended) = Line::new(shared.options.most_waiting);
    line.tell(&Tells::Welcome(Person::of(&who)));
    let channels = Channels::default();
    let mut sending = tokio::spawn(send(sink, line_end, line.clone(), channels.clone()));
    let connection = Connection {
        shared,
        by,
        who,
        line: line.clone(),
        channels: channels.clone(),
        last_channel: None,
        own_exchange: Arc::new(Semaphore::new(1)),
        allowance: Allowance::of(shared.options.messages_a_second),
        heard: Instant::now(),
    };
    let why = connection.listen(stream, ended).await;
    let open = std::mem::take(&mut *channels.all());
    for channel in open.into_values() {
        // A room that is gone has nobody in it.
        drop(channel.room.send(Inside::Leave(channel.guest)).await);
    }
    line.finish(why);
    if timeout(SAID_WITHIN, &mut sending).await.is_err() {
        sending.abort();
    }
    tracing::debug!(?why, "a connection to open documents ended");
}

/// Tells somebody who cannot be served why, and ends the connection.
pub(super) async fn refuse(mut socket: WebSocket, why: Closing) {
    let said = timeout(SAID_WITHIN, async {
        if let Some(told) = text(&Tells::Closed {
            channel: None,
            code: why,
        }) {
            socket.send(told).await?;
        }
        socket.send(Frame::Close(Some(closing(why)))).await
    });
    // Whoever does not listen needs to be told nothing.
    drop(said.await);
}

fn closing(why: Closing) -> CloseFrame {
    CloseFrame {
        code: match why {
            Closing::Stopping => close_code::AWAY,
            Closing::TooManyConnections | Closing::Busy => close_code::AGAIN,
            Closing::Failed => close_code::ERROR,
            Closing::Malformed
            | Closing::NotText
            | Closing::Gap
            | Closing::WriterTaken
            | Closing::Replaced
            | Closing::DocumentTooLarge
            | Closing::NotFound
            | Closing::NotANote
            | Closing::DocumentRemoved
            | Closing::BegunAnew
            | Closing::KnowledgeOff
            | Closing::ProjectClosed
            | Closing::SignedOut
            | Closing::TooManyDocuments
            | Closing::TooFast
            | Closing::TooSlow
            | Closing::Silent => close_code::POLICY,
        },
        reason: "".into(),
    }
}

/// Waits until the connection is to end, and says why it is.
async fn told_to_end(ended: &mut watch::Receiver<Option<Closing>>) -> Closing {
    let end = ended.wait_for(Option::is_some).await;
    end.ok().and_then(|end| *end).unwrap_or(Closing::Failed)
}

/// Sends out what waits, until the last of it or until the connection takes nothing any more.
async fn send(
    mut sink: SplitSink<WebSocket, Frame>,
    mut waiting: LineEnd,
    line: Line,
    channels: Channels,
) {
    while let Some(next) = waiting.next().await {
        let (frame, size) = match next {
            Waiting::Frame(frame, size) => (Some(frame), size),
            Waiting::Sent(exchange) => {
                drop(exchange);
                (None, 0)
            }
            Waiting::Free(channel, guest) => {
                channels.free(channel, guest);
                (None, 0)
            }
            Waiting::Closed(channel, guest, code) => {
                let is_open = channels.free(channel, guest);
                let closed = Tells::Closed {
                    channel: Some(channel),
                    code,
                };
                (is_open.then(|| text(&closed)).flatten(), 0)
            }
            Waiting::Last(why) => {
                let closed = Tells::Closed {
                    channel: None,
                    code: why,
                };
                let last = text(&closed).into_iter();
                for frame in last.chain([Frame::Close(Some(closing(why)))]) {
                    if sink.send(frame).await.is_err() {
                        break;
                    }
                }
                return;
            }
        };
        if let Some(frame) = frame
            && !matches!(timeout(SENT_WITHIN, sink.send(frame)).await, Ok(Ok(())))
        {
            return line.end(Closing::TooSlow);
        }
        waiting.gone(size);
    }
}

/// The side that listens.
struct Connection<'s> {
    shared: &'s Arc<Shared>,
    by: SignedIn,
    who: LivePerson,
    line: Line,
    channels: Channels,
    last_channel: Option<u32>,
    own_exchange: Arc<Semaphore>,
    allowance: Allowance,
    heard: Instant,
}

impl Connection<'_> {
    /// Takes what comes until the connection is to end, and says why it is.
    async fn listen(
        mut self,
        mut stream: SplitStream<WebSocket>,
        mut ended: watch::Receiver<Option<Closing>>,
    ) -> Closing {
        let mut stop = self.shared.stop.clone();
        let options = &self.shared.options;
        let mut ping = interval(options.ping);
        let mut look_again = interval(options.look_again);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        look_again.set_missed_tick_behavior(MissedTickBehavior::Delay);
        look_again.reset();
        loop {
            let went_on = tokio::select! {
                biased;
                () = stop.stopped() => {
                    self.wait_for_rooms().await;
                    ControlFlow::Break(Closing::Stopping)
                }
                why = told_to_end(&mut ended) => ControlFlow::Break(why),
                _ = ping.tick() => {
                    self.line.ping();
                    if self.heard.elapsed() > options.silence {
                        ControlFlow::Break(Closing::Silent)
                    } else {
                        ControlFlow::Continue(())
                    }
                }
                _ = look_again.tick() => self.may_go_on().await,
                frame = stream.next() => match frame {
                    Some(Ok(frame)) => self.take(frame, &mut stop).await,
                    // It was closed there, or broke off.
                    Some(Err(_)) | None => ControlFlow::Break(Closing::Silent),
                },
            };
            if let ControlFlow::Break(why) = went_on {
                return why;
            }
        }
    }

    /// Waits until every room has told what it stored and closed its document.
    async fn wait_for_rooms(&self) {
        let closed = async {
            while !self.channels.all().is_empty() {
                tokio::time::sleep(STOPPED_YET).await;
            }
        };
        if timeout(STOPPED_WITHIN, closed).await.is_err() {
            tracing::warn!("a connection ended before it was told what is stored");
        }
    }

    /// Whether the person may still write in the project.
    async fn may_go_on(&self) -> ControlFlow<Closing> {
        match self.shared.app.write_live.who(&self.by).await {
            Ok(_) => ControlFlow::Continue(()),
            Err(AppError::Unauthorized) => ControlFlow::Break(Closing::SignedOut),
            Err(AppError::ProjectMoved { .. } | AppError::ProjectEnds { .. }) => {
                ControlFlow::Break(Closing::ProjectClosed)
            }
            Err(AppError::Document(refused)) if *refused == DocumentRefused::Off => {
                ControlFlow::Break(Closing::KnowledgeOff)
            }
            Err(error) => {
                // What they write is checked once more when it is stored.
                tracing::error!(code = error.code(), error = ?error, "whether somebody may still write live could not be read");
                ControlFlow::Continue(())
            }
        }
    }

    async fn take(&mut self, frame: Frame, stop: &mut StopSignal) -> ControlFlow<Closing> {
        self.heard = Instant::now();
        if !self.allowance.take() {
            return ControlFlow::Break(Closing::TooFast);
        }
        match frame {
            Frame::Text(words) => match serde_json::from_str(&words) {
                Ok(Said::Open(open)) => self.open(open, stop).await,
                Ok(Said::Close { channel }) => {
                    let gone = self.channels.all().remove(&channel);
                    if let Some(Channel { guest, room, .. }) = gone {
                        drop(room.send(Inside::Leave(guest)).await);
                    }
                    ControlFlow::Continue(())
                }
                Ok(Said::Unknown) => ControlFlow::Continue(()),
                Err(_) => ControlFlow::Break(Closing::Malformed),
            },
            Frame::Binary(bytes) => self.pass_on(&bytes).await,
            Frame::Ping(_) | Frame::Pong(_) => ControlFlow::Continue(()),
            Frame::Close(_) => ControlFlow::Break(Closing::Silent),
        }
    }

    /// Gives what is said of a text to its room.
    async fn pass_on(&self, bytes: &[u8]) -> ControlFlow<Closing> {
        let Ok((channel, message)) = Message::read(bytes) else {
            return ControlFlow::Break(Closing::Malformed);
        };
        if !self.channels.may_be_whole(channel, &message) && bytes.len() > MOST_CHANGE {
            return ControlFlow::Break(Closing::Malformed);
        }
        // One that was closed just now may still be written into.
        if let Some((guest, room)) = self.channels.get(channel)
            && room.send(Inside::Said(guest, message)).await.is_err()
        {
            self.line.close(channel, guest, Closing::Failed);
        }
        ControlFlow::Continue(())
    }

    async fn open(&mut self, open: Open, stop: &mut StopSignal) -> ControlFlow<Closing> {
        let Open {
            channel,
            document,
            writer: number,
            held,
        } = open;
        let writer = Writer::of(number);
        let is_new = self.last_channel.is_none_or(|last| last < channel);
        if !is_new || writer.number() != number {
            return ControlFlow::Break(Closing::Malformed);
        }
        self.last_channel = Some(channel);
        let held = match held.map(|held| held.read()) {
            Some(None) => return ControlFlow::Break(Closing::Malformed),
            Some(held) => held,
            None => None,
        };
        let refused = |why| {
            self.line.tell(&Tells::Closed {
                channel: Some(channel),
                code: why,
            });
            ControlFlow::Continue(())
        };
        if self.channels.all().len() >= self.shared.options.documents_of_connection {
            return refused(Closing::TooManyDocuments);
        }
        let exchange = tokio::select! {
            () = stop.stopped() => return refused(Closing::Stopping),
            exchange = timeout(OPENED_WITHIN, self.exchange()) => exchange.ok().flatten(),
        };
        let Some(exchange) = exchange else {
            return refused(Closing::Busy);
        };
        self.may_go_on().await?;
        let project = self.by.actor.project;
        let most = self.shared.options.documents_of_member;
        let of_members = &self.shared.documents_of_members;
        let Some(place) = of_members.take(project, self.by.actor.member, most) else {
            return refused(Closing::TooManyDocuments);
        };
        let Some(room) = self.shared.room(project, DocumentId(document)) else {
            return refused(Closing::TooManyDocuments);
        };
        let guest = self.shared.new_guest();
        let joining = Joining {
            guest,
            channel,
            line: self.line.clone(),
            by: self.by.clone(),
            who: self.who.clone(),
            writer,
            held,
            exchange,
        };
        let seat = Channel {
            guest,
            room: room.clone(),
            has_caught_up: false,
            _place: place,
        };
        self.channels.all().insert(channel, seat);
        if room.send(Inside::Join(Box::new(joining))).await.is_err() {
            self.line.close(channel, guest, Closing::Failed);
        }
        ControlFlow::Continue(())
    }

    /// Waits for the right to have a whole text on its way.
    async fn exchange(&self) -> Option<Exchange> {
        let own = Arc::clone(&self.own_exchange).acquire_owned().await.ok()?;
        let all = Arc::clone(&self.shared.exchanges)
            .acquire_owned()
            .await
            .ok()?;
        Some(Exchange::new(own, all, SENT_MOSTLY_WITHIN))
    }
}
