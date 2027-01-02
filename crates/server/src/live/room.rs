//! One open document: the task that holds its text and serves those who have it open.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use futures_util::FutureExt;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::{Instant, sleep_until};

use yw_app::AppError;
use yw_app::error::DocumentRefused;
use yw_app::ports::StoreError;
use yw_app::records::LiveMark;
use yw_app::use_cases::{
    Held, Joined, LiveDocument, LiveLook, LivePerson, LiveRefused, LiveWriting, RejoinBase,
    SignedIn,
};
use yw_domain::document::{ContentDigest, Document};
use yw_domain::ids::{DocumentId, ProjectId, VersionId};
use yw_joint_text::{
    Arrival, ChangeRefused, Damaged, GuestId, JointText, Known, Left, Message, Out, PersonId, Room,
    Writer,
};

use super::Shared;
use super::frames::{Closing, OpenedText, Person, Present, Tells};
use super::line::{Exchange, Line};
use super::pen::Answers;
use crate::stream::StopSignal;

/// What a room is told.
pub(super) enum Inside {
    /// Somebody opens the document.
    Join(Box<Joining>),
    /// Somebody who has it open sent this.
    Said(GuestId, Message),
    /// Somebody closed it.
    Leave(GuestId),
    /// The document stands here, or takes nothing any more.
    Look(Result<LiveLook, LiveRefused>),
}

/// Somebody who opens a document.
pub(super) struct Joining {
    pub(super) guest: GuestId,
    pub(super) channel: u32,
    pub(super) line: Line,
    pub(super) by: SignedIn,
    pub(super) who: LivePerson,
    pub(super) writer: Writer,
    /// How far they know the text, and what they have of it from before.
    pub(super) held: Option<(Known, Held)>,
    pub(super) exchange: Exchange,
}

/// Somebody who has the document open.
struct Seat {
    channel: u32,
    line: Line,
    who: LivePerson,
    /// Their right to get the whole text, until they have got it.
    exchange: Option<Exchange>,
}

/// The text, and where the document stood when it was read from the database last.
struct Text {
    room: Room,
    document: Document,
    mark: LiveMark,
    /// The version that was told last, and whether its text was told.
    told: (VersionId, bool),
}

/// The task of one document.
pub(super) struct RoomTask {
    shared: Arc<Shared>,
    project: ProjectId,
    id: DocumentId,
    inbox: mpsc::Receiver<Inside>,
    text: Option<Text>,
    seats: BTreeMap<GuestId, Seat>,
    /// Who sent what waits to be stored, also once they have left.
    writers: BTreeMap<GuestId, SignedIn>,
    saving: Option<Saving>,
    /// What was being stored when everybody was sent away. The text is not read from the database before it is
    /// there.
    unfinished: Option<Saving>,
    /// When what waits is stored.
    beat: Option<Instant>,
    /// Since when nobody is here.
    empty_since: Instant,
}

/// What is being stored.
struct Saving {
    /// Who sent each thing.
    from: Vec<GuestId>,
    answers: JoinHandle<Option<Answers>>,
}

impl RoomTask {
    pub(super) fn new(
        shared: Arc<Shared>,
        project: ProjectId,
        id: DocumentId,
        inbox: mpsc::Receiver<Inside>,
    ) -> Self {
        Self {
            shared,
            project,
            id,
            inbox,
            text: None,
            seats: BTreeMap::new(),
            writers: BTreeMap::new(),
            saving: None,
            unfinished: None,
            beat: None,
            empty_since: Instant::now(),
        }
    }

    /// Serves the document until nobody has had it open for a while, or the server stops.
    pub(super) async fn run(mut self) {
        let mut stop = self.shared.stop.clone();
        while AssertUnwindSafe(self.serve(&mut stop))
            .catch_unwind()
            .await
            .is_err()
        {
            tracing::error!(project = %self.project, document = %self.id, "an open document failed");
            self.close_all(Closing::Failed);
        }
    }

