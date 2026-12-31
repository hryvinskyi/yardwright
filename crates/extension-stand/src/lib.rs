//! A stand on which whoever writes an extension tries it. For each case of a file the stand lays the work out
//! as a commit of a repository of its own, calls the extension as a run calls it, and compares the answer with
//! the one that the case wants. After that it calls the extension some times more, to see whether it keeps the
//! rules that no case can tell of: see `Amiss`. It does so on macOS and Linux; the file is read everywhere.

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

#[cfg(unix)]
mod amiss;
mod cases;
#[cfg(unix)]
mod errors_heard;
#[cfg(unix)]
mod repository;
#[cfg(unix)]
mod service;
#[cfg(unix)]
mod stand;

#[cfg(unix)]
pub use amiss::{Amiss, Judged};
#[cfg(feature = "schema")]
pub use cases::schema;
pub use cases::{Case, CaseService, CasesError, Expected, Outcome, ServiceAnswer, cases_in};
#[cfg(unix)]
pub use stand::{EnvironmentOf, Stand, Stopped};
