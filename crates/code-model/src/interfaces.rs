//! What a repository offers or uses over the wire, as a document of it states.

use serde::{Deserialize, Serialize};

use crate::digest::Digest;
use crate::names::RelativePath;
use crate::place::Site;

/// Which side of an operation the repository is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// It serves the operation or sends the event.
    Provides,
    /// It calls the operation or receives the event.
    Uses,
    /// The document does not say.
    Unstated,
}

impl Side {
    /// The side as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Provides => "provides",
            Self::Uses => "uses",
            Self::Unstated => "describes",
        }
    }
}

/// How the two sides of an operation speak.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// Requests and answers over HTTP.
    Http,
    /// Events on a channel.
    Events,
}

impl Protocol {
    /// The protocol as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::Events => "events",
        }
    }
}

/// One operation that a document describes. It is a promise of the document, not a fact of the code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct InterfaceFact {
    /// The side the repository is on.
    pub side: Side,
    /// The protocol.
    pub protocol: Protocol,
    /// The document.
    pub document: RelativePath,
    /// The title the document gives itself.
    pub title: String,
    /// The version the document gives itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The operation's own name, or that of the event.
    pub operation: String,
    /// The method of the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// The route of the request, or the channel of the event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// The name of the declaration that serves or uses it, where the document leads to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handler: Option<String>,
    /// The digest of all that the document says of it. The place and the order of the text do not
    /// change it, and neither does the version of the document.
    pub content: Digest,
    /// Where the document describes it.
    pub site: Site,
}
