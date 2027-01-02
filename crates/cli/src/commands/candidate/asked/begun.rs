//! Beginning what is asked for in the browser as a process of its own, once for each key, and asking a check to
//! stop.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::process::Child;
use std::time::{Duration, SystemTime};

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

use yw_domain::item::SendingKey;
use yw_domain::run::candidates::{CandidateAnswer, CandidateRefusal, Said, WhyCode};
use yw_domain::run::story::plain_line;

use super::super::journal::Journals;
use super::processes::Process;
use super::sought::{Ready, Sought, Unbegun};
use super::work::{AskedDir, End, Kept, Word};
use super::{Heard, Outcome, checkout, unreadable};
use crate::commands::fresh::is_fresh;
use crate::commands::kept::{Alone, private_dir};
use crate::commands::lock::{release, take_within};
use crate::commands::work_dir::{clear_old, program_in};
use crate::context::Context;
use crate::failure::Failure;

/// How long a listener waits for another one that begins something: that one looks at the file and at Git.
const PATIENCE: Duration = Duration::from_secs(10);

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
    let not_started = |error: io::Error| {
        let why = format!("Its process could not be started: {error}.");
        Unbegun::not_started(Failure::config("not_started", why), ctx)
    };
    // Listeners of two checkouts share what is kept, and the same key may reach both.
    let _turn = Turn::within(&journals, PATIENCE).map_err(not_started)?;
    if dir.is_started() {
        return Ok(None);
    }
    let Ready { work, to_do } = sought.work(&dirs, &journals, ctx)?;
    clear_old(&journals.asked(), SystemTime::now());
    let kept = Kept::now(key.clone(), work);
    let started = started(&dir, &kept, &heard.program, dirs.work_tree());
    let child = started.map_err(|error| {
        let unbegun = not_started(error);
        say_unbegun(&dir, &unbegun);
        unbegun
    })?;
    Ok(Some((child, to_do)))
}

/// Holds that no other listener begins something with what is kept, until it is dropped.
struct Turn(File);

impl Turn {
    /// The turn of this process, once the others that have theirs are done.
    fn within(journals: &Journals, patience: Duration) -> io::Result<Self> {
        let path = journals.beginning();
        path.parent().map_or(Ok(()), private_dir)?;
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)?;
        if take_within(&file, patience)? {
            Ok(Self(file))
        } else {
            let why = "another yw run listen of this repository is beginning something";
            Err(io::Error::new(ErrorKind::TimedOut, why))
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        release(&self.0);
    }
}

/// Writes `kept` down in `dir` and begins its process, by `program` in `checkout`.
fn started(dir: &AskedDir, kept: &Kept, program: &Path, checkout: &Path) -> io::Result<Child> {
    // What is there comes from an attempt that began no process.
    dir.remove();
    dir.write(kept)?;
    let mut command = program_in(program, checkout, dir.output()?)?;
    let mut place = OsString::from("--asked=");
    place.push(dir.path());
    command.args(kept.work.arguments()).arg(place);
    // From here on no process is begun under this key again, whatever happens to this one.
    dir.start()?;
    command.spawn()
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
