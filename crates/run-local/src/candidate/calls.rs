//! The calls of the program that publishes one approved candidate.

use std::cell::Cell;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use yw_candidate::{Outside, Requested, Revision, Seen};
use yw_domain::proposal::{LONGEST_CALL, ProposalWords, ProposedCandidate, WhatItIsCalled};
use yw_domain::settings::format_duration;
use yw_extension::{
    Asking, ChangeSent, Protocol, PublishAnswer, PublishRequest, PublishedAnswer, PublishedRequest,
};
use yw_extension_host::Called;
use yw_run::output::{OutputEnd, OutputStage};

use super::on_the_wall::{Ended, WallClock, ended_by};
use super::program::ReleaseProgram;
use crate::environment::Environment;
use crate::extensions::recorded::{Means, ask_recorded};
use crate::launch::Agents;
use crate::outputs::StageRecords;
use crate::trees::{TreeError, Trees};

/// How long the program may take to tell what became of a publication.
const LONGEST_LOOK: time::Duration = time::Duration::minutes(2);

/// How long after it was asked for a leave can be used. The server lets nobody else ask for the time of the
/// longest call and a minute, by its own clock.
const LEAVE_HOLDS: Duration = Duration::from_secs(30);

/// The leave to call the program once.
#[derive(Debug, Default)]
pub struct Leave(Cell<Option<SystemTime>>);

impl Leave {
    /// The leave was given, and was asked for at this moment by the clock on the wall: a computer that sleeps
    /// stops every other one.
    pub fn given(&self, asked_at: SystemTime) {
        self.0.set(Some(asked_at));
    }

    /// Until when a program that is called at `now` may work; `None` when it may not be called. The leave is
    /// used up.
    fn used_at(&self, now: SystemTime) -> Option<SystemTime> {
        let asked_at = self.0.take()?;
        let since = now.duration_since(asked_at).ok()?;
        (since <= LEAVE_HOLDS).then(|| asked_at + LEAVE_HOLDS + LONGEST_CALL.unsigned_abs())
    }
}

/// Asks the program about the publication known by one key. Every call leaves its request, its answer and
/// what else was printed in the records, and no value of a variable.
pub struct ReleaseCalls<'a> {
    program: &'a ReleaseProgram,
    trees: &'a Trees,
    terminal: &'a (dyn Fn(&str) -> Option<OsString> + Sync),
    key: &'a str,
    approved: &'a ProposedCandidate,
    /// The git folder that has the commit.
    repository: String,
    records: StageRecords,
    leave: &'a Leave,
    clock: WallClock<'a>,
    stop: Arc<AtomicBool>,
}

/// Where a program is called, and what holds it back.
pub struct Calling<'a> {
    /// The checkout whose commits are published.
    pub trees: &'a Trees,
    /// The variables of the person's terminal.
    pub terminal: &'a (dyn Fn(&str) -> Option<OsString> + Sync),
    /// The directory for the files of the calls.
    pub records: &'a Path,
    /// The leave to have it publish.
    pub leave: &'a Leave,
    /// The clock by which the leave is given.
    pub clock: WallClock<'a>,
    /// Raised when a person stops the publication.
    pub stop: Arc<AtomicBool>,
}

/// Which of its calls it is, by what the names of its files begin with.
#[derive(Clone, Copy)]
struct Kind {
    files: [&'static str; 2],
    time: time::Duration,
    /// When it has to be over by the clock on the wall.
    until: Option<SystemTime>,
}

impl<'a> ReleaseCalls<'a> {
    /// Calls of the `program` for the `approved` candidate, by this `key`.
    ///
    /// # Errors
    /// The directory for the records cannot be made, or the git folder is not known.
    pub fn new(
        program: &'a ReleaseProgram,
        (key, approved): (&'a str, &'a ProposedCandidate),
        calling: Calling<'a>,
    ) -> Result<Self, TreeError> {
        let repository = calling.trees.shared_folder()?;
        let repository = repository.to_str();
        let not_utf_8 = || io::Error::other("the path of the git folder is not UTF-8");
        let name = "calls".to_owned();
        Ok(Self {
            program,
            trees: calling.trees,
            terminal: calling.terminal,
            key,
            approved,
            repository: repository.ok_or_else(not_utf_8)?.to_owned(),
            records: StageRecords::make(calling.records, name, OutputStage::Publishing, 1)?,
            leave: calling.leave,
            clock: calling.clock,
            stop: calling.stop,
        })
    }

