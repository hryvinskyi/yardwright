//! The contract with a program that is plugged in: the manifest by which it says what it is and what it
//! can do, the settings it takes, and the calls that are made to it. A call is one request of JSON-RPC 2.0
//! on its standard input and one answer on its standard output.
//!
//! Nothing here reads a file or starts a program.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod asked;
mod check;
mod discovery;
mod environment;
mod found;
mod manifest;
mod needs;
mod path;
mod protocol;
mod publication;
#[cfg(feature = "schema")]
pub mod schema;
mod settings;
mod verdict;

pub use asked::{Asked, NotAsked};
pub use check::CheckRequest;
pub use discovery::DiscoverRequest;
pub use environment::{
    ExecuteAnswer, ExecuteRequest, ProvideAnswer, ProvideRequest, ReleaseAnswer, ReleaseRequest,
};
pub use found::{CommandCertainty, CommandStage, DiscoverAnswer, FoundCommand, FoundComponent};
pub use manifest::{ExtensionId, ExtensionVersion, Manifest, ManifestError, Runs};
pub use needs::{Isolation, Needs, Network, Offers, Unmet};
pub use path::lies_below;
pub use protocol::{AnswerError, Answering, Asking, LONGEST_ANSWER, Operation, Protocol};
pub use publication::{
    ChangeSent, PublishAnswer, PublishRequest, PublishedAnswer, PublishedRequest,
};
pub use settings::{Setting, SettingKind, SettingRule, Settings, SettingsRefused, SettingsSchema};
pub use verdict::{CheckAnswer, Finding, Verdict};
