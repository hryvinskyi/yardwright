//! What a program is written with that judges work or looks at a project.
//!
//! The author writes one function, which gets the [`Work`] and gives a [`Verdict`], and [`serve`]
//! does the rest: it reads the request, has the function judge and prints the answer. A function
//! that fails never lets the work pass.
//!
//! ```no_run
//! use std::process::ExitCode;
//!
//! use yw_extension_kit::{Finding, Unjudged, Verdict, Work, serve};
//!
//! fn judge(work: &Work<'_>) -> Result<Verdict, Unjudged> {
//!     let mut findings = Vec::new();
//!     let mut looked_at = 0;
//!     for file in work.files().filter(|file| file.ends_with(".txt")) {
//!         looked_at += 1;
//!         if file.read()?.is_empty() {
//!             findings.push(Finding {
//!                 file: file.name()?.to_owned(),
//!                 line: None,
//!                 rule: "not-empty".to_owned(),
//!                 text: "The file is empty.".to_owned(),
//!             });
//!         }
//!     }
//!     if looked_at == 0 {
//!         return Ok(Verdict::Incomplete("The work has no text file.".to_owned()));
//!     }
//!     let covered = format!("{looked_at} text files");
//!     Ok(if findings.is_empty() {
//!         Verdict::Passed { covered }
//!     } else {
//!         Verdict::Violated { covered, findings }
//!     })
//! }
//!
//! fn main() -> ExitCode {
//!     serve(judge)
//! }
//! ```
//!
//! What looks at a project is written the same way: its function gets the [`Project`] and gives a
//! [`DiscoverAnswer`], and [`serve_look`] does the rest.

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

mod serve;
mod work;

pub use serve::{serve, serve_look};
pub use work::{Project, Unjudged, Work, WorkFile};
pub use yw_extension::{
    CheckRequest, CommandCertainty, CommandStage, DiscoverAnswer, DiscoverRequest, Finding,
    FoundCommand, FoundComponent, SettingKind, SettingRule, Verdict,
};
