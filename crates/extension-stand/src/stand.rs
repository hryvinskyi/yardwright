//! Trying one extension on one case.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, File};
use std::io;

use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use thiserror::Error;
use yw_extension::{AnswerError, Asking, CheckAnswer, CheckRequest, Operation};
use yw_extension_host::{Barred, Call, Called, Installed, MadeOf};

use crate::amiss::{Amiss, Judged};
use crate::cases::{Case, Expected, Outcome};
use crate::errors_heard::Errors;
use crate::repository::Repository;
use crate::service::{Conduct, Service, nobody};

/// What every request of the stand is known by.
const ID: &str = "case-1";

const POLL: Duration = Duration::from_millis(5);

/// Gives the environment of a call for the variables that the extension is given.
pub type EnvironmentOf<'a> = dyn Fn(&[(String, String)]) -> Vec<(String, OsString)> + 'a;

/// Where an extension is tried. It is called there as it is elsewhere, and only its work is made up.
#[derive(Clone, Copy)]
pub struct Stand<'a> {
    /// The extension.
    pub installed: &'a Installed,
    /// What is in the environment of a call for which the extension is given these variables.
    pub environment: &'a EnvironmentOf<'a>,
    /// What each request tells of the work beside where it lies.
    pub context: &'a BTreeMap<String, String>,
    /// How long the extension has to end by itself when its time is up, or when it is stopped.
    pub grace: Duration,
    /// Raised when a person stops the stand.
    pub stop: &'a AtomicBool,
}

/// A person stopped the stand before a case was through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("it was stopped")]
pub struct Stopped;

impl Stand<'_> {
    /// What is amiss with the extension on this `case`: how its answer differs from the one that is wanted,
    /// and each rule that it does not keep while it is called several times.
    ///
    /// # Errors
    /// [`Stopped`] when a person stopped it. What was found by then says nothing.
    pub fn try_case(&self, case: &Case) -> Result<Vec<Amiss>, Stopped> {
        let installed = match self.fitted(case) {
            Ok(installed) => installed,
            Err(why) => return Ok(vec![Amiss::NotTried(why)]),
        };
        let mut trial = Trial {
            stand: self,
            case,
            installed: &installed,
            amiss: Vec::new(),
        };
        let tried = trial.tried();
        if self.stop.load(Ordering::Relaxed) {
            return Err(Stopped);
        }
        if let Err(error) = tried {
            trial.found(Amiss::NotTried(error.to_string()));
        }
        Ok(trial.amiss)
    }

    /// The extension as it is called for the `case`, when the case gives it what it needs and nothing that it
    /// has no use for.
    fn fitted(&self, case: &Case) -> Result<Cow<'_, Installed>, String> {
        let installed = self.installed;
        let settings = installed.settings().accept(&case.settings);
        settings.map_err(|why| format!("the extension does not take its settings: {why}"))?;
        let services = case.services.iter().map(|service| &service.variable);
        let given: Vec<&String> = case.variables.keys().chain(services).collect();
        let asks_for = installed.variables();
        if let Some(missing) = asks_for.iter().find(|name| !given.contains(name)) {
            return Err(format!(
                "the extension asks for the variable {missing}, and the case has none; write it under variables \
                 or services"
            ));
        }
        if let Some(beside) = given.into_iter().find(|name| !asks_for.contains(*name)) {
            return Err(format!(
                "the case gives the variable {beside}, and the manifest does not ask for it"
            ));
        }
        if let Some((name, _)) = case.variables.iter().find(|(_, value)| value.is_empty()) {
            return Err(format!(
                "the variable {name} is empty, and an extension is never called with such a one"
            ));
        }
        let is_module = matches!(installed.pin().made_of, MadeOf::Module { .. });
        if is_module && !case.services.is_empty() {
            return Err("a module reaches no service, so its cases have none".to_owned());
        }
        case.now.map_or(Ok(Cow::Borrowed(installed)), |now| {
            let standing = installed.with_calendar_at(now).map(Cow::Owned);
            standing.ok_or_else(|| {
                "only a module has a calendar that can be set, and the case says now".to_owned()
            })
        })
    }
}

/// One case that is tried.
struct Trial<'a> {
    stand: &'a Stand<'a>,
    case: &'a Case,
    installed: &'a Installed,
    amiss: Vec<Amiss>,
}

/// How a call is made.
#[derive(Debug, Clone, Copy)]
struct How<'a> {
    variables: &'a [(String, String)],
    /// Whether the request has keys that no protocol knows.
    with_more: bool,
    stop: &'a AtomicBool,
}

/// What came of a call.
struct Once {
    judged: Judged,
    errors: String,
    took: Duration,
}

