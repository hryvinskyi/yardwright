//! Beginning what is asked for in the browser as a process of its own, once for each key, and asking a check to
//! stop.

use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::Child;
use std::time::SystemTime;

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

use yw_domain::item::SendingKey;
use yw_domain::run::candidates::{CandidateAnswer, CandidateRefusal, Said, WhyCode};
use yw_domain::run::story::plain_line;

use super::processes::Process;
use super::sought::{Ready, Sought, Unbegun};
use super::work::{AskedDir, End, Kept, Word};
use super::{Heard, Outcome, checkout, unreadable};
use crate::commands::fresh::is_fresh;
use crate::commands::kept::Alone;
use crate::commands::work_dir::{clear_old, program_in};
use crate::context::Context;
use crate::failure::Failure;

/// Begins what is `sought` under `key`, unless one was begun under it before.
pub(super) fn begin(
    key: &SendingKey,
    sought: &Sought<'_>,
    heard: &Heard,
    ctx: &Context,
) -> Outcome {
    let (answer, news, begun) = match begun(key, sought, heard, ctx) {
        Ok(None) => (CandidateAnswer::Began, None, None),
        Ok(Some((child, to_do))) => {
            let news = format!("You asked in the browser to {to_do}.");
            (CandidateAnswer::Began, Some(news), Some(child))
        }
        Err(Unbegun { refusal, why }) => {
            let news = format!("{sought} was not begun: {}", plain_line(&why));
            (CandidateAnswer::Refused(refusal), Some(news), None)
        }
    };
    Outcome {
        answer: Some(answer),
        news,
        begun,
    }
}

/// The process, and what the person asked for as something to do; none when one was begun under `key` before.
fn begun(
    key: &SendingKey,
    sought: &Sought<'_>,
    heard: &Heard,
    ctx: &Context,
) -> Result<Option<(Child, String)>, Unbegun> {
    let (dirs, journals) = checkout(ctx)
        .map_err(|failure| Unbegun::new(unreadable(&failure.message), failure.message))?;
    let dir = AskedDir::of(&journals, key);
    if dir.is_started() {
        return Ok(None);
    }
    if !is_fresh(heard.asked_at, SystemTime::now()) {
        return Err(Unbegun::new(
            CandidateRefusal::TooLate,
            "this machine came to it more than a minute after it asked for what there is to do. Ask again.",
        ));
    }
    let Ready { work, to_do } = sought.work(&dirs, &journals, ctx)?;
    clear_old(&journals.asked(), SystemTime::now());
    let kept = Kept::now(key.clone(), work);
    let started = started(&dir, &kept, &heard.program, dirs.work_tree());
    let started = started.map_err(|error| {
        let why = format!("Its process could not be started: {error}.");
        let unbegun = Unbegun::not_started(Failure::config("not_started", why), ctx);
        say_unbegun(&dir, &unbegun);
        unbegun
    })?;
    Ok(started.map(|child| (child, to_do)))
}

/// Writes `kept` down in `dir` and begins its process, by `program` in `checkout`; none when another listener
/// was the first to begin it.
fn started(
    dir: &AskedDir,
    kept: &Kept,
    program: &Path,
    checkout: &Path,
) -> io::Result<Option<Child>> {
    // What is there comes from an attempt that began no process.
    dir.remove();
    dir.write(kept)?;
    let mut command = program_in(program, checkout, dir.output()?)?;
    let mut place = OsString::from("--asked=");
    place.push(dir.path());
    command.args(kept.work.arguments()).arg(place);
    // From here on no process is begun under this key again, whatever happens to this one.
    match dir.start() {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(None),
        started => started?,
    }
    command.spawn().map(Some)
}

/// Says in `dir` too that nothing was begun, for whoever looks at the processes.
fn say_unbegun(dir: &AskedDir, unbegun: &Unbegun) {
    let CandidateRefusal::NotStarted(words) = &unbegun.refusal else {
        return;
    };
    let Ok(code) = WhyCode::parse("not_started") else {
        return;
    };
    let word = Word {
        end: Some(End::Refused(Said {
            code,
            words: words.clone(),
        })),
        ..Word::default()
    };
    if let Err(error) = dir.say(&word) {
        tracing::debug!(%error, "that nothing was begun could not be written down");
    }
}

/// Asks the check under `key` to stop. There is no answer until it can be asked.
pub(super) fn stop(key: &SendingKey, ctx: &Context) -> Outcome {
    let Ok((_, journals)) = checkout(ctx) else {
        return Outcome::default();
    };
    let process = Process::of(&journals, key).filter(Process::runs);
    let Some(scenario) = process.as_ref().and_then(|one| one.work().checks()) else {
        return Outcome {
            answer: Some(CandidateAnswer::Over),
            ..Outcome::default()
        };
    };
    let dir = AskedDir::of(&journals, key);
    let asked = Alone::holder(dir.path()).is_some_and(|process| {
        let asked = kill(Pid::from_raw(process), Signal::SIGTERM);
        asked
            .inspect_err(|error| tracing::debug!(%error, "a check could not be asked to stop"))
            .is_ok()
    });
    if !asked {
        return Outcome::default();
    }
    Outcome {
        answer: Some(CandidateAnswer::Stops),
        news: Some(format!(
            "You asked in the browser to stop the check of {scenario}."
        )),
        begun: None,
    }
}
