//! The process of something that was asked for in the browser: it holds the directory of that for as long as it
//! lives, and says there how it goes and how it ended.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use yw_candidate::CandidateId;
use yw_domain::ids::ProposalId;
use yw_domain::run::candidates::{Said, WhyCode};

use super::super::journal::digest_of;
use super::words::words;
use super::work::{AskedDir, End, Kept, Word};
use crate::commands::kept::Alone;
use crate::commands::said::places;
use crate::commands::stop_signals::signals;
use crate::context::Context;
use crate::failure::{Failure, Kind};

/// What this process carries out, for as long as it lives.
pub(in super::super) struct Carrying {
    dir: AskedDir,
    /// What it says for as long as it is at work.
    word: RefCell<Word>,
    /// Whether nobody knows what came of it when no answer arrived.
    is_open_without_answer: bool,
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
        let kept = dir.kept().filter(Kept::is_known).ok_or_else(nothing)?;
        let alone = Alone::in_dir(path).map_err(|error| {
            tracing::debug!(%error, "what was asked for could not be held");
            nothing()
        })?;
        let has_ended = || dir.word().is_some_and(|word| word.end.is_some());
        Ok(alone.filter(|_| !has_ended()).map(|alone| Self {
            dir,
            word: RefCell::default(),
            is_open_without_answer: kept.work.is_done_elsewhere(),
            _alone: alone,
        }))
    }

    /// Says which candidate it is about.
    pub(in super::super) fn is_about(&self, id: &CandidateId) {
        self.word.borrow_mut().candidate = digest_of(id).ok();
        self.say(None);
    }

    /// Says which proposal it made or found.
    pub(in super::super) fn makes(&self, proposal: ProposalId) {
        self.word.borrow_mut().proposal = Some(proposal);
        self.say(None);
    }

    /// Says that it came to its end.
    fn ended(&self, done: &Result<(), Failure>, ctx: &Context) {
        let end = match done {
            Err(failure) if !failure.answered => {
                let code = WhyCode::parse(&failure.code);
                code.map(|code| {
                    let words = words(failure, &places(ctx), &self.rest(ctx));
                    let said = Said { code, words };
                    let is_open = self.is_open_without_answer && !failure.is_undone;
                    if is_open && failure.kind == Kind::Unreachable {
                        End::Unsure(said)
                    } else {
                        End::Refused(said)
                    }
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
            end,
            ..self.word.borrow().clone()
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

/// Does `work`, which comes to its end by itself in a moment: as [`carry_out`] does when it was `asked` for in
/// the browser, and else as it is. It gets what says how it goes, where somebody asked. A signal does not end
/// it then: half of it may be done, and its end is said.
///
/// # Errors
/// The failure of `work`; a [`Failure`] when nothing is written down where it was `asked` for.
pub(in super::super) async fn done_for(
    asked: Option<&Path>,
    ctx: &Context,
    work: impl AsyncFnOnce(Option<&Carrying>) -> Result<(), Failure>,
) -> Result<(), Failure> {
    match asked {
        Some(path) => carry_out(path, ctx, async |_, carrying| work(Some(carrying)).await).await,
        None => work(None).await,
    }
}
