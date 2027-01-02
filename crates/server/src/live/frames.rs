//! What is said in words on a connection to open documents, each in a text message of its own. What is said of the
//! text itself goes in binary messages, in the form that the libraries of Yjs read.
//!
//! Either side passes over a kind of message in words that it does not know, and over a field that it does not know.

use std::collections::BTreeSet;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::{Deserialize, Serialize};
use time::Duration;

use yw_app::use_cases::{Confirmed, Held, LivePerson};
use yw_domain::document::{ContentDigest, DocumentPath};
use yw_domain::handle::Handle;
use yw_domain::ids::{DocumentId, VersionId};
use yw_domain::member::DisplayName;
use yw_joint_text::Known;

/// The version of this protocol, as the one who connects names it in `Sec-WebSocket-Protocol`.
pub const PROTOCOL: &str = "yw.live.1";

/// What a program says.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Said {
    /// It opens a document.
    Open(Open),
    /// It closes the document of this channel.
    Close {
        /// The channel.
        channel: u32,
    },
    /// Something that only a later program says.
    #[serde(other)]
    Unknown,
}

/// Opens a document.
#[derive(Debug, Deserialize)]
pub struct Open {
    /// The number that everything about the document carries on this connection: a higher one than that of every
    /// document opened on it before.
    pub channel: u32,
    /// The document.
    pub document: u64,
    /// The number under which the program writes into the text, its client id in Yjs.
    pub writer: u64,
    /// What it has of the document from before; left out when it has nothing.
    pub held: Option<HeldBefore>,
}

/// What a program has of a document that it had open before.
#[derive(Debug, Deserialize)]
pub struct HeldBefore {
    /// The lineage it was told.
    lineage: u64,
    /// The last number under which yw itself wrote, of those it was told.
    writer: u64,
    /// How far it knew the text when nothing of its own was unanswered: a state vector of Yjs in Base64.
    known: String,
    /// What the text said then.
    confirmed: ConfirmedText,
    /// The latest versions it was told of.
    #[serde(default)]
    versions: Vec<u64>,
    /// Whether it has something of its own that was not answered.
    unsent: bool,
    /// For how many seconds it was away.
    away: u32,
}

/// A text that was answered.
#[derive(Debug, Deserialize)]
struct ConfirmedText {
    /// Its SHA-256.
    sha256: String,
    /// The version that says it, when one does.
    version: Option<u64>,
}

impl HeldBefore {
    /// How far the program knows the text, and what it has of it; `None` when that is not what it should be.
    pub fn read(self) -> Option<(Known, Held)> {
        let known = BASE64_STANDARD.decode(self.known).ok()?;
        let read = Known::read(&known).ok()?;
        let versions: BTreeSet<VersionId> = self.versions.into_iter().map(VersionId).collect();
        let held = Held {
            lineage: self.lineage,
            writer: self.writer,
            known,
            confirmed: Confirmed {
                digest: ContentDigest::parse(&self.confirmed.sha256).ok()?,
                version: self.confirmed.version.map(VersionId),
            },
            versions,
            has_unsent: self.unsent,
            away: Duration::seconds(i64::from(self.away)),
        };
        Some((read, held))
    }
}

/// What the server says.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Tells {
    /// The connection is open.
    Welcome(Person),
    /// The document is open. What the program is missing of it follows, and it is asked what is missing here. Until
    /// it has answered that, a change that it sends is passed over: the answer has it.
    Opened(OpenedText),
    /// The document is open, and the program forgets what it had of it: the whole text follows.
    Fresh(OpenedText),
    /// The document is not open: the program sends its own text to `POST /v1/knowledge/document/rejoin`.
    Rejoin {
        /// The channel, which is free again.
        channel: u32,
        /// What its text was made from: `confirmed`, `version` or `unknown`.
        base: &'static str,
        /// The version, when it was made from one.
        #[serde(skip_serializing_if = "Option::is_none")]
        version: Option<VersionId>,
        /// How many messages follow on the channel with the text that is here. A program that finds in it
        /// everything of its own sends nothing.
        follow: usize,
    },
    /// The document of the channel, or the whole connection, is closed.
    Closed {
        /// The channel; left out for the connection.
        #[serde(skip_serializing_if = "Option::is_none")]
        channel: Option<u32>,
        /// Why.
        code: Closing,
    },
    /// So many changes of the text that the program sent on the channel are stored.
    Kept {
        /// The channel.
        channel: u32,
        /// How many, counted from its answer to what is missing here, which is the first.
        count: u64,
    },
    /// The document has a later version.
    Version {
        /// The channel.
        channel: u32,
        /// The version.
        version: VersionId,
        /// The last number under which yw itself wrote into the text.
        writer: u64,
        /// The SHA-256 of the text, when nothing was written since that version.
        #[serde(skip_serializing_if = "Option::is_none")]
        sha256: Option<ContentDigest>,
    },
    /// The document lies elsewhere.
    Moved {
        /// The channel.
        channel: u32,
        /// Where.
        path: DocumentPath,
    },
    /// Who has the document open.
    People {
        /// The channel.
        channel: u32,
        /// Each of them, as often as they have it open.
        people: Vec<Present>,
    },
}

/// A document that was opened.
#[derive(Debug, Serialize)]
pub struct OpenedText {
    /// The channel.
    pub channel: u32,
    /// The document.
    pub document: DocumentId,
    /// Where it lies.
    pub path: DocumentPath,
    /// Its latest version.
    pub version: VersionId,
    /// Which beginning its joint text goes back to.
    pub lineage: u64,
    /// The last number under which yw itself wrote into the text.
    pub writer: u64,
}

/// A person.
#[derive(Debug, Clone, Serialize)]
pub struct Person {
    /// Their handle.
    pub handle: Handle,
    /// The name they are shown by.
    pub name: DisplayName,
}

impl Person {
    /// The person as the others see them.
    pub fn of(who: &LivePerson) -> Self {
        Self {
            handle: who.handle.clone(),
            name: who.name.clone(),
        }
    }
}

/// Somebody who has the document open.
#[derive(Debug, Serialize)]
pub struct Present {
    /// The number under which they write.
    pub writer: u64,
    /// Who they are.
    #[serde(flatten)]
    pub person: Person,
}

/// Why a document, or a connection, is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Closing {
    /// What the program sent is no message of this protocol, or no change of a text.
    Malformed,
    /// It sent something else than plain text whose lines end with a line feed.
    NotText,
    /// What it sent stands on something that is missing here, or is somebody else's to send. It opens the
    /// document again.
    Gap,
    /// Somebody else writes under its number.
    WriterTaken,
    /// The same person opened the document again under the same number.
    Replaced,
    /// The text would be longer than it may be.
    DocumentTooLarge,
    /// The server cannot keep up. It tries again later.
    Busy,
    /// There is no such document.
    NotFound,
    /// The document is no note.
    NotANote,
    /// The document was removed.
    DocumentRemoved,
    /// The joint text was begun anew. It opens the document again.
    BegunAnew,
    /// The project has no knowledge base any more.
    KnowledgeOff,
    /// The project moved or is to be deleted.
    ProjectClosed,
    /// What the person signed in with works no more.
    SignedOut,
    /// As many documents are open as may be.
    TooManyDocuments,
    /// As many connections are open as may be.
    TooManyConnections,
    /// It sends faster than it may.
    TooFast,
    /// It takes what it is sent too slowly.
    TooSlow,
    /// Nothing was heard of it for too long.
    Silent,
    /// The server stops. It tries again soon.
    Stopping,
    /// Something failed here. It opens the document again.
    Failed,
}