impl Trial<'_> {
    /// Makes all calls, and notes what is amiss.
    fn tried(&mut self) -> io::Result<()> {
        let services = self.case.services.iter().map(|service| {
            let conduct = Conduct::Answers(service.answers.clone());
            Ok((service.variable.clone(), Service::begin(conduct)?))
        });
        let services: Vec<(String, Service)> = services.collect::<io::Result<_>>()?;
        let variables =
            self.with(|at| Ok(services.get(at).map(|(_, one)| one.address().into())))?;
        let as_it_is = How {
            variables: &variables,
            with_more: false,
            stop: self.stand.stop,
        };

        let work = self.work(0)?;
        let first = self.call(&work, as_it_is)?;
        self.compare(&first);
        let unanswered = services.iter().flat_map(|(_, one)| one.unanswered());
        self.amiss.extend(unanswered.map(Amiss::Unanswered));
        // Without an answer, or on other work, the next calls would tell the same again.
        let has_changed = self.amiss.contains(&Amiss::WorkChanged);
        if has_changed || matches!(first.judged, Judged::Not(_)) {
            return Ok(());
        }

        let again = self.call(&work, as_it_is)?.judged;
        if first.judged.is_as(&again) {
            self.pass_over_unknown_keys(&work, as_it_is, &first.judged)?;
            self.break_off(as_it_is, &first)?;
        } else {
            let first = first.judged.clone();
            self.found(Amiss::NotTheSame { first, again });
        }
        if services.iter().any(|(_, service)| service.was_asked()) {
            drop(services);
            self.go_without_services()?;
        }
        Ok(())
    }

    /// The variables of the case, with an address for each of its services by its place among them.
    fn with(
        &self,
        address: impl Fn(usize) -> io::Result<Option<String>>,
    ) -> io::Result<Vec<(String, String)>> {
        let mut variables: Vec<_> = self.case.variables.clone().into_iter().collect();
        for (at, service) in self.case.services.iter().enumerate() {
            let address = address(at)?;
            variables.extend(address.map(|address| (service.variable.clone(), address)));
        }
        Ok(variables)
    }

    /// The work of the case, as another commit in another folder for each `turn`.
    fn work(&self, turn: u64) -> io::Result<Repository> {
        let mut environment = (self.stand.environment)(&[]).into_iter();
        let path = environment.find(|(name, _)| name == "PATH");
        Repository::of(&self.case.files, turn, path.map(|(_, path)| path))
    }

    /// Notes what is `amiss`, once.
    fn found(&mut self, amiss: Amiss) {
        if !self.amiss.contains(&amiss) {
            self.amiss.push(amiss);
        }
    }

    /// How the `first` answer differs from the one that the case wants.
    fn compare(&mut self, first: &Once) {
        let wanted = self.case.outcome;
        let (outcome, places) = match &first.judged {
            Judged::Not(why) => {
                self.found(Amiss::NoAnswer {
                    why: why.clone(),
                    errors: first.errors.clone(),
                });
                return;
            }
            Judged::As {
                outcome, places, ..
            } => (*outcome, places),
        };
        if outcome != wanted {
            let came = first.judged.clone();
            self.found(Amiss::Outcome { wanted, came });
        } else if outcome == Outcome::Violated
            && let Some(expected) = &self.case.findings
        {
            let differences = differences(expected, places);
            self.amiss.extend(differences);
        }
    }

    fn pass_over_unknown_keys(
        &mut self,
        work: &Repository,
        how: How<'_>,
        first: &Judged,
    ) -> io::Result<()> {
        let with_more = How {
            with_more: true,
            ..how
        };
        let with_more = self.call(work, with_more)?.judged;
        if !first.is_as(&with_more) {
            let first = first.clone();
            self.found(Amiss::UnknownKeys { first, with_more });
        }
        Ok(())
    }

    /// Stops a call halfway and makes it again. The commit is one that was not judged yet, so that nothing is
    /// kept of it.
    fn break_off(&mut self, how: How<'_>, first: &Once) -> io::Result<()> {
        let work = self.work(1)?;
        let (stop, has_ended) = (AtomicBool::new(false), AtomicBool::new(false));
        let of_the_person = self.stand.stop;
        let halfway = Instant::now() + first.took / 2;
        thread::scope(|scope| {
            scope.spawn(|| {
                let goes_on = || {
                    Instant::now() < halfway
                        && !has_ended.load(Ordering::Relaxed)
                        && !of_the_person.load(Ordering::Relaxed)
                };
                while goes_on() {
                    thread::sleep(POLL);
                }
                stop.store(true, Ordering::Relaxed);
            });
            let broken_off = self.call(&work, How { stop: &stop, ..how });
            has_ended.store(true, Ordering::Relaxed);
            broken_off.map(drop)
        })?;
        let after = self.call(&work, how)?.judged;
        if !first.judged.is_as(&after) {
            let first = first.judged.clone();
            self.found(Amiss::AfterBreakOff { first, after });
        }
        Ok(())
    }

    /// Calls it while nobody listens where its services are, and while they say nothing.
    fn go_without_services(&mut self) -> io::Result<()> {
        let refused = self.with(|_| nobody().map(Some))?;
        self.go_without(2, &refused, false)?;
        let silent = self.case.services.iter();
        let silent = silent.map(|_| Service::begin(Conduct::Silent));
        let silent: Vec<Service> = silent.collect::<io::Result<_>>()?;
        let variables = self.with(|at| Ok(silent.get(at).map(|one| one.address().into())))?;
        self.go_without(3, &variables, true)
    }

    fn go_without(
        &mut self,
        turn: u64,
        variables: &[(String, String)],
        was_silent: bool,
    ) -> io::Result<()> {
        let work = self.work(turn)?;
        let how = How {
            variables,
            with_more: false,
            stop: self.stand.stop,
        };
        if self.call(&work, how)?.judged.has_passed() {
            self.found(Amiss::PassedWithoutService { was_silent });
        }
        Ok(())
    }

    /// Makes one call, and notes what it leaves behind.
    fn call(&mut self, work: &Repository, how: How<'_>) -> io::Result<Once> {
        let place = work.beside()?;
        // A module is let into the folder of the list, and has nothing to look for among the other files.
        let files = place.path().join("files");
        DirBuilder::new().mode(0o700).create(&files)?;
        let files = files.join("names");
        fs::write(&files, work.names())?;
        let [request, answer, errors] =
            ["request", "answer", "errors"].map(|name| place.path().join(name));
        for file in [&request, &answer] {
            private(file)?;
        }
        let heard = Errors::at(&errors)?;

        let asked = CheckRequest {
            protocol: self.installed.protocol(),
            check: self.installed.id().as_str().into(),
            tree: as_text(work.tree())?.into(),
            commit: work.commit().into(),
            files: as_text(&files)?.into(),
            settings: Cow::Borrowed(&self.case.settings),
            seconds_left: self.case.seconds_left,
            context: Cow::Borrowed(self.stand.context),
        };
        let environment = (self.stand.environment)(how.variables);
        let barred = Barred::of([work.tree().to_owned()])?;
        let call = Call {
            environment: &environment,
            barred: &barred,
            request: &request,
            passes: false,
            answer: &answer,
            errors: &errors,
            time: Duration::from_secs(self.case.seconds_left),
            grace: self.stand.grace,
            stop: how.stop,
        };

        let has_ended = AtomicBool::new(false);
        let begun = Instant::now();
        let (called, took, heard) = thread::scope(|scope| {
            let hears = scope.spawn(|| heard.hear(&has_ended));
            let called = if how.with_more {
                self.installed.ask(ID, &WithMore::of(&asked), call)
            } else {
                self.installed.ask(ID, &asked, call)
            };
            let took = begun.elapsed();
            has_ended.store(true, Ordering::Relaxed);
            (called, took, hears.join())
        });
        let heard = heard.map_err(|_| io::Error::other("what it printed was not heard"))??;
        if heard.is_open {
            let was_stopped = matches!(called, Called::Stopped | Called::OutOfTime);
            self.found(Amiss::LeftRunning { was_stopped });
        }
        if !work.is_unchanged() {
            self.found(Amiss::WorkChanged);
        }
        Ok(Once {
            judged: Judged::of(&called),
            errors: heard.errors,
            took,
        })
    }
}

