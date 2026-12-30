//! The pictures of a run's story, sent one at a time to a server that waits for them. What became of
//! each is written down at once, so that the next process sends only what is left.

use std::collections::BTreeSet;
use std::fs;
use std::pin::pin;
use std::time::Instant;

use sha2::{Digest as _, Sha256};
use tokio::sync::watch;

use yw_client::{Client, ClientError};
use yw_domain::run::RunReport;
use yw_domain::run::view::{After, PictureDigest, ShownView, ViewName};
use yw_run_local::{Side, ViewFiles};

use super::teller::{AGAIN, Deaf, Told, keep};
use crate::commands::run::journal::{Journal, LastReport};

/// How the sending of the pictures goes in this process.
pub(super) struct ToldPictures {
    /// With the limits of a client that sends files.
    client: Client,
    /// How often in a row the server did not take one that it may take later.
    missed: usize,
    /// When that one is tried again.
    again: Option<Instant>,
    /// Those that this process sends no more though the server waits for them: it was not the server
    /// that refused them, or it serves nothing to this machine as it is.
    left: BTreeSet<PictureDigest>,
    /// Whether it was said that pictures are still sent after the work was over.
    is_said: bool,
}

impl ToldPictures {
    pub(super) const fn new(client: Client) -> Self {
        Self {
            client,
            missed: 0,
            again: None,
            left: BTreeSet::new(),
            is_said: false,
        }
    }

    /// Until when a picture waits to be sent again; `None` when none waits.
    pub(super) const fn put_off(&self) -> Option<Instant> {
        self.again
    }

    /// Has none wait to be sent again.
    pub(super) const fn let_go(&mut self) {
        self.again = None;
        self.missed = 0;
    }

    /// Sends the first picture that the server waits for since it took the report `last`, and strikes
    /// it out there once nothing more can come of it. One that the server may take later is put off, or
    /// tried again without that once the work is over, which `leaving` says. One that did not come as
    /// far as the server is left to the next process. When a picture is on its way once the work is
    /// over, `say` is called, once in all.
    pub(super) async fn tell(
        &mut self,
        journal: &Journal,
        last: &mut LastReport,
        leaving: &watch::Receiver<Option<Instant>>,
        say: impl FnOnce(),
    ) -> Told {
        let mut wanted = last.wanted.iter();
        let Some(sha256) = wanted.find(|one| !self.left.contains(one)).cloned() else {
            self.let_go();
            return Told::All;
        };
        let is_over = || leaving.borrow().is_some();
        if !is_over() && self.again.is_some_and(|again| Instant::now() < again) {
            return Told::All;
        }
        self.again = None;
        let Some(content) = content_of(&sha256, &last.report, journal) else {
            journal.note(&format!("picture_gone {sha256}"));
            strike(journal, last, &sha256);
            return Told::Part;
        };
        let mut sending = pin!(
            self.client
                .send_run_picture(journal.key(), &sha256, content)
        );
        let answer = tokio::select! {
            biased;
            answer = &mut sending => answer,
            true = left(leaving.clone()) => {
                if !std::mem::replace(&mut self.is_said, true) {
                    say();
                }
                sending.await
            }
        };
        let Err(error) = answer else {
            self.missed = 0;
            strike(journal, last, &sha256);
            return Told::Part;
        };
        match Deaf::of(&error) {
            Deaf::ForNow => {
                tracing::debug!(code = error.code(), "the server did not take a picture");
                if is_over() {
                    return Told::Unheard;
                }
                self.again = Some(Instant::now() + AGAIN[self.missed.min(AGAIN.len() - 1)]);
                self.missed += 1;
                return Told::All;
            }
            Deaf::ToThisReport => {
                journal.note(&format!("picture_refused {}", error.code()));
                strike(journal, last, &sha256);
            }
            Deaf::ToThisMachine => {
                if self.left.is_empty() {
                    journal.note(&format!("pictures_unsupported {}", error.code()));
                }
                if matches!(error, ClientError::Unexpected { .. }) {
                    // What answers in place of the server may let a smaller one through.
                    self.left.insert(sha256.clone());
                } else {
                    self.left.extend(last.wanted.iter().cloned());
                }
            }
            Deaf::Closed(closed) => return Told::Closed(closed),
        }
        self.missed = 0;
        Told::Part
    }
}

/// Ends when the work is over. Whether it is: it can also be that nobody will say so any more.
async fn left(mut leaving: watch::Receiver<Option<Instant>>) -> bool {
    leaving.wait_for(Option::is_some).await.is_ok()
}

/// Strikes one picture out of those the server waits for.
fn strike(journal: &Journal, last: &mut LastReport, one: &PictureDigest) {
    last.wanted.retain(|sha256| sha256 != one);
    keep(journal, last);
}

/// What the picture holds that the story of `report` knows by `sha256`; `None` when no file of it is
/// here any more. Another picture may have taken the place of one, so its bytes are looked at.
fn content_of(sha256: &PictureDigest, report: &RunReport, journal: &Journal) -> Option<Vec<u8>> {
    let files = ViewFiles::beside(&journal.records());
    let views = report.story.iter().flat_map(|told| told.story.views());
    views
        .flat_map(|view| places_of(view, sha256))
        .filter_map(|(view, side)| fs::read(files.file(view, side)?).ok())
        .find(|content| is_known_by(content, sha256))
}

/// Where `view` shows the picture that is known by `sha256`.
fn places_of<'a>(
    view: &'a ShownView,
    sha256: &'a PictureDigest,
) -> impl Iterator<Item = (&'a ViewName, Side)> {
    let after = match view.after() {
        After::Picture(picture) => Some(picture),
        After::Missing(_) => None,
    };
    [(view.before(), Side::Before), (after, Side::After)]
        .into_iter()
        .filter(move |(picture, _)| picture.is_some_and(|picture| picture.sha256() == sha256))
        .map(|(_, side)| (view.name(), side))
}

fn is_known_by(content: &[u8], sha256: &PictureDigest) -> bool {
    let digest = Sha256::digest(content);
    let digits: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    digits == sha256.as_str()
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
pub(super) mod tests;
