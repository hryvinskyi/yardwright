//! The pictures a member adds, from files of this machine, to what they tell a run.

use std::fs;
use std::path::{Path, PathBuf};

use rand::RngExt as _;

use yw_domain::item::{FileKind, FileName, SendingKey};
use yw_domain::run::RunKey;
use yw_domain::run::words::{PictureKeys, WordPicture};

use crate::commands::files::{not_taken, sendable, transfers, unreadable};
use crate::context::Connection;
use crate::failure::{Failure, sentence};

/// Pictures read from their files, each to be sent under a key of its own.
pub(super) struct ReadPictures<'a> {
    keys: PictureKeys,
    /// Each of them, in the order of its key.
    pictures: Vec<ReadPicture<'a>>,
}

struct ReadPicture<'a> {
    path: &'a Path,
    name: FileName,
    content: Vec<u8>,
}

impl<'a> ReadPictures<'a> {
    /// The pictures in the files at `paths`.
    ///
    /// # Errors
    /// A [`Failure`] for more of them than go with one message, and for a path that names no picture
    /// the server could take.
    pub(super) fn from(paths: &'a [PathBuf]) -> Result<Self, Failure> {
        let keys = paths
            .iter()
            .map(|_| SendingKey::from_bytes(rand::rng().random()));
        let keys = PictureKeys::new(keys.collect())
            .map_err(|error| Failure::refused("too_many_pictures", sentence(&error.to_string())))?;
        let pictures = paths.iter().map(|path| ReadPicture::from(path));
        Ok(Self {
            keys,
            pictures: pictures.collect::<Result<_, _>>()?,
        })
    }

    /// The keys their words name them by; none when there are no pictures, so that the words say
    /// nothing of any.
    pub(super) fn named(&self) -> Option<PictureKeys> {
        (!self.pictures.is_empty()).then(|| self.keys.clone())
    }

    /// Sends each of them to the run `key`, ahead of their words. When one is not taken, none of them
    /// stays there.
    ///
    /// # Errors
    /// A [`Failure`] that begins with the path of the picture that was not taken.
    pub(super) async fn send(
        self,
        connection: &Connection,
        key: &RunKey,
    ) -> Result<Vec<WordPicture>, Failure> {
        let mut sent = Vec::with_capacity(self.pictures.len());
        if self.pictures.is_empty() {
            return Ok(sent);
        }
        let client = transfers(connection)?;
        let keys = self.keys.all();
        for (under, picture) in keys.iter().zip(self.pictures) {
            let ReadPicture {
                path,
                name,
                content,
            } = picture;
            match client.send_word_picture(key, under, &name, content).await {
                Ok(picture) => sent.push(picture),
                Err(error) => {
                    // The server may have kept this one too, when only its answer was lost.
                    take_back(connection, key, &keys[..=sent.len()]).await;
                    return Err(not_taken(path, error));
                }
            }
        }
        Ok(sent)
    }
}

impl<'a> ReadPicture<'a> {
    fn from(path: &'a Path) -> Result<Self, Failure> {
        let name = sendable(path)?;
        let content = fs::read(path).map_err(|error| unreadable(path, &error))?;
        if !FileKind::of(&content).is_picture() {
            return Err(Failure::refused(
                "not_a_picture",
                format!(
                    "{} is not a PNG, JPEG, GIF or WebP picture, whatever its name says.",
                    path.display()
                ),
            ));
        }
        Ok(Self {
            path,
            name,
            content,
        })
    }
}

/// Takes back the pictures under `sent`, whose words the run `key` was not told. The server keeps one
/// that words name after all, and removes one that cannot be taken back now a day or two later.
pub(super) async fn take_back(connection: &Connection, key: &RunKey, sent: &[SendingKey]) {
    for picture in sent {
        let taken_back = connection.client.take_back_word_picture(key, picture);
        if let Err(error) = taken_back.await {
            tracing::debug!(%error, "a picture whose words were not taken could not be taken back");
            return;
        }
    }
}
