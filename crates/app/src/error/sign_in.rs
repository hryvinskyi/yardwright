//! Why a link does not sign a browser in.

use thiserror::Error;

/// Why whoever opened a link that signs a browser in is not signed in with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SignInRefused {
    /// The ticket signs nobody in. Every cause reads the same.
    #[error(
        "this link signs nobody in: it works once and for one minute, and a newer one ends it; run yw open again"
    )]
    TicketGone,
    /// The link would sign the browser in as another member than the one who is signed in there, who
    /// did not agree to be signed out.
    #[error(
        "this browser is signed in already, and going on would sign it out; agree to that first, or open the link in another browser"
    )]
    SignedInAlready,
}

impl SignInRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(self) -> &'static str {
        match self {
            Self::TicketGone => "ticket_gone",
            Self::SignedInAlready => "signed_in_already",
        }
    }
}
