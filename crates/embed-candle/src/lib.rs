//! The embedding model the server runs on its own CPU: `bge-small-en-v1.5`, a BERT model whose
//! vectors of 384 numbers lie close when two English texts mean the same, run with candle.
//!
//! The model is loaded from a directory holding its three files, `config.json`, `tokenizer.json`
//! and `model.safetensors`, and nothing is fetched from the network. Each file must be the very
//! file the model was built for: its SHA-256 is checked against the list of digests built into the
//! crate from `deploy/embed-model.sha256`, and a directory with a file missing, unreadable or
//! different is refused with every such file named. A text's vector is the model's output for its
//! first token (`[CLS]`), scaled to length one; a phrase searched with
//! carries the prefix the model's authors prescribe for queries, an item's text none. The work runs
//! on a thread pool of its own, of the size it is given, off the async runtime, 32 texts at a time.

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
mod threads;

pub use embedder::{CandleEmbedder, MODEL_NAME};
pub use error::{DigestError, FileFault, LoadError};
pub use threads::default_threads;

#[cfg(test)]
mod digests_tests;
#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod threads_tests;
