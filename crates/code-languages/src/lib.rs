//! What the text of one file says by itself: the facts of source files, by language, the packages of
//! manifests, by ecosystem, and the operations that documents of interfaces describe.
//!
//! - [`Languages`] holds one [`LanguageAdapter`] for each language and one [`ManifestReader`] for each
//!   ecosystem, and finds the one that reads a file. An [`InterfaceReader`] reads one kind of document.
//! - [`parts`] holds what an adapter is built of and what belongs to no language.
//!
//! Bytes come in and facts go out. Nothing here reads a file, asks Git or starts a program.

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

mod adapter;
mod file_text;
mod interfaces;
mod json_stream;
mod languages;
mod manifests;
pub mod parts;
mod php;
mod python;
mod rust;
mod text;
mod typescript;

pub use adapter::{Capabilities, ExtractError, LanguageAdapter};
pub use interfaces::{Described, InterfaceReader, InterfaceReport};
pub use languages::{Census, LanguageEntry, Languages};
pub use manifests::{ManifestFiles, ManifestReader, ManifestReport};
pub use text::{TELLING_BYTES, is_data, is_program};
