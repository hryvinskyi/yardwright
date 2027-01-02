//! What a room reads from the database, for somebody who opens the document and when it was changed elsewhere.

use tokio::task::spawn_blocking;

use yw_app::AppError;
use yw_app::records::LiveMark;
use yw_app::use_cases::{Joined, LiveDocument, LiveLook, RejoinBase};
use yw_domain::document::Document;
use yw_joint_text::{Arrival, Damaged, JointText, Known, Message, PersonId, Room, Writer};

use super::{Joining, RoomTask, Seat, Text};
use crate::live::frames::{Closing, OpenedText, Tells};

impl RoomTask {
    pub(super) async fn join(&mut self, joining: Joining) -> Result<(), Closing> {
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
    pub(super) async fn finish_storing(&mut self) {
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
        if let Some(text) = &self.text
            && text.mark.lineage == state.mark.lineage
        {
            let (is_new, is_all_in_it) = (text.mark != state.mark, edits.is_empty());
            if is_new {
                let (state, edits) = (state.state, edits);
                let catch_up = move |room: &mut Room| {
                    let edits = edits.iter().map(|edit| edit.change.as_slice());
                    room.catch_up(std::iter::once(state.as_slice()).chain(edits))
                };
                if let Some(out) = self.in_room(true, catch_up).await {
                    self.carry_out(out);
                }
            }
            self.stands(document, state.mark);
            if is_new {
                self.tell_version(is_all_in_it);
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
        let room = Room::new(room.await?).map_err(|Damaged| Closing::Failed)?;
        self.text = Some(Text {
            told: (document.head, true),
            room,
            document,
            mark,
        });
        Ok(())
    }

    /// Goes on from where a look found the document; `None` when it was refused.
    pub(super) async fn looked(&mut self, look: Option<LiveLook>) {
        let Some(text) = &self.text else {
            return;
        };
        if let Some(LiveLook { document, mark }) = look
            && mark == text.mark
            && document.head == text.document.head
        {
            return self.stands(document, mark);
        }
        // The look can be older than what is here, so the database decides.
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

    /// Remembers where the document stands, and tells everybody when it lies elsewhere.
    pub(super) fn stands(&mut self, document: Document, mark: LiveMark) {
        let Some(text) = &mut self.text else {
            return;
        };
        if document.path != text.document.path {
            for seat in self.seats.values() {
                seat.line.tell(&Tells::Moved {
                    channel: seat.channel,
                    path: document.path.clone(),
                });
            }
        }
        text.document = document;
        text.mark = mark;
    }
}

/// The text of a state and what was written since, put together away from the threads that answer requests.
pub(super) async fn read(state: Vec<u8>, edits: Vec<Vec<u8>>) -> Result<JointText, Closing> {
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