    async fn serve(&mut self, stop: &mut StopSignal) {
        loop {
            let idle = self.empty_since + self.shared.options.idle;
            let (has_beat, is_empty) = (self.beat.is_some(), self.is_empty());
            tokio::select! {
                biased;
                () = stop.stopped() => return self.stop().await,
                answers = stored(&mut self.saving) => self.stored(answers).await,
                () = sleep_until(self.beat.unwrap_or(idle)), if has_beat && self.saving.is_none() => {
                    self.store();
                }
                told = self.inbox.recv() => match told {
                    Some(told) => self.take(told).await,
                    None => return,
                },
                () = sleep_until(idle), if is_empty => {
                    if self.leave_memory().await {
                        return;
                    }
                }
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.seats.is_empty()
            && self.saving.is_none()
            && self.text.as_ref().is_none_or(|text| text.room.is_empty())
    }

    async fn take(&mut self, told: Inside) {
        if !self.seats.is_empty() {
            self.empty_since = Instant::now();
        }
        match told {
            Inside::Join(joining) => {
                let (channel, guest, line) = (joining.channel, joining.guest, joining.line.clone());
                if let Err(why) = self.join(*joining).await {
                    line.close(channel, guest, why);
                }
            }
            Inside::Said(guest, message) => {
                if let Some(text) = &mut self.text {
                    let out = text.room.take(guest, message);
                    self.carry_out(out);
                    self.beat.get_or_insert_with(|| self.shared.next_beat());
                }
            }
            Inside::Leave(guest) => {
                if self.seats.remove(&guest).is_some()
                    && let Some(text) = &mut self.text
                {
                    let out = text.room.leave(guest);
                    self.carry_out(Ok(out));
                }
            }
            Inside::Look(look) => self.looked(look).await,
        }
    }

    async fn join(&mut self, joining: Joining) -> Result<(), Closing> {
        let Joining {
            guest,
            channel,
            line,
            by,
            who,
            writer,
            held,
            exchange,
        } = joining;
        self.finish_storing().await;
        let write = &self.shared.app.write_live;
        let person = PersonId(by.actor.member.0);
        let (known, live, joined) = match held {
            None => {
                let live = write.open(self.project, self.id).await;
                (
                    Known::default(),
                    live.map_err(|error| self.why(&error))?,
                    Joined::Opened,
                )
            }
            Some((known, held)) => {
                let lineage = held.lineage;
                let joined = write.join(self.project, self.id, held).await;
                let (live, joined) = joined.map_err(|error| self.why(&error))?;
                if let Joined::Rejoin(base) = joined {
                    let is_same_text = live.state.mark.lineage == lineage;
                    let follow = if is_same_text {
                        1 + live.edits.len()
                    } else {
                        0
                    };
                    line.tell(&rejoin(channel, base, follow));
                    if is_same_text {
                        line.say(channel, &Message::Missing(live.state.state), Some(exchange));
                        for edit in live.edits {
                            line.say(channel, &Message::Change(edit.change), None);
                        }
                    }
                    line.let_go(channel, guest);
                    return Ok(());
                }
                (known, live, joined)
            }
        };
        self.keep_up(live).await?;
        let Some(text) = &mut self.text else {
            return Err(Closing::Failed);
        };
        let opened = OpenedText {
            channel,
            document: self.id,
            path: text.document.path.clone(),
            version: text.document.head,
            lineage: text.mark.lineage,
            writer: text.mark.writer,
        };
        let known = match joined {
            Joined::Fresh => {
                line.tell(&Tells::Fresh(opened));
                Known::default()
            }
            Joined::Opened | Joined::Rejoin(_) => {
                line.tell(&Tells::Opened(opened));
                known
            }
        };
        self.writers.insert(guest, by);
        let seat = Seat {
            channel,
            line,
            who,
            exchange: Some(exchange),
        };
        self.seats.insert(guest, seat);
        let out = text.room.arrive(Arrival {
            guest,
            person,
            writer,
            known,
        });
        self.carry_out(out);
        Ok(())
    }

    /// Waits for what was being stored when everybody was sent away.
    async fn finish_storing(&mut self) {
        if let Some(unfinished) = self.unfinished.take() {
            // Nobody is left who could be told what became of it.
            drop(unfinished.answers.await);
        }
    }

    /// Puts into the text what the database has of it beyond what is here. Everybody opens a text anew that was
    /// begun anew.
    async fn keep_up(&mut self, live: LiveDocument) -> Result<(), Closing> {
        let LiveDocument {
            document,
            state,
            edits,
        } = live;
        if let Some(text) = &mut self.text
            && text.mark.lineage == state.mark.lineage
        {
            if text.mark != state.mark {
                let stored = edits.iter().map(|edit| edit.change.as_slice());
                let stored = std::iter::once(state.state.as_slice()).chain(stored);
                let out = text.room.catch_up(stored);
                text.mark = state.mark;
                text.document = document;
                self.carry_out(out);
                self.tell_version(edits.is_empty());
            }
            return if self.text.is_some() {
                Ok(())
            } else {
                Err(Closing::Failed)
            };
        }
        self.close_all(Closing::BegunAnew);
        let mark = state.mark;
        let room = read(
            state.state,
            edits.into_iter().map(|edit| edit.change).collect(),
        );
        self.text = Some(Text {
            told: (document.head, true),
            room: Room::new(room.await?),
            document,
            mark,
        });
        Ok(())
    }

    async fn looked(&mut self, look: Result<LiveLook, LiveRefused>) {
        let LiveLook { document, mark } = match look {
            Ok(look) => look,
            Err(why) => return self.close_all(why_refused(why)),
        };
        let Some(text) = &mut self.text else {
            return;
        };
        if document.path != text.document.path {
            text.document.path = document.path.clone();
            for seat in self.seats.values() {
                seat.line.tell(&Tells::Moved {
                    channel: seat.channel,
                    path: document.path.clone(),
                });
            }
        }
        if mark == text.mark && document.head == text.document.head {
            return;
        }
        let live = match self.shared.app.write_live.open(self.project, self.id).await {
            Ok(live) => live,
            Err(AppError::Store(error)) => {
                // What is here is right still; the next look goes on.
                tracing::warn!(project = %self.project, document = %self.id, error = ?error, "an open document could not be read anew");
                return;
            }
            Err(error) => return self.close_all(self.why(&error)),
        };
        if let Err(why) = self.keep_up(live).await {
            self.close_all(why);
        }
    }

    /// Tells everybody the latest version, with its text when nothing was written since.
    fn tell_version(&mut self, is_all_in_it: bool) {
        let Some(text) = &mut self.text else {
            return;
        };
        let is_quiet = is_all_in_it && text.room.has_stored_all();
        let told = (text.document.head, is_quiet);
        if told == text.told {
            return;
        }
        let sha256 = if is_quiet {
            digest(text.room.text())
        } else {
            None
        };
        text.told = told;
        for seat in self.seats.values() {
            seat.line.tell(&Tells::Version {
                channel: seat.channel,
                version: text.document.head,
                writer: text.mark.writer,
                sha256: sha256.clone(),
            });
        }
    }

    /// Has what was written by now stored.
    fn store(&mut self) {
        self.beat = None;
        let Some(text) = &mut self.text else {
            return;
        };
        let Some(unsaved) = text.room.to_save() else {
            let seats = &self.seats;
            self.writers.retain(|guest, _| seats.contains_key(guest));
            return;
        };
        let new = unsaved.iter().filter(|unsaved| !unsaved.change.is_empty());
        let from: Vec<GuestId> = new.clone().map(|unsaved| unsaved.guest).collect();
        let writings = new.map(|unsaved| {
            Some(LiveWriting {
                document: self.id,
                lineage: text.mark.lineage,
                by: self.writers.get(&unsaved.guest)?.clone(),
                change: unsaved.change.clone(),
            })
        });
        let Some(writings) = writings.collect::<Option<Vec<_>>>() else {
            tracing::error!(project = %self.project, document = %self.id, "nobody is known who wrote something");
            return self.close_all(Closing::Failed);
        };
        let (shared, project) = (Arc::clone(&self.shared), self.project);
        // It is a task of its own, as it may store what other rooms brought, which wait for no room.
        let answers = tokio::spawn(async move {
            if writings.is_empty() {
                return Some(Answers::new());
            }
            shared.pen.store(project, writings).await
        });
        self.saving = Some(Saving { from, answers });
    }

    async fn stored(&mut self, (from, answers): (Vec<GuestId>, Option<Answers>)) {
        let Some(answers) = answers else {
            return self.close_all(Closing::Failed);
        };
        let mut signed_out = BTreeSet::new();
        for (guest, answer) in from.into_iter().zip(answers) {
            match answer {
                Ok(()) => {}
                Err(LiveRefused::SignedOut) => {
                    signed_out.insert(guest);
                }
                Err(
                    why @ (LiveRefused::Off
                    | LiveRefused::ProjectClosed
                    | LiveRefused::Removed
                    | LiveRefused::BegunAnew),
                ) => return self.close_all(why_refused(why)),
            }
        }
        if signed_out.is_empty() {
            if let Some(text) = &mut self.text {
                let out = text.room.saved();
                self.carry_out(out);
            }
        } else if let Err(why) = self.take_back(&signed_out).await {
            self.close_all(why);
        }
        self.beat.get_or_insert_with(|| self.shared.next_beat());
    }

    /// Takes out of the text what these wrote, as it is not stored.
    async fn take_back(&mut self, from: &BTreeSet<GuestId>) -> Result<(), Closing> {
        let live = self.shared.app.write_live.open(self.project, self.id).await;
        let live = live.map_err(|error| self.why(&error))?;
        let Some(text) = &mut self.text else {
            return Ok(());
        };
        if live.state.mark.lineage != text.mark.lineage {
            return Err(Closing::BegunAnew);
        }
        let is_all_in_it = live.edits.is_empty();
        let edits = live.edits.into_iter().map(|edit| edit.change).collect();
        let stored = read(live.state.state, edits).await?;
        // What others stored meanwhile goes to everybody before the text is exchanged.
        let all = stored.state().map_err(|Damaged| Closing::Failed)?;
        let caught_up = text.room.catch_up([all.as_slice()]);
        let refused = text.room.refused(from, stored);
        text.mark = live.state.mark;
        text.document = live.document;
        self.carry_out(caught_up);
        self.carry_out(refused);
        self.tell_version(is_all_in_it);
        Ok(())
    }

    fn carry_out(&mut self, out: Result<Vec<Out>, Damaged>) {
        let out = match out {
            Ok(out) => out,
            Err(Damaged) => {
                tracing::error!(project = %self.project, document = %self.id, "the text of an open document is damaged");
                return self.close_all(Closing::Failed);
            }
        };
        let mut are_others = false;
        for out in out {
            match out {
                Out::Send(guest, message) => {
                    if let Some(seat) = self.seats.get_mut(&guest) {
                        let exchange = match &message {
                            Message::Missing(_) => seat.exchange.take(),
                            Message::AskMissing(_)
                            | Message::Change(_)
                            | Message::Presence(_)
                            | Message::AskPresence => None,
                        };
                        seat.line.say(seat.channel, &message, exchange);
                    }
                }
                Out::Kept(guest, count) => {
                    if let Some(seat) = self.seats.get(&guest) {
                        let channel = seat.channel;
                        seat.line.tell(&Tells::Kept { channel, count });
                    }
                }
                Out::Leaves(guest, why) => {
                    if let Some(seat) = self.seats.remove(&guest) {
                        let is_inside = seat.exchange.is_none();
                        seat.line
                            .close(seat.channel, guest, why_left(why, is_inside));
                    }
                }
                Out::People => are_others = true,
            }
        }
        if are_others {
            self.tell_people();
        }
    }

    fn tell_people(&self) {
        let Some(text) = &self.text else {
            return;
        };
        for seat in self.seats.values() {
            let people = text.room.people().filter_map(|(guest, writer)| {
                let who = &self.seats.get(&guest)?.who;
                Some(Present {
                    writer: writer.number(),
                    person: Person::of(who),
                })
            });
            seat.line.tell(&Tells::People {
                channel: seat.channel,
                people: people.collect(),
            });
        }
    }

    /// Closes the document for everybody and forgets its text.
    fn close_all(&mut self, why: Closing) {
        for (guest, seat) in std::mem::take(&mut self.seats) {
            seat.line.close(seat.channel, guest, why);
        }
        self.text = None;
        self.writers.clear();
        self.unfinished = self.saving.take().or(self.unfinished.take());
        self.beat = None;
    }

    /// Stores what there is, tells it, and closes the document.
    async fn stop(&mut self) {
        self.inbox.close();
        loop {
            if self.saving.is_none() {
                self.store();
            }
            if self.saving.is_none() {
                break;
            }
            let answers = stored(&mut self.saving).await;
            self.stored(answers).await;
        }
        self.close_all(Closing::Stopping);
        self.finish_storing().await;
        while let Ok(told) = self.inbox.try_recv() {
            if let Inside::Join(joining) = told {
                joining
                    .line
                    .close(joining.channel, joining.guest, Closing::Stopping);
            }
        }
        self.shared.rooms().remove(&(self.project, self.id));
    }

    /// Lets the document go out of memory, unless somebody is about to open it.
    async fn leave_memory(&mut self) -> bool {
        self.text = None;
        self.empty_since = Instant::now();
        match self
            .shared
            .app
            .write_live
            .renew(self.project, self.id)
            .await
        {
            Ok(()) => {}
            Err(AppError::Store(error)) => {
                tracing::warn!(project = %self.project, document = %self.id, error = ?error, "a joint text could not be looked after");
            }
            // It was removed, or its project takes nothing any more.
            Err(error) => {
                tracing::debug!(project = %self.project, document = %self.id, code = error.code(), "a joint text was left as it is");
            }
        }
        let mut rooms = self.shared.rooms();
        if self.inbox.is_empty() && self.inbox.sender_strong_count() == 1 {
            rooms.remove(&(self.project, self.id));
            return true;
        }
        false
    }

    /// Why a document is not open that could not be read.
    fn why(&self, error: &AppError) -> Closing {
        if let AppError::Document(refused) = error {
            let refused = &**refused;
            if matches!(refused, DocumentRefused::Off) {
                return Closing::KnowledgeOff;
            }
            if matches!(refused, DocumentRefused::Removed { .. }) {
                return Closing::DocumentRemoved;
            }
            if matches!(refused, DocumentRefused::NotANote { .. }) {
                return Closing::NotANote;
            }
            if matches!(refused, DocumentRefused::Busy) {
                return Closing::Busy;
            }
        }
        if matches!(error, AppError::NotFound(_)) {
            return Closing::NotFound;
        }
        if matches!(
            error,
            AppError::ProjectMoved { .. } | AppError::ProjectEnds { .. }
        ) {
            return Closing::ProjectClosed;
        }
        if matches!(error, AppError::Store(StoreError::Busy)) {
            return Closing::Busy;
        }
        tracing::error!(project = %self.project, document = %self.id, code = error.code(), error = ?error, "a document could not be opened live");
        Closing::Failed
    }
}

/// Waits for what is being stored; for ever when nothing is.
async fn stored(saving: &mut Option<Saving>) -> (Vec<GuestId>, Option<Answers>) {
    let Some(now) = saving else {
        return std::future::pending().await;
    };
    let answers = (&mut now.answers).await.ok().flatten();
    let from = saving.take().map(|saving| saving.from);
    (from.unwrap_or_default(), answers)
}

/// The text of a state and what was written since, put together away from the threads that answer requests.
async fn read(state: Vec<u8>, edits: Vec<Vec<u8>>) -> Result<JointText, Closing> {
    let writer = Writer::of(rand::random());
    let read = spawn_blocking(move || {
        let edits = edits.iter().map(Vec::as_slice);
        JointText::kept(&state, edits, writer)
    });
    match read.await {
        Ok(Ok(text)) => Ok(text),
        Ok(Err(Damaged)) | Err(_) => Err(Closing::Failed),
    }
}

fn digest(text: &JointText) -> Option<ContentDigest> {
    let text = text.text().ok()?;
    Some(ContentDigest::from_bytes(
        Sha256::digest(text.as_bytes()).into(),
    ))
}

const fn rejoin(channel: u32, base: RejoinBase, follow: usize) -> Tells {
    let (base, version) = match base {
        RejoinBase::Confirmed => ("confirmed", None),
        RejoinBase::Version(version) => ("version", Some(version)),
        RejoinBase::Unknown => ("unknown", None),
    };
    Tells::Rejoin {
        channel,
        base,
        version,
        follow,
    }
}

const fn why_refused(why: LiveRefused) -> Closing {
    match why {
        LiveRefused::SignedOut => Closing::SignedOut,
        LiveRefused::Off => Closing::KnowledgeOff,
        LiveRefused::ProjectClosed => Closing::ProjectClosed,
        LiveRefused::Removed => Closing::DocumentRemoved,
        LiveRefused::BegunAnew => Closing::BegunAnew,
    }
}

/// Why somebody was sent away, who had got the text already when they are `inside`.
const fn why_left(why: Left, is_inside: bool) -> Closing {
    match why {
        Left::Refused(ChangeRefused::Malformed) | Left::Malformed => Closing::Malformed,
        Left::Refused(ChangeRefused::NotText) => Closing::NotText,
        Left::Refused(ChangeRefused::Gap) => Closing::Gap,
        // What they bring is somebody else's, who is here and gives it themself.
        Left::WriterTaken if is_inside => Closing::Gap,
        Left::WriterTaken => Closing::WriterTaken,
        Left::Replaced => Closing::Replaced,
        Left::TooLong => Closing::DocumentTooLarge,
        Left::Busy => Closing::Busy,
        Left::MayNotWrite => Closing::SignedOut,
    }
}
