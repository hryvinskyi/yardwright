//! An answer's body that is made while it is sent: each piece once the one before it was taken.

use std::time::Duration;

use axum::body::{Body, Bytes};
use futures_util::stream::unfold;
use thiserror::Error;
use tokio::sync::mpsc;
use tokio::time::timeout;

/// A piece of a body.
pub struct Piece<S> {
    /// What it holds.
    pub bytes: Bytes,
    /// What the piece after it is made from; `None` on the last one.
    pub next: Option<S>,
}

/// The body that starts with `first`, whose further pieces `make` makes. One whose piece could not be
/// made, or was not taken within `patience`, is broken off: whoever reads it is told that it is not
/// whole. `make` is dropped with the last piece, and so is what it holds.
pub fn body_of<S, F, M>(first: Piece<S>, patience: Duration, make: F) -> Body
where
    S: Send + 'static,
    F: FnMut(S) -> M + Send + 'static,
    M: Future<Output = Option<Piece<S>>> + Send + 'static,
{
    let (sender, receiver) = mpsc::channel(1);
    tokio::spawn(hand_over(first, patience, make, sender));
    Body::from_stream(unfold(Some(receiver), |rest| async {
        let mut rest: mpsc::Receiver<Handed> = rest?;
        Some(match rest.recv().await {
            Some(Handed { bytes, is_last }) => (Ok(bytes), (!is_last).then_some(rest)),
            None => (Err(BrokenOff), None),
        })
    }))
}

/// A piece on its way to the connection. The last one says so: a body that ends without it is not whole.
struct Handed {
    bytes: Bytes,
    is_last: bool,
}

/// Why a body has no more pieces.
#[derive(Debug, Error)]
#[error("the body was broken off before its last piece")]
struct BrokenOff;

/// Hands the pieces over, each made once there is room for it.
async fn hand_over<S, F, M>(
    first: Piece<S>,
    patience: Duration,
    mut make: F,
    sender: mpsc::Sender<Handed>,
) where
    F: FnMut(S) -> M,
    M: Future<Output = Option<Piece<S>>>,
{
    let Ok(mut room) = sender.reserve().await else {
        return;
    };
    let mut piece = first;
    loop {
        room.send(Handed {
            bytes: piece.bytes,
            is_last: piece.next.is_none(),
        });
        let Some(next) = piece.next else { return };
        let Ok(Ok(free)) = timeout(patience, sender.reserve()).await else {
            return;
        };
        let Some(made) = make(next).await else { return };
        (room, piece) = (free, made);
    }
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt;
    use tokio::sync::oneshot;

    use super::*;

    fn piece(n: u8, last: u8) -> Piece<u8> {
        Piece {
            bytes: Bytes::from(vec![b'a' + n]),
            next: (n < last).then_some(n + 1),
        }
    }

    #[tokio::test]
    async fn a_body_whose_reader_stopped_is_broken_off_and_lets_go_of_what_it_held() {
        let (held, let_go) = oneshot::channel::<()>();
        let mut body = body_of(piece(0, 3), Duration::from_millis(50), move |n| {
            let _ = &held;
            async move { Some(piece(n, 3)) }
        });
        let first = body.frame().await.unwrap().unwrap();
        assert_eq!(first.into_data().unwrap(), "a");
        assert!(let_go.await.is_err(), "nothing is sent, the sender goes");
        assert!(body.collect().await.is_err());
    }
}
