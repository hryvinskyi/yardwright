//! A program or a module that is plugged in, as it lies on the machine, and a check that is built in.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use thiserror::Error;
use yw_extension::{
    ExtensionId, ExtensionVersion, Manifest, ManifestError, Operation, Protocol, Runs,
    SettingsSchema,
};

use crate::finder::BuiltIn;
use crate::hosted::{Host, Hosted, HostedModule, LONGEST_MODULE};
use crate::outside::{Barred, FileRefused, OutsideFile};
use crate::pin::{MadeOf, Pin};

/// The longest manifest that is read, in bytes.
const LONGEST: usize = 64 * 1024;

/// How long after its time a host waits before it ends itself. Whoever called it ends it first.
const LEFT_ALONE: Duration = Duration::from_secs(5);

/// One that can be called. What a manifest names lies outside the folders where the work is done, and so
/// does the manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    id: ExtensionId,
    version: ExtensionVersion,
    protocol: Protocol,
    operations: BTreeSet<String>,
    variables: BTreeSet<String>,
    settings: SettingsSchema,
    starts: Starts,
}

/// What is started for a call.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Starts {
    Program {
        manifest: OutsideFile,
        program: OutsideFile,
        arguments: Vec<String>,
    },
    Module {
        manifest: OutsideFile,
        module: OutsideFile,
        arguments: Vec<String>,
        memory_mib: u32,
        now: Option<u64>,
        host: Host,
    },
    BuiltIn(Host),
}

