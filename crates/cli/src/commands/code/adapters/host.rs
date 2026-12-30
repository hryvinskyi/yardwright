//! The programs of a machine for the graph of a checkout: which may be started, and how.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use yw_code_graph::ports::{About, AdapterFault, AdapterHost, Program, RunningAdapter};
use yw_code_model::adapter::Operation;
use yw_code_model::digest::Digest;
use yw_code_model::names::Language;
use yw_code_model::snapshot::{Layer, Revision};

use super::allow::Place;
use super::contract::Contract;
use super::file;
use super::group::Groups;
use super::process::{Framing, Process};
use super::server::Server;
use super::settings;
use super::settings::{Entry, Kind};
use crate::cli::AllowAdapter;

/// What is said where processes cannot be ended with everything that they started.
pub(super) const NOT_HERE: &str = "yw starts no programs outside on this system";

/// The variables that every program gets.
const PASSED_ON: [&str; 2] = ["PATH", "HOME"];

/// The programs that the settings of a machine allow, each started as a process.
pub(super) struct ProcessHost {
    entries: Vec<Entry>,
    programs: Vec<Program>,
    env: HashMap<String, String>,
    groups: Arc<Groups>,
}

/// How a program is started, and what it is wanted for.
pub(super) struct Launch<'a> {
    pub(super) file: &'a Path,
    pub(super) digest: Digest,
    /// The directory that it is started in.
    pub(super) directory: &'a Path,
    pub(super) arguments: &'a [String],
    pub(super) kind: Kind,
    pub(super) timeout: Duration,
    pub(super) start: Duration,
    pub(super) environment: &'a [String],
    pub(super) initialization: Option<&'a toml::Table>,
    pub(super) languages: Vec<Language>,
    /// What it will be asked for. Nothing, when it is only to say what it can do.
    pub(super) granted: Vec<Operation>,
}

/// What a program says of itself.
pub(super) struct Hello {
    pub(super) version: String,
    pub(super) operations: Vec<Operation>,
    /// None when it does not speak of languages.
    pub(super) languages: Option<Vec<Language>>,
}

impl ProcessHost {
    pub(super) fn new(
        entries: Vec<Entry>,
        env: HashMap<String, String>,
        groups: Arc<Groups>,
    ) -> Self {
        Self {
            programs: entries.iter().map(Entry::as_program).collect(),
            entries,
            env,
            groups,
        }
    }
}

/// Whether a program can be started as its entry says; if not, why, and what to do.
pub(super) fn can_start(entry: &Entry) -> Result<(), String> {
    if cfg!(not(unix)) {
        return Err(NOT_HERE.to_owned());
    }
    match (entry.kind, entry.trust_checkout) {
        (Kind::LanguageServer, false) => {
            return Err(
                "a language server runs code of the checkout, and its entry does not say trust_checkout = true"
                    .to_owned(),
            );
        }
        (Kind::LanguageServer, true) | (Kind::Facts, _) => {}
    }
    let digest = file::digest(&entry.file)?;
    if digest == entry.digest {
        return Ok(());
    }
    Err(format!(
        "{} is another file than the one that was allowed: look at it and run yw code adapters allow {}",
        entry.file.display(),
        entry.id()
    ))
}

impl AdapterHost for ProcessHost {
    fn programs(&self) -> &[Program] {
        &self.programs
    }

    fn start(
        &self,
        program: &Program,
        about: &About<'_>,
    ) -> Result<Box<dyn RunningAdapter>, AdapterFault> {
        let id = program.program.id();
        let entry = self.entries.iter().find(|entry| entry.id() == id);
        let entry = entry.ok_or_else(|| AdapterFault::missing("no entry allows it"))?;
        can_start(entry).map_err(AdapterFault::missing)?;
        self.start_as(entry, program, about)
    }
}

impl ProcessHost {
    fn start_as(
        &self,
        entry: &Entry,
        program: &Program,
        about: &About<'_>,
    ) -> Result<Box<dyn RunningAdapter>, AdapterFault> {
        let launch = Launch {
            file: &entry.file,
            digest: entry.digest,
            directory: directory(&entry.file, entry.trust_checkout, about.root),
            arguments: &entry.arguments,
            kind: entry.kind,
            timeout: entry.timeout,
            start: entry.start,
            environment: &entry.environment,
            initialization: entry.initialization.as_ref(),
            languages: program.languages.iter().cloned().collect(),
            granted: program.operations.iter().copied().collect(),
        };
        let (adapter, hello) = begin(&launch, about, &self.env, &self.groups)?;
        let (id, allowed) = (entry.id(), program.program.version());
        if hello.version != allowed {
            return Err(AdapterFault::broken(format!(
                "it says that it is version {}, and version {allowed} was allowed: run yw code adapters allow {id}",
                hello.version
            )));
        }
        let unfit = hello.unfit(&launch.languages, &launch.granted);
        unfit.map_or(Ok(adapter), |why| Err(AdapterFault::broken(why)))
    }
}

