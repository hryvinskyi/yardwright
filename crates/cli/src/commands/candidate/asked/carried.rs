//! The process of something that was asked for in the browser: it holds the directory of that for as long as it
//! lives, and says there how it goes and how it ended.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use yw_candidate::CandidateId;
use yw_domain::proposal::CandidateDigest;
use yw_domain::run::candidates::{Said, WhyCode};

use super::super::journal::digest_of;
use super::words::words;
use super::work::{AskedDir, End, Kept, Word};
use crate::commands::kept::Alone;
use crate::commands::said::places;
use crate::commands::stop_signals::signals;
use crate::context::Context;
use crate::failure::Failure;

/// What this process carries out, for as long as it lives.
pub(in super::super) struct Carrying {
    dir: AskedDir,
    candidate: RefCell<Option<CandidateDigest>>,
    _alone: Alone,
}

impl Carrying {
    /// Takes on what is written down in the directory at `path`; none when another process is at it, or its end
    /// is said.
    fn begin(path: &Path) -> Result<Option<Self>, Failure> {
        let nothing = || {
            Failure::config(
                "nothing_asked",
                "There is nothing here to carry out; yw run listen starts this command itself.",
            )
        };
        let dir = AskedDir::at(path.to_owned());
        dir.kept().filter(Kept::is_known).ok_or_else(nothing)?;
        let alone = Alone::in_dir(path).map_err(|error| {
            tracing::debug!(%error, "what was asked for could not be held");
            nothing()
        })?;
        let has_ended = || dir.word().is_some_and(|word| word.end.is_some());
        Ok(alone.filter(|_| !has_ended()).map(|alone| Self {
            dir,
            candidate: RefCell::default(),
            _alone: alone,
        }))
    }

    /// Says which candidate it is about.
    pub(in super::super) fn is_about(&self, id: &CandidateId) {
        self.candidate.replace(digest_of(id).ok());
        self.say(None);
    }

    /// Says that it came to its end.
    fn ended(&self, done: &Result<(), Failure>, ctx: &Context) {
        let end = match done {
            Err(failure) if !failure.answered => {
                let code = WhyCode::parse(&failure.code);
                code.map(|code| {
                    let words = words(failure, &places(ctx), &self.rest(ctx));
                    End::Refused(Said { code, words })
                })
                .ok()
            }
            Ok(()) | Err(_) => Some(End::Done),
        };
        self.say(end);
    }

    /// Where the rest is of a reason that is not told whole.
    fn rest(&self, ctx: &Context) -> String {
        let output = ctx.locations().map_or_else(
            |_| "its output".to_owned(),
            |locations| self.dir.output_from(locations.state_dir()),
        );
        format!(
            "What its process printed is in {output}, in the state directory of yw on that machine."
        )
    }

    fn say(&self, end: Option<End>) {
        let word = Word {
            candidate: self.candidate.borrow().clone(),
            end,
        };
        if let Err(error) = self.dir.say(&word) {
            // Whoever looks finds the process gone, and says that nobody knows what came of it.
            tracing::debug!(%error, "how a process went could not be written down");
        }
    }
}

/// Carries out what is written down in the directory at `path`: `work` does it, gets the flag that is set when
/// this process is asked to end, and its end is said there. Does nothing where another process is at it, or
/// where the end is said.
///
/// # Errors
/// The failure of `work`; a [`Failure`] when nothing is written down there.
pub(in super::super) async fn carry_out(
    path: &Path,
    ctx: &Context,
    work: impl AsyncFnOnce(&Arc<AtomicBool>, &Carrying) -> Result<(), Failure>,
) -> Result<(), Failure> {
    // Heard first: whoever finds this process by its lock may ask it to end at once.
    let (stop, _heard) = signals();
    let Some(carrying) = Carrying::begin(path)? else {
        return Ok(());
    };
    let done = work(&stop, &carrying).await;
    carrying.ended(&done, ctx);
    done
}