    /// Has the program do what `request` makes for the protocol that it speaks, or tells a person why there is
    /// no answer.
    fn ask<R: Asking>(
        &self,
        kind: Kind,
        request: impl FnOnce(Protocol) -> R,
    ) -> Result<R::Answer, String> {
        let (installed, barred) = self
            .program
            .ready(self.trees)
            .map_err(|why| why.to_string())?;
        let environment = Environment::new(self.terminal, self.program.variables()).of_source();
        let request = request(installed.protocol());
        let call = |stop: &AtomicBool| {
            let means = Means {
                records: &self.records,
                name: installed.id().as_str(),
                files: kind.files,
                environment: &environment,
                barred: &barred,
                passes: false,
                time: kind.time.unsigned_abs(),
                grace: Agents::GRACE,
                stop,
            };
            ask_recorded(&installed, &request, &means, end_of)
        };
        let ended = match kind.until {
            Some(until) => ended_by(until, self.clock, &self.stop, call),
            None => Ok(Ended {
                answer: call(&self.stop),
                is_late: false,
            }),
        };
        let unprepared = |error: io::Error| {
            format!("the call of the program that publishes could not be prepared: {error}")
        };
        let Ended { answer, is_late } = ended.map_err(unprepared)?;
        let told = answer.map_err(unprepared)?;
        let printed = format!(
            "What it printed is in {} and {}",
            told.answer.display(),
            told.errors.display()
        );
        match told.called {
            Called::Answered(answer) => Ok(answer),
            Called::Failed(fault) => Err(format!(
                "the program that publishes failed: {fault}. {printed}"
            )),
            Called::OutOfTime => Err(format!(
                "the program that publishes did not end within {}. {printed}",
                format_duration(kind.time)
            )),
            Called::Stopped if is_late => Err(format!(
                "the program that publishes was stopped: the computer slept while it worked, or its clock was \
                 set, and by now another one may ask. {printed}"
            )),
            Called::Stopped => Err("the program that publishes was stopped".to_owned()),
        }
    }
}

impl Outside for ReleaseCalls<'_> {
    fn publish(&mut self) -> Requested {
        let Some(until) = self.leave.used_at((self.clock)()) else {
            return Requested::Unknown {
                why: "the program that publishes was not called: the computer slept, or was too slow, after \
                      the server let it"
                    .to_owned(),
            };
        };
        let approved = self.approved;
        let changes = approved.changes.iter().map(|change| ChangeSent {
            name: change.name.as_str(),
            revision: change.revision.as_str(),
            title: change.title.as_str(),
        });
        let changes: Vec<_> = changes.collect();
        let kind = Kind {
            files: ["publish", "publish-errors"],
            time: LONGEST_CALL,
            until: Some(until),
        };
        let answer = self.ask(kind, |protocol| PublishRequest {
            protocol,
            key: self.key,
            recipient: approved.recipient.as_str(),
            candidate: approved.candidate.as_str(),
            commit: approved.commit.as_str(),
            base: approved.base.commit.as_str(),
            changes: &changes,
            repository: &self.repository,
            settings: self.program.settings(),
            seconds_left: kind.time.unsigned_abs().as_secs(),
        });
        match answer {
            Ok(PublishAnswer::Taken { reference }) => match called(&reference) {
                Ok(reference) => Requested::Taken { reference },
                Err(why) => Requested::Unknown { why },
            },
            Ok(PublishAnswer::Refused { reason }) => Requested::Refused {
                reason: said(&reason),
            },
            Ok(PublishAnswer::Broken { reason }) => Requested::Unknown {
                why: broken(&reason),
            },
            Err(why) => Requested::Unknown { why },
        }
    }

    fn published(&mut self) -> Seen {
        let approved = self.approved;
        let kind = Kind {
            files: ["published", "published-errors"],
            time: LONGEST_LOOK,
            until: None,
        };
        let answer = self.ask(kind, |protocol| PublishedRequest {
            protocol,
            key: self.key,
            recipient: approved.recipient.as_str(),
            candidate: approved.candidate.as_str(),
            commit: approved.commit.as_str(),
            repository: &self.repository,
            settings: self.program.settings(),
            seconds_left: kind.time.unsigned_abs().as_secs(),
        });
        let seen = answer.and_then(|answer| match answer {
            PublishedAnswer::Absent => Ok(Seen::Absent),
            PublishedAnswer::Begun { reason } => Ok(Seen::Begun {
                reason: said(&reason),
            }),
            PublishedAnswer::Taken { reference } => Ok(Seen::Taken {
                reference: called(&reference)?,
            }),
            PublishedAnswer::Live { version, commit } => Ok(Seen::Live {
                version: called(&version)?,
                commit: commit
                    .map(Revision::parse)
                    .transpose()
                    .map_err(|why| why.to_string())?,
            }),
            PublishedAnswer::Failed { reason } => Ok(Seen::Failed {
                reason: said(&reason),
            }),
            PublishedAnswer::Broken { reason } => Err(broken(&reason)),
        });
        seen.unwrap_or_else(|why| Seen::Unknown { why })
    }
}

/// How a call ended, for those who read what was printed.
const fn end_of<A>(called: &Called<A>) -> OutputEnd {
    match called {
        Called::Answered(_) => OutputEnd::Passed,
        Called::Failed(_) => OutputEnd::Disturbed,
        Called::OutOfTime => OutputEnd::OutOfTime,
        Called::Stopped => OutputEnd::Stopped,
    }
}

/// What the program calls a version or a request, as others are told it.
fn called(text: &str) -> Result<String, String> {
    let name = WhatItIsCalled::of(text).map(|name| name.as_str().to_owned());
    name.ok_or_else(|| {
        "the program that publishes gives a name that holds nothing a person could read".to_owned()
    })
}

/// A reason of the program as others are told it.
fn said(reason: &str) -> String {
    ProposalWords::of(reason).map_or_else(
        || "the program gave no reason that a person could read".to_owned(),
        |words| words.as_str().to_owned(),
    )
}

fn broken(reason: &str) -> String {
    format!("the program that publishes failed: {}", said(reason))
}
