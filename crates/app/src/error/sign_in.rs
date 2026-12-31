//! Why a link does not sign a browser in.

use thiserror::Error;

/// Why whoever opened a link that signs a browser in is not signed in with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SignInRefused {
    /// The ticket signs nobody in, or not whom the person chose. Every cause reads the same.
    #[error(
        "this link signs nobody in: it works once and not for long, and a newer one can end it; ask for another where you got this one"
    )]
    TicketGone,
    /// The link would sign the browser in as another member than the one who is signed in there, who
    /// did not agree to be signed out.
    #[error(
        "this browser is signed in already, and going on would sign it out; agree to that first, or open the link in another browser"
    )]
    SignedInAlready,
    /// The person proved too long ago who they are to decide how their browsers are signed in.
    #[error(
        "you signed in too long ago to change how you sign in; sign in again, and change it within 15 minutes"
    )]
    SignInAgain,
    /// No address of the member is confirmed, so there is none to send a link to.
    #[error("you have no confirmed mail address; set one and enter the code sent there first")]
    NoAddress,
    /// The confirmed address of the member is another one than they were shown.
    #[error("your mail address is another one by now; look at it, and allow the sign-in again")]
    AddressChanged,
}

impl SignInRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(self) -> &'static str {
        match self {
            Self::TicketGone => "ticket_gone",
            Self::SignedInAlready => "signed_in_already",
            Self::SignInAgain => "sign_in_again",
            Self::NoAddress => "no_confirmed_address",
            Self::AddressChanged => "address_changed",
        }
    }
}