impl Hello {
    /// What of the wanted things the program does not do.
    pub(super) fn unfit(&self, languages: &[Language], operations: &[Operation]) -> Option<String> {
        let operation = operations
            .iter()
            .find(|one| !self.operations.contains(one))
            .map(|one| format!("it does not give {one}"));
        let known = self.languages.as_ref();
        let language = languages
            .iter()
            .find(|one| known.is_some_and(|known| !known.contains(one)))
            .map(|one| format!("it does not know {one}"));
        operation.or(language)
    }
}

/// Where a program is started: in the checkout only when it is trusted, for a relative argument, and the
/// settings that an interpreter looks for around itself, would be files of the branch. Otherwise beside
/// its own file.
fn directory<'a>(file: &'a Path, trust_checkout: bool, root: &'a Path) -> &'a Path {
    match file.parent() {
        Some(own) if !trust_checkout => own,
        Some(_) | None => root,
    }
}

/// Starts a program and lets it say what it is.
pub(super) fn begin(
    launch: &Launch<'_>,
    about: &About<'_>,
    env: &HashMap<String, String>,
    groups: &Arc<Groups>,
) -> Result<(Box<dyn RunningAdapter>, Hello), AdapterFault> {
    let names = PASSED_ON
        .into_iter()
        .chain(launch.environment.iter().map(String::as_str));
    let environment: Vec<_> = names
        .filter_map(|name| Some((name.to_owned(), env.get(name)?.clone())))
        .collect();
    let framing = match launch.kind {
        Kind::Facts => Framing::Lines,
        Kind::LanguageServer => Framing::Headers,
    };
    let process = Process::start(
        launch.file,
        launch.arguments,
        &environment,
        launch.directory,
        framing,
        groups,
    )?;
    Ok(match launch.kind {
        Kind::Facts => {
            let (contract, hello) = Contract::greet(process, launch, about)?;
            (Box::new(contract), hello)
        }
        Kind::LanguageServer => {
            let (server, hello) = Server::greet(process, launch, about)?;
            (Box::new(server), hello)
        }
    })
}

/// Lets a program say what it is, for a person who allows it. It is asked for nothing, and only the file
/// with this `digest` is started.
pub(super) fn greet(
    wanted: &AllowAdapter,
    before: Option<&Entry>,
    program: &Path,
    digest: Digest,
    kind: Kind,
    place: &Place<'_>,
) -> Result<Hello, AdapterFault> {
    let chosen = |now: &'_ Vec<String>, held: Option<&Vec<String>>| {
        if now.is_empty() {
            held.cloned().unwrap_or_default()
        } else {
            now.clone()
        }
    };
    let arguments = chosen(&wanted.arguments, before.map(|entry| &entry.arguments));
    let environment = chosen(&wanted.environment, before.map(|entry| &entry.environment));
    if let Some(name) = environment.iter().find(|name| !settings::may_pass(name)) {
        return Err(AdapterFault::missing(format!(
            "environment cannot pass {name}"
        )));
    }
    // A language server that sees a checkout may run its code at once, and nobody trusted this one yet.
    let empty = match kind {
        Kind::Facts => None,
        Kind::LanguageServer => Some(tempfile::tempdir().map_err(no_directory)?),
    };
    let root = match &empty {
        None => place.root.to_owned(),
        // The server names the files by their real paths.
        Some(empty) => empty.path().canonicalize().map_err(no_directory)?,
    };
    let trust_checkout = wanted.trust_checkout || before.is_some_and(|entry| entry.trust_checkout);
    let launch = Launch {
        file: program,
        digest,
        directory: match kind {
            Kind::Facts => directory(program, trust_checkout, &root),
            Kind::LanguageServer => &root,
        },
        arguments: &arguments,
        kind,
        timeout: before.map_or(settings::TIMEOUT, |entry| entry.timeout),
        start: before.map_or(settings::START, |entry| entry.start),
        environment: &environment,
        initialization: before.and_then(|entry| entry.initialization.as_ref()),
        languages: Vec::new(),
        granted: Vec::new(),
    };
    let about = About {
        root: &root,
        revision: &no_commit()?,
        layer: Layer::Working,
    };
    // The person took their time, and said yes to the file that they were shown.
    if file::digest(program).map_err(AdapterFault::missing)? != digest {
        return Err(AdapterFault::missing(format!(
            "{} is another file by now than the one that was shown: look at it and allow it again",
            program.display()
        )));
    }
    let (adapter, hello) = begin(&launch, &about, place.env, place.groups)?;
    // It ends before its directory does.
    drop(adapter);
    Ok(hello)
}

fn no_directory(error: std::io::Error) -> AdapterFault {
    AdapterFault::missing(format!("no empty directory can be made for it: {error}"))
}

/// What Git writes where there is no commit.
fn no_commit() -> Result<Revision, AdapterFault> {
    Revision::parse(&"0".repeat(40)).map_err(|error| AdapterFault::missing(error.to_string()))
}

#[cfg(test)]
#[cfg(unix)]
#[path = "host_tests.rs"]
mod tests;
