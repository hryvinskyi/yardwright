//! Taking one picture: the command of a view runs, and what it left is a picture or is none.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::Duration;

use nix::libc::{O_NOFOLLOW, O_NONBLOCK};
use sha2::{Digest as _, Sha256};

use yw_domain::commit::CommitSha;
use yw_domain::run::view::{Picture, PictureDigest, PictureError, PngSize};
use yw_run::output::OutputEnd;

use super::{NoPicture, Side};
use crate::checks::CheckedOutcome;
use crate::commands::{Commands, NOT_THE_WORK, ShellCommand, Unfinished};
use crate::launch::Place;
use crate::settings::ViewCommand;
use crate::trees::TreeError;

/// What the names of the files begin with that hold what the command of a view printed.
const OUTPUT: &str = "view";

/// The variables that tell a command where its picture goes, and which side it takes.
const FILE_VAR: &str = "YW_VIEW_FILE";
const SIDE_VAR: &str = "YW_VIEW";

/// How much of the time a run has left one picture may take that is not needed: the run works on
/// afterwards, and has other views.
const SHARE: u32 = 4;

/// A picture that is to be taken.
#[derive(Clone, Copy)]
pub(crate) struct WantedPicture<'v> {
    /// Of what.
    pub(crate) view: &'v ViewCommand,
    /// Before the work or after it.
    pub(crate) side: Side,
    /// The commit that the tree is at.
    pub(crate) commit: &'v CommitSha,
}

impl WantedPicture<'_> {
    /// Whether the run does not go on without it. What the work adds is not there before it, so only a
    /// picture from after the work is ever needed.
    pub(crate) fn is_needed(self) -> bool {
        self.view.needed && self.side == Side::After
    }
}

/// What came of a command that was to take a picture.
pub(crate) enum Photographed {
    /// The picture and its bytes.
    Picture(Picture, Vec<u8>),
    /// There is none.
    Nothing {
        /// Why not.
        why: NoPicture,
        /// The file with what the command printed; none when it was not started.
        printed: Option<PathBuf>,
    },
}

/// Takes pictures.
pub(crate) struct Photographer<'a> {
    commands: &'a Commands<'a>,
    waits: &'a [Duration],
}

impl<'a> Photographer<'a> {
    /// Takes pictures by `commands`. One that is needed is tried again after each of `waits` while its
    /// command says that the work is not at fault.
    pub(crate) const fn new(commands: &'a Commands<'a>, waits: &'a [Duration]) -> Self {
        Self { commands, waits }
    }

    /// Takes the picture `wanted` at `place`. `left` says how much time the run has, and `verify_tree`
    /// whether the tree is still at the commit.
    ///
    /// # Errors
    /// How the run's work ends when the command did not leave it as it was: its time was up, a person
    /// stopped it, or the tree is another.
    pub(crate) fn take(
        &self,
        wanted: WantedPicture<'_>,
        place: Place<'_>,
        left: impl Fn() -> Duration,
        verify_tree: impl Fn() -> Result<(), TreeError>,
    ) -> Result<Photographed, CheckedOutcome> {
        let WantedPicture { view, side, .. } = wanted;
        let of_the_view = format!("The command of the view '{}'", view.name);
        let not_run = |error| CheckedOutcome::of(Unfinished::NotRun(error), of_the_view.as_str());
        let timeout = Duration::try_from(view.timeout).unwrap_or_default();
        let waits = if wanted.is_needed() { self.waits } else { &[] };
        let mut waits = waits.iter();
        loop {
            let left_now = left();
            if !wanted.is_needed() && timeout > left_now / SHARE {
                let (why, printed) = (NoPicture::NoTimeLeft, None);
                return Ok(Photographed::Nothing { why, printed });
            }
            let empty = EmptyPlace::make(&place.records.dir()).map_err(not_run)?;
            let file = empty.0.join(format!("{}.png", view.name));
            let command = ShellCommand {
                program: &format!("view {}, {}", view.name, side.word()),
                kind: OUTPUT,
                command: &view.command,
                variables: &[
                    (FILE_VAR, file.as_os_str()),
                    (SIDE_VAR, side.word().as_ref()),
                ],
                evidence_head: None,
                time: Some(timeout),
            };
            let ran = self
                .commands
                .run(&command, place, left_now, end_of, &verify_tree);
            let (why, printed) = match ran {
                Ok(ran) => match taken(ran.status, &file, wanted.commit) {
                    Ok((picture, content)) => return Ok(Photographed::Picture(picture, content)),
                    Err(why) => (why, ran.printed),
                },
                Err(Unfinished::OwnTimeUp(printed)) => (NoPicture::OutOfTime, printed),
                Err(unfinished) => return Err(CheckedOutcome::of(unfinished, &of_the_view)),
            };
            match waits.next() {
                Some(wait) if why == NoPicture::Exited(NOT_THE_WORK) => {
                    self.commands.pause((*wait).min(left()));
                }
                Some(_) | None => {
                    let printed = Some(printed);
                    return Ok(Photographed::Nothing { why, printed });
                }
            }
        }
    }
}

