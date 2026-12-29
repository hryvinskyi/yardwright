//! The pictures that go with what a member says to their run, brought from the server to where its
//! agents find them.

use std::io;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::future::{Either, select};

use yw_client::{Client, ClientError, ClientOptions};
use yw_domain::run::RunKey;
use yw_domain::run::words::WordPicture;
use yw_run_local::WordPictureFiles;

use crate::failure::Failure;

/// Copies each of `pictures` of the run `key` that `copies` lacks. One that the server has no more
/// stays without a copy, and its words are told so: they would wait for it for ever. Whoever asked can
/// go without the rest: once `left` ends, nothing more is copied, and that is no failure.
///
/// # Errors
/// A [`Failure`] when a picture cannot be read from the server or written here; the ones copied before
/// it stay for the next time.
pub(super) async fn bring(
    client: &Client,
    key: &RunKey,
    copies: &WordPictureFiles,
    pictures: impl Iterator<Item = &WordPicture>,
    left: impl Future<Output = ()>,
) -> Result<(), Failure> {
    let mut lacking = pictures.filter(|picture| !copies.has(picture)).peekable();
    if lacking.peek().is_none() {
        return Ok(());
    }
    let client = client.separate(ClientOptions::for_files())?;
    let mut left = pin!(left);
    for picture in lacking {
        let reading = pin!(client.run_word_picture(key, picture));
        let content = match select(reading, left.as_mut()).await {
            Either::Left((content, _)) => content,
            Either::Right(((), _)) => return Ok(()),
        };
        match content {
            Ok(content) => copies
                .put(picture, &content)
                .map_err(|error| unwritable(&error))?,
            Err(error) if is_gone(&error) => {
                tracing::debug!(
                    code = error.code(),
                    "the server has a picture of what was said no more"
                );
            }
            Err(error) => return Err(unread(error)),
        }
    }
    Ok(())
}

/// Ends once somebody asks for the run to `stop`.
pub(super) async fn asked_to(stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Whether `error` says that a picture will never come: the server has it no more, or it was put back
/// to a version that keeps none.
fn is_gone(error: &ClientError) -> bool {
    matches!(error, ClientError::ServerTooOld { .. }) || error.code() == "not_found"
}

fn unread(error: ClientError) -> Failure {
    let failure = Failure::from(error);
    Failure {
        code: "run_word_pictures_unread".to_owned(),
        message: format!(
            "A picture that goes with what you said to the run could not be read from the server, so its agent does not hear it without that picture. Try again. {}",
            failure.message
        ),
        ..failure
    }
}

/// The copies on this machine could not be kept as they have to be.
pub(super) fn unwritable(error: &io::Error) -> Failure {
    Failure::config(
        "run_word_pictures_unwritable",
        format!(
            "The copies of the pictures that go with what you said to the run could not be kept on this machine: {error}. Its agent does not hear you without them. Settle that, then try again."
        ),
    )
}