/// How the places that were `found` differ from the `expected` ones. One that names its line is looked for
/// first, as one that names none is content with any.
fn differences(expected: &[Expected], found: &[Expected]) -> Vec<Amiss> {
    let mut left = found.to_vec();
    let (exact, loose): (Vec<_>, Vec<_>) = expected.iter().partition(|one| one.line.is_some());
    let mut amiss = Vec::new();
    for wanted in exact.into_iter().chain(loose) {
        let is_it = |one: &Expected| {
            one.file == wanted.file
                && one.rule == wanted.rule
                && (wanted.line.is_none() || one.line == wanted.line)
        };
        if let Some(at) = left.iter().position(is_it) {
            left.remove(at);
        } else {
            amiss.push(Amiss::NotFound(wanted.clone()));
        }
    }
    amiss.extend(left.into_iter().map(Amiss::FoundBeside));
    amiss
}

fn private(file: &Path) -> io::Result<File> {
    File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file)
}

fn as_text(path: &Path) -> io::Result<&str> {
    path.to_str().ok_or_else(|| {
        io::Error::other("the folder for temporary files has a path that is not UTF-8")
    })
}

/// A request with keys that no protocol knows, among its own and in what it tells beside them.
#[derive(Serialize)]
struct WithMore<'a> {
    #[serde(flatten)]
    request: CheckRequest<'a>,
    not_known_yet: NotKnown,
}

#[derive(Serialize)]
struct NotKnown {
    is_new: bool,
    names: [&'static str; 2],
}

impl<'a> WithMore<'a> {
    fn of(request: &CheckRequest<'a>) -> Self {
        let mut context = request.context.clone().into_owned();
        context.insert("not_known_yet".to_owned(), "new".to_owned());
        Self {
            request: CheckRequest {
                context: Cow::Owned(context),
                ..request.clone()
            },
            not_known_yet: NotKnown {
                is_new: true,
                names: ["one", "two"],
            },
        }
    }
}

impl Asking for WithMore<'_> {
    const OPERATION: Operation = CheckRequest::OPERATION;
    type Answer = CheckAnswer;

    fn reads(&self) -> Vec<&Path> {
        self.request.reads()
    }

    fn read(id: &str, printed: &[u8]) -> Result<CheckAnswer, AnswerError> {
        CheckRequest::read(id, printed)
    }
}
