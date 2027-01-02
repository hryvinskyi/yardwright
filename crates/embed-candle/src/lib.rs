//! The embedding models the server runs on its own CPU, with candle. A text becomes a vector, and the vectors
//! of two texts lie close when the texts mean the same.
//!
//! [`FOR_ITEMS`] are the models that match items and definitions of code, [`FOR_NOTES`] those that find
//! notes, also by a question in another language.
//!
//! A model is loaded from a directory holding its three files, `config.json`, `tokenizer.json` and
//! `model.safetensors`, and nothing is fetched from the network. The configuration says which model it is,
//! and each file must be the very file that model was built for: its SHA-256 is checked against the list of
//! digests built into the crate from `deploy/`, and a directory with a file missing, unreadable or different
//! is refused with every such file named. A text's vector is the model's output for its first token, scaled
//! to length one; a phrase searched with carries the prefix the model's authors prescribe, the text of a
//! document none. The work runs on a thread pool of its own, of the size it is given, off the async runtime,
//! at most 32 texts at a time.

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

mod digests;
mod embedder;
mod error;
mod files;
mod models;
mod threads;

pub use embedder::CandleEmbedder;
pub use error::{DigestError, FileFault, LoadError};
pub use models::{FOR_ITEMS, FOR_NOTES, Model, Models, NOTE_ANSWERS_FROM, NOTE_IS_CLOSE_FROM};
pub use threads::default_threads;

#[cfg(test)]
mod digests_tests;
#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod threads_tests;
