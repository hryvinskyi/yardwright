//! Which requests are sent once more after a sending the server did not carry out, or whose answer
//! was lost.

use std::error::Error as _;

use crate::error::refusal_code;

use super::Answer;

/// Why a sending has to be done over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lost {
    /// Its connection could not be opened in time: nothing was sent.
    Unopened,
    /// The server's store was busy with other changes: the request changed nothing.
    Busy,
    /// Its connection was reset before the answer was read whole: the server may have acted on the
    /// request.
    Reset,
}

/// What sending a request again would do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Repeat {
    /// A read, answered the same however often the server sees it.
    Read,
    /// A change whose repeat changes nothing more, though its answer may say "nothing changed"
    /// where the first sending changed something.
    Repeatable,
    /// A change that names itself by a key: a repeat is answered with what the first one made.
    Keyed,
    /// A change sent once only.
    Once,
}

/// Whether a request is sent again. A read and a change that names itself by a key always are. A
/// repeatable change is sent again only when the first sending changed nothing, so that its answer
/// never reports as unchanged what the lost sending changed. Any other change never is.
pub(super) fn sends_again(lost: Lost, repeat: Repeat) -> bool {
    match (lost, repeat) {
        (_, Repeat::Read | Repeat::Keyed) | (Lost::Unopened | Lost::Busy, Repeat::Repeatable) => {
            true
        }
        (Lost::Reset, Repeat::Repeatable) | (_, Repeat::Once) => false,
    }
}

/// Why a sending has to be done over, when it has to.
pub(super) fn lost(sent: &Result<Answer, reqwest::Error>) -> Option<Lost> {
    match sent {
        Ok(answer) => (answer.status == 503
            && refusal_code(&answer.body).as_deref() == Some("store_busy"))
        .then_some(Lost::Busy),
        Err(error) => lost_connection(error),
    }
}

/// How the connection of a failed request was lost, when it was: not opened within the connect
/// limit, or reset before the answer was read whole.
fn lost_connection(error: &reqwest::Error) -> Option<Lost> {
    if error.is_connect() && error.is_timeout() {
        return Some(Lost::Unopened);
    }
    let mut cause = error.source();
    while let Some(inner) = cause {
        if let Some(io) = inner.downcast_ref::<std::io::Error>()
            && matches!(
                io.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            )
        {
            return Some(Lost::Reset);
        }
        cause = inner.source();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_is_sent_again_after_any_loss_and_a_change_only_when_the_first_changed_nothing() {
        assert!(sends_again(Lost::Unopened, Repeat::Read));
        assert!(sends_again(Lost::Reset, Repeat::Read));
        assert!(sends_again(Lost::Unopened, Repeat::Repeatable));
        assert!(sends_again(Lost::Busy, Repeat::Repeatable));
        assert!(!sends_again(Lost::Busy, Repeat::Once));
        assert!(
            !sends_again(Lost::Reset, Repeat::Repeatable),
            "a reset may follow the change: its repeat would answer that nothing changed"
        );
        assert!(!sends_again(Lost::Unopened, Repeat::Once));
        assert!(!sends_again(Lost::Reset, Repeat::Once));
    }
}
