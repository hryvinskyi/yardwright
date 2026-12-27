//! Why a member's token for the outside tracker was not stored, or cannot be read.

use thiserror::Error;

use yw_domain::member::ExternalLogin;

use crate::ports::TrackerOff;

/// Why a member's token for the outside tracker was not stored, or cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TrackerTokenRefused {
    /// The server keeps no tokens.
    #[error(transparent)]
    Off(#[from] TrackerOff),
    /// GitHub refused the token.
    #[error(
        "GitHub refused this token, so nothing was stored; make a new one, or sign in again with gh auth login, and set it again"
    )]
    Refused,
    /// GitHub could not be asked about the token.
    #[error(
        "yw could not reach GitHub to check this token, so nothing was stored; try again in a minute"
    )]
    Unavailable,
    /// The token reports its scopes and lacks some yw needs.
    #[error(
        "this token lacks the {} yw needs, so nothing was stored; add {} with gh auth refresh -s {} and set the token again",
        scopes_named(missing),
        if missing.len() == 1 { "it" } else { "them" },
        missing.join(",")
    )]
    ScopeMissing {
        /// The scopes it lacks.
        missing: Vec<&'static str>,
    },
    /// Another member of the project stores a token of the same login.
    #[error(
        "another member of this project stores a token that signs in to GitHub as {login}; each member stores a token of their own"
    )]
    LoginTaken {
        /// The login.
        login: ExternalLogin,
    },
    /// The token signs in as another login than the one the member is known by.
    #[error(
        "this token signs in to GitHub as {login}, but you are known here as {recorded}; set a token of {recorded}"
    )]
    LoginMismatch {
        /// The login the token signs in as.
        login: ExternalLogin,
        /// The login the member is known by.
        recorded: ExternalLogin,
    },
}

impl TrackerTokenRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Off(_) => "tracker_off",
            Self::Refused => "token_refused",
            Self::Unavailable => "tracker_unavailable",
            Self::ScopeMissing { .. } => "token_scope_missing",
            Self::LoginTaken { .. } => "token_login_taken",
            Self::LoginMismatch { .. } => "token_login_mismatch",
        }
    }
}

/// The scopes as a sentence names them: `the project scope`, `the repo and project scopes`.
fn scopes_named(missing: &[&str]) -> String {
    match missing {
        [one] => format!("the {one} scope"),
        more => format!("the {} scopes", more.join(" and ")),
    }
}
