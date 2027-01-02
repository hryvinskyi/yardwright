//! One open document: the task that holds its text and serves those who have it open.

mod closing;
mod reading;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::{Instant, sleep_until};

use yw_app::AppError;
use yw_app::records::LiveMark;
use yw_app::use_cases::{Held, LiveLook, LivePerson, LiveRefused, LiveWriting, SignedIn};
use yw_domain::document::{ContentDigest, Document};
use yw_domain::ids::{DocumentId, ProjectId, VersionId};
use yw_joint_text::{Damaged, GuestId, JointText, Known, Message, Out, Room, Writer};

use super::Shared;
use super::frames::{Closing, Person, Present, Tells};
use super::line::{Exchange, Line};
use super::pen::Answers;
use crate::stream::StopSignal;
use closing::{why_left, why_refused};
use reading::read;

/// How long a room stays that has no text, as there is no such document or it was closed for everybody.
const WITHOUT_TEXT: Duration = Duration::from_secs(1);

/// What a room is told.
pub(super) enum Inside {
    /// Somebody opens the document.
    Join(Box<Joining>),
    /// Somebody who has it open sent this.
    Said(GuestId, Message),
    /// Somebody closed it.
    Leave(GuestId),
    /// The document stands here; `None` when it may not be open any more, which the room finds out itself.
    Look(Option<LiveLook>),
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
            let idle = match &self.text {
                Some(_) => self.shared.options.idle,
                None => self.shared.options.idle.min(WITHOUT_TEXT),
            };
            let idle = self.empty_since + idle;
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
                let text = self.text.as_ref();
                let is_costly = text.is_some_and(|text| text.room.is_costly(&message));
                let take = move |room: &mut Room| room.take(guest, message);
                if let Some(out) = self.in_room(is_costly, take).await {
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

    /// Does this with the text, away from the threads that answer requests when it is costly; `None` when there is
    /// no text.
    async fn in_room<T: Send + 'static>(
        &mut self,
        is_costly: bool,
        work: impl FnOnce(&mut Room) -> T + Send + 'static,
    ) -> Option<T> {
        if !is_costly {
            return self.text.as_mut().map(|text| work(&mut text.room));
        }
        let mut text = self.text.take()?;
        let done = spawn_blocking(move || {
            let done = work(&mut text.room);
            (text, done)
        });
        match done.await {
            Ok((text, done)) => {
                self.text = Some(text);
                Some(done)
            }
            Err(error) => {
                tracing::error!(project = %self.project, document = %self.id, error = %error, "an open document failed");
                self.close_all(Closing::Failed);
                None
            }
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
            let text = self.text.as_ref();
            let is_costly = text.is_some_and(|text| text.room.holds_costly());
            if let Some(out) = self.in_room(is_costly, Room::saved).await {
                self.carry_out(out);
            }
        } else if let Err(why) = self.take_back(signed_out).await {
            self.close_all(why);
        }
        self.beat.get_or_insert_with(|| self.shared.next_beat());
    }

    /// Takes out of the text what these wrote, as it is not stored.
    async fn take_back(&mut self, from: BTreeSet<GuestId>) -> Result<(), Closing> {
        let live = self.shared.app.write_live.open(self.project, self.id).await;
        let live = live.map_err(|error| self.why(&error))?;
        let Some(text) = &self.text else {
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
        let exchange = move |room: &mut Room| {
            let caught_up = room.catch_up([all.as_slice()]);
            [caught_up, room.refused(&from, stored)]
        };
        for out in self.in_room(true, exchange).await.into_iter().flatten() {
            self.carry_out(out);
        }
        self.stands(live.document, live.state.mark);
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
        // Whoever opens the document next reads it from the database.
        self.finish_storing().await;
        let had_text = self.text.take().is_some();
        self.empty_since = Instant::now();
        let write = &self.shared.app.write_live;
        let renewed = if had_text {
            write.renew(self.project, self.id).await
        } else {
            Ok(())
        };
        match renewed {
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

fn digest(text: &JointText) -> Option<ContentDigest> {
    let text = text.text().ok()?;
    Some(ContentDigest::from_bytes(
        Sha256::digest(text.as_bytes()).into(),
    ))
}
