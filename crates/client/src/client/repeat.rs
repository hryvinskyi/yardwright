//! Which requests are sent once more after their connection was lost.

use std::error::Error as _;

/// How a request's connection was lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lost {
    /// It could not be opened in time: nothing was sent.
    Unopened,
    /// It was reset before the answer was read whole: the server may have acted on the request.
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

/// Whether a request is sent again after its connection was lost. A read and a change that names
/// itself by a key always are. A repeatable change is sent again only when nothing was sent, so that its answer never reports
/// as unchanged what the lost sending changed. Any other change never is.
pub(super) fn sends_again(lost: Lost, repeat: Repeat) -> bool {
    match (lost, repeat) {
        (_, Repeat::Read | Repeat::Keyed) | (Lost::Unopened, Repeat::Repeatable) => true,
        (Lost::Reset, Repeat::Repeatable) | (_, Repeat::Once) => false,
    }
}

/// How the connection of a failed request was lost, when it was: not opened within the connect
/// limit, or reset before the answer was read whole.
pub(super) fn lost(error: &reqwest::Error) -> Option<Lost> {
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
    fn a_read_is_sent_again_after_any_lost_connection_and_a_change_only_when_nothing_was_sent() {
        assert!(sends_again(Lost::Unopened, Repeat::Read));
        assert!(sends_again(Lost::Reset, Repeat::Read));
        assert!(sends_again(Lost::Unopened, Repeat::Repeatable));
        assert!(
            !sends_again(Lost::Reset, Repeat::Repeatable),
            "a reset may follow the change: its repeat would answer that nothing changed"
        );
        assert!(!sends_again(Lost::Unopened, Repeat::Once));
        assert!(!sends_again(Lost::Reset, Repeat::Once));
    }
}