/// How the command of a view ended, for those who read what it printed.
fn end_of(status: ExitStatus) -> OutputEnd {
    match status.code() {
        Some(0) => OutputEnd::Passed,
        Some(NOT_THE_WORK) => OutputEnd::Disturbed,
        Some(_) | None => OutputEnd::Failed,
    }
}

/// The picture of `commit` that a command left in `file` which ended with `status`, and its bytes.
fn taken(
    status: ExitStatus,
    file: &Path,
    commit: &CommitSha,
) -> Result<(Picture, Vec<u8>), NoPicture> {
    match status.code() {
        Some(0) => {}
        Some(code) => return Err(NoPicture::Exited(code)),
        None => return Err(NoPicture::EndedBySignal),
    }
    let content = content_of(file)?;
    let size = PngSize::read(&content).ok_or(NoPicture::NotPng)?;
    let digest: String = Sha256::digest(&content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let digest = PictureDigest::parse(&digest).map_err(|_| NoPicture::NotPng)?;
    let bytes = u64::try_from(content.len()).unwrap_or(u64::MAX);
    let picture =
        Picture::new(digest, size, bytes, commit.clone()).map_err(|error| match error {
            PictureError::Sides => NoPicture::NotPng,
            PictureError::Bytes => NoPicture::TooLarge,
        })?;
    Ok((picture, content))
}

/// What is in the regular file `file`, up to the first byte that is too much for a picture. A link in
/// its place is not followed, and a pipe there is not waited for.
fn content_of(file: &Path) -> Result<Vec<u8>, NoPicture> {
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK)
        .open(file);
    let file = opened.map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            NoPicture::NoFile
        } else {
            NoPicture::NotPng
        }
    })?;
    if !file.metadata().is_ok_and(|file| file.is_file()) {
        return Err(NoPicture::NotPng);
    }
    let mut content = Vec::new();
    file.take(Picture::MAX_BYTES + 1)
        .read_to_end(&mut content)
        .map_err(|_| NoPicture::NotPng)?;
    Ok(content)
}

/// An empty directory that only its owner can open, for one run of a command. It goes with what the
/// command left in it.
struct EmptyPlace(PathBuf);

impl EmptyPlace {
    /// Makes one in `records`, the directory of the stage's records. What an earlier command left that
    /// could not be removed is passed over.
    fn make(records: &Path) -> io::Result<Self> {
        // The command starts elsewhere, so it is told the whole path.
        let records = fs::canonicalize(records)?;
        let mut number = 1_u32;
        loop {
            let place = records.join(format!("picture-{number}"));
            match DirBuilder::new().mode(0o700).create(&place) {
                Ok(()) => return Ok(Self(place)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for EmptyPlace {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            tracing::debug!(%error, "the place of a picture could not be removed");
        }
    }
}

#[cfg(test)]
#[path = "photographer_tests.rs"]
mod tests;