/// Why something cannot be called.
#[derive(Debug, Error)]
pub enum NotInstalled {
    /// Its manifest is named by a path that another folder makes another one.
    #[error("the manifest has to be named by its full path")]
    NotAFullPath,
    /// Its manifest cannot be taken.
    #[error("the manifest cannot be used: {0}")]
    Manifest(#[source] FileRefused),
    /// Its manifest is longer than one is.
    #[error("the manifest is longer than {} KiB", LONGEST / 1024)]
    TooLong,
    /// Its manifest is not UTF-8.
    #[error("the manifest is not UTF-8")]
    NotText,
    /// Its manifest does not say what one says.
    #[error("the manifest cannot be used: {0}")]
    Said(#[from] ManifestError),
    /// Its identifier is kept for something else.
    #[error("its id begins with '{0}', and only what is built in has such an id")]
    OwnId(&'static str),
    /// The program cannot be taken.
    #[error("the program cannot be used: {0}")]
    Program(#[source] FileRefused),
    /// The program is a link. It would be started as the file that the link leads to, by the name and in the
    /// place of that one.
    #[error(
        "the program is a link; have 'program' name a file that is none, such as a script that starts \
         what the link leads to"
    )]
    Linked,
    /// The module cannot be taken.
    #[error("the module cannot be used: {0}")]
    Module(#[source] FileRefused),
    /// The module is longer than one that is run.
    #[error("the module is longer than {} MiB", LONGEST_MODULE / 1024 / 1024)]
    ModuleTooLong,
    /// The module is a link.
    #[error("the module is a link; have 'module' name the file that the link leads to")]
    ModuleLinked,
    /// It is not started as a program is, and what would run it is not known.
    #[error("only another program can run it, and none that does is known here")]
    NoHost,
    /// What would run it cannot be taken.
    #[error("what runs it cannot be used: {0}")]
    Host(#[source] FileRefused),
    /// Its identifier is one of those that are built in, and it is not.
    #[error("no such check is built in; there are: {}", .0.join(", "))]
    NotBuiltIn(Vec<String>),
    /// It does not do what is asked of it.
    #[error("it does not do a '{0}': its manifest names what it does under operations")]
    DoesNot(Operation),
    /// It is spoken to in another way.
    #[error(
        "it understands the protocols {}, and only {} is spoken here",
        listed(understood),
        listed(&Protocol::SPOKEN.map(Protocol::number))
    )]
    OtherProtocol {
        /// What it understands.
        understood: Vec<u32>,
    },
}

fn listed(numbers: &[u32]) -> String {
    let numbers: Vec<String> = numbers.iter().map(u32::to_string).collect();
    numbers.join(", ")
}

impl Installed {
    /// The program or the module of the manifest at `path`, which does each of the `operations`, when both
    /// files lie outside the `barred` folders. It is not started. A module needs a `host` that runs it.
    ///
    /// # Errors
    /// [`NotInstalled`] with what is in the way. When it lacks several operations, the first of them is named.
    pub(crate) fn found(
        path: &Path,
        operations: &[Operation],
        barred: &Barred,
        host: Option<&Host>,
    ) -> Result<Self, NotInstalled> {
        if !path.is_absolute() {
            return Err(NotInstalled::NotAFullPath);
        }
        let (file, text) =
            OutsideFile::with_text(path, barred, LONGEST).map_err(NotInstalled::Manifest)?;
        if text.len() > LONGEST {
            return Err(NotInstalled::TooLong);
        }
        let text = String::from_utf8(text).map_err(|_| NotInstalled::NotText)?;
        let manifest = Manifest::parse(&text)?;
        let mut operations = operations.iter().copied();
        if let Some(lacking) = operations.find(|operation| !manifest.does(*operation)) {
            return Err(NotInstalled::DoesNot(lacking));
        }
        let other = || NotInstalled::OtherProtocol {
            understood: manifest.protocols().iter().copied().collect(),
        };
        let protocol = manifest.protocol().ok_or_else(other)?;
        let arguments = manifest.arguments().to_vec();
        let starts = match manifest.runs() {
            Runs::Program(name) => Starts::Program {
                program: program_at(&file.folder().join(name), barred)?,
                manifest: file,
                arguments,
            },
            Runs::Module {
                file: name,
                memory_mib,
            } => Starts::Module {
                module: module_at(&file.folder().join(name), barred)?,
                manifest: file,
                arguments,
                memory_mib: *memory_mib,
                now: None,
                host: host_outside(host, barred)?,
            },
        };
        Ok(Self {
            id: manifest.id().clone(),
            version: manifest.version().clone(),
            protocol,
            operations: manifest.operations().clone(),
            variables: manifest.variables().clone(),
            settings: manifest.settings().clone(),
            starts,
        })
    }

    /// The `check` that the `host` has in it, when that lies outside the `barred` folders.
    ///
    /// # Errors
    /// [`NotInstalled`] when there is no host, or it lies inside.
    pub(crate) fn built_in(
        check: &BuiltIn,
        host: Option<&Host>,
        barred: &Barred,
    ) -> Result<Self, NotInstalled> {
        let [.., newest] = Protocol::SPOKEN;
        Ok(Self {
            id: check.id.clone(),
            version: check.version.clone(),
            protocol: newest,
            operations: [Operation::Check.name().to_owned()].into(),
            variables: BTreeSet::new(),
            settings: check.settings.clone(),
            starts: Starts::BuiltIn(host_outside(host, barred)?),
        })
    }

    /// What it is.
    pub const fn id(&self) -> &ExtensionId {
        &self.id
    }

    /// Its version.
    pub const fn version(&self) -> &ExtensionVersion {
        &self.version
    }

    /// The names of all that it can do. One that is not asked for here can be among them.
    pub const fn operations(&self) -> &BTreeSet<String> {
        &self.operations
    }

    /// The memory that it may have, in MiB; none when nothing holds it to one.
    pub const fn memory_mib(&self) -> Option<u32> {
        match &self.starts {
            Starts::Module { memory_mib, .. } => Some(*memory_mib),
            Starts::Program { .. } | Starts::BuiltIn(_) => None,
        }
    }

    /// Whether another program runs it.
    pub(crate) const fn has_host(&self) -> bool {
        match &self.starts {
            Starts::Module { .. } | Starts::BuiltIn(_) => true,
            Starts::Program { .. } => false,
        }
    }

    /// The same with a calendar that stands still at this second since the beginning of 1970; none when it is
    /// no module, as nothing else can be held to a calendar.
    pub fn with_calendar_at(&self, second: u64) -> Option<Self> {
        let mut same = self.clone();
        match &mut same.starts {
            Starts::Module { now, .. } => *now = Some(second),
            Starts::Program { .. } | Starts::BuiltIn(_) => return None,
        }
        Some(same)
    }

    /// The names of the variables that it asks for.
    pub const fn variables(&self) -> &BTreeSet<String> {
        &self.variables
    }

    /// The settings that it takes.
    pub const fn settings(&self) -> &SettingsSchema {
        &self.settings
    }

    /// The version of the calls to speak to it by.
    pub const fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// What tells whether it is still this one.
    pub fn pin(&self) -> Pin {
        let sha256 = |file: &OutsideFile| file.sha256().to_owned();
        Pin {
            id: self.id.clone(),
            version: self.version.clone(),
            protocol: self.protocol.number(),
            made_of: match &self.starts {
                Starts::Program {
                    manifest, program, ..
                } => MadeOf::Program {
                    manifest: sha256(manifest),
                    program: sha256(program),
                },
                Starts::Module {
                    manifest, module, ..
                } => MadeOf::Module {
                    manifest: sha256(manifest),
                    module: sha256(module),
                },
                Starts::BuiltIn(_) => MadeOf::BuiltIn,
            },
        }
    }

    /// What starts it for a call that `reads` these folders and has so much `time`.
    pub(crate) fn command(&self, reads: &[&Path], time: Duration) -> io::Result<Command> {
        let seconds = time.saturating_add(LEFT_ALONE).as_secs();
        match &self.starts {
            Starts::Program {
                manifest,
                program,
                arguments,
            } => {
                let mut command = Command::new(program.path());
                command.args(arguments).current_dir(manifest.folder());
                Ok(command)
            }
            Starts::Module {
                manifest,
                module,
                arguments,
                memory_mib,
                now,
                host,
            } => {
                let hosted = Hosted::Module(HostedModule {
                    file: module.path().to_owned(),
                    sha256: module.sha256().to_owned(),
                    arguments: arguments.clone(),
                    reads: reads.iter().map(|&folder| folder.to_owned()).collect(),
                    variables: self.variables.iter().cloned().collect(),
                    memory_mib: *memory_mib,
                    now: *now,
                    seconds,
                });
                started_by(host, &hosted, manifest.folder())
            }
            Starts::BuiltIn(host) => {
                let hosted = Hosted::BuiltIn {
                    id: self.id.clone(),
                    version: self.version.clone(),
                    seconds,
                };
                started_by(host, &hosted, Path::new("/"))
            }
        }
    }
}

/// What starts the `host` in this `folder` for what is `hosted`.
fn started_by(host: &Host, hosted: &Hosted, folder: &Path) -> io::Result<Command> {
    let mut command = Command::new(&host.program);
    command
        .arg0(host.name)
        .args([host.command, &hosted.word()?])
        .current_dir(folder);
    Ok(command)
}

/// The `host`, which the work must not be able to change.
fn host_outside(host: Option<&Host>, barred: &Barred) -> Result<Host, NotInstalled> {
    let host = host.ok_or(NotInstalled::NoHost)?;
    let outside = barred.require_outside(&host.program);
    outside.map_err(NotInstalled::Host)?;
    Ok(host.clone())
}

fn program_at(path: &Path, barred: &Barred) -> Result<OutsideFile, NotInstalled> {
    let program = OutsideFile::program(path, barred).map_err(NotInstalled::Program)?;
    if is_link(path) {
        return Err(NotInstalled::Linked);
    }
    Ok(program)
}

fn module_at(path: &Path, barred: &Barred) -> Result<OutsideFile, NotInstalled> {
    let (file, module) =
        OutsideFile::with_text(path, barred, LONGEST_MODULE).map_err(NotInstalled::Module)?;
    if module.len() > LONGEST_MODULE {
        return Err(NotInstalled::ModuleTooLong);
    }
    if is_link(path) {
        return Err(NotInstalled::ModuleLinked);
    }
    Ok(file)
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|entry| entry.is_symlink())
}

#[cfg(test)]
#[path = "installed_tests.rs"]
mod tests;
