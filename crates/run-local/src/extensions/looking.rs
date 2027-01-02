//! An extension that says what a project consists of, as a person has it look at one.

use std::ffi::OsString;
use std::fs::DirBuilder;
use std::io::{BufWriter, Write as _};
use std::os::unix::fs::DirBuilderExt as _;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use yw_discovery::{Certainty, Source, Stage, Told, ToldCommand, ToldComponent};
use yw_extension::{
    CommandCertainty, CommandStage, DiscoverAnswer, DiscoverRequest, FoundCommand, FoundComponent,
};
use yw_extension_host::{Barred, Called, Installed};

use super::asked::{as_text, whole_seconds};
use super::by_hand::{NotCalled, OneCall, has_variables, passing_place};
use super::file_list::NAMES;
use crate::launch::private_record;
use crate::project_files::ProjectFiles;
use crate::trees::Trees;

/// A project that extensions are asked about.
#[derive(Debug)]
pub struct ProjectShown<'a> {
    files: &'a ProjectFiles,
    barred: Barred,
}

/// How a person has an extension look.
pub struct LookByHand<'a> {
    /// How long it may work.
    pub time: Duration,
    /// The variables of the terminal.
    pub terminal: &'a (dyn Fn(&str) -> Option<OsString> + Sync),
    /// Raised when the person stops it.
    pub stop: &'a AtomicBool,
}

/// What came of it.
#[derive(Debug)]
pub struct LookedAt {
    pub said: LookSaid,
    /// The beginning of what the extension printed beside its answer.
    pub errors: String,
}

/// What an extension said of a project.
#[derive(Debug)]
pub enum LookSaid {
    Told(Told),
    /// Nothing, and why.
    Nothing(String),
    /// The person stopped it.
    Stopped,
}

impl<'a> ProjectShown<'a> {
    /// The project with these `files`.
    ///
    /// # Errors
    /// [`NotCalled`] when the folders are not known that an extension must not lie in.
    pub fn new(files: &'a ProjectFiles) -> Result<Self, NotCalled> {
        let top = files.top();
        let barred = if files.is_repository() {
            Barred::of(Trees::new(top, top).places_of_work()?)?
        } else {
            Barred::of([top])?
        };
        Ok(Self { files, barred })
    }

    /// The folders where the work is done.
    pub const fn barred(&self) -> &Barred {
        &self.barred
    }

    /// Has `installed` look at it.
    pub fn ask(&self, installed: &Installed, by: &LookByHand<'_>) -> LookedAt {
        self.asked(installed, by).unwrap_or_else(|why| LookedAt {
            said: LookSaid::Nothing(why.to_string()),
            errors: String::new(),
        })
    }

    fn asked(&self, installed: &Installed, by: &LookByHand<'_>) -> Result<LookedAt, NotCalled> {
        has_variables(by.terminal, installed)?;
        let place = passing_place(&self.barred)?;
        let files = place.path().join("files");
        DirBuilder::new().mode(0o700).create(&files)?;
        let files = files.join(NAMES);
        self.write_names(&files)?;
        // An extension is told whole paths without links, as it is in a run.
        let tree = self.files.top().canonicalize()?;
        let request = DiscoverRequest {
            protocol: installed.protocol(),
            tree: as_text(&tree)?.into(),
            files: as_text(&files)?.into(),
            seconds_left: whole_seconds(by.time),
        };
        let call = OneCall {
            barred: &self.barred,
            folder: place.path(),
            terminal: by.terminal,
            time: by.time,
            stop: by.stop,
        };
        let (called, errors) = call.ask(installed, &request)?;
        let said = match called {
            Called::Answered(answer) => LookSaid::Told(told(installed.id().as_str(), answer)),
            Called::Failed(fault) => LookSaid::Nothing(fault.to_string()),
            Called::OutOfTime => {
                let seconds = by.time.as_secs();
                LookSaid::Nothing(format!("it did not answer within {seconds} seconds"))
            }
            Called::Stopped => LookSaid::Stopped,
        };
        Ok(LookedAt { said, errors })
    }

    fn write_names(&self, to: &Path) -> Result<(), NotCalled> {
        let mut names = BufWriter::new(private_record(to)?);
        for name in self.files.names() {
            names.write_all(name.as_bytes())?;
            names.write_all(&[0])?;
        }
        Ok(names.flush()?)
    }
}

fn told(by: &str, answer: DiscoverAnswer) -> Told {
    let DiscoverAnswer {
        components,
        commands,
        ..
    } = answer;
    Told {
        by: by.to_owned(),
        components: components.into_iter().map(component).collect(),
        commands: commands.into_iter().map(command).collect(),
    }
}

fn component(found: FoundComponent) -> ToldComponent {
    let FoundComponent {
        root,
        kind,
        name,
        file,
        packages,
        covers,
        ..
    } = found;
    ToldComponent {
        root,
        kind,
        name,
        file,
        packages: usize::try_from(packages).unwrap_or(usize::MAX),
        covers,
    }
}

fn command(found: FoundCommand) -> ToldCommand {
    let FoundCommand {
        stage,
        root,
        kind,
        name,
        commands,
        file,
        line,
        certainty,
        ..
    } = found;
    ToldCommand {
        stage: match stage {
            CommandStage::Prepare => Stage::Prepare,
            CommandStage::Check => Stage::Check,
        },
        root,
        kind,
        name,
        commands,
        said_by: Source {
            file,
            line: line.and_then(|line| usize::try_from(line).ok()),
        },
        certainty: match certainty {
            CommandCertainty::Named => Certainty::Named,
            CommandCertainty::Usual => Certainty::Usual,
        },
    }
}
