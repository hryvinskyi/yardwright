//! The programs a run works with: the ones its settings name, else installed ones, with a reviewer
//! other than the implementer whenever another is installed, so the work is read with other eyes.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use thiserror::Error;

use yw_run::{AgentIsolation, AgentProgram};
use yw_supervise::capture;

use crate::environment::Environment;

/// How long a program is given to say which version it is.
const VERSION_TIME: Duration = Duration::from_secs(10);

/// The implementer and the reviewer of a run.
pub struct Programs<'a> {
    /// The program that does the work.
    pub implementer: &'a dyn AgentProgram,
    /// The program that reviews it.
    pub reviewer: &'a dyn AgentProgram,
    /// The checked profiles of programs that need an isolated environment, by command.
    pub isolations: BTreeMap<&'static str, AgentIsolation>,
}

/// Why a run has no program to work with.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProgramError {
    /// The settings name a program yw does not run.
    #[error("the settings in run.toml name the program {name}; yw runs {known} unattended")]
    Unknown {
        /// The name.
        name: String,
        /// The names yw knows.
        known: String,
    },
    /// The settings name a program yw knows and does not run unattended yet.
    #[error(
        "the settings in run.toml name the program {name}, which yw does not run unattended yet: \
         {why}"
    )]
    Refused {
        /// The name.
        name: String,
        /// Why not.
        why: String,
    },
    /// The settings name a program that is not installed.
    #[error("the settings in run.toml name the program {name}, and no {command} is on the PATH")]
    NotInstalled {
        /// The name.
        name: String,
        /// The command it is started by.
        command: String,
    },
    /// None is named, and none is installed.
    #[error("none of the programs yw runs unattended is installed: {known}")]
    NoneInstalled {
        /// The names yw knows.
        known: String,
    },
}

/// What the installed `program` says of its version with the variables of `environment`, or with
/// those of its `isolation` where it has one; none when it says nothing.
pub fn version_of(
    program: &dyn AgentProgram,
    isolation: Option<&AgentIsolation>,
    environment: &Environment<'_>,
) -> Option<String> {
    let mut command;
    if let Some(isolated) = isolation {
        command = Command::new(&isolated.program);
        command
            .env_clear()
            .envs(isolated.environment.iter().cloned());
    } else {
        command = Command::new(program.command());
        command
            .env_clear()
            .envs(environment.of_program(program.variables()));
    }
    command.arg("--version");
    let deadline = Instant::now() + VERSION_TIME;
    let output = capture(command, None, deadline, &AtomicBool::new(false)).ok()?;
    let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !said.is_empty()).then_some(said)
}

/// The programs of a run, among `known` by their names: `implementer` and `reviewer` where named,
/// else the first installed one to implement and the first other installed one to review, or the
/// implementer again when no other is. A program `refused` names, with why, is never chosen.
/// A named refusal takes precedence over installation checks in either role.
///
/// # Errors
/// [`ProgramError`].
pub fn choose<'a>(
    known: &[(&str, &'a dyn AgentProgram)],
    refused: &[(&str, &str)],
    implementer: Option<&str>,
    reviewer: Option<&str>,
    installed: &dyn Fn(&str) -> bool,
) -> Result<Programs<'a>, ProgramError> {
    choose_explicit(known, &[], refused, implementer, reviewer, installed)
}

/// Selects from the automatic registry and from a registry available only by explicitly naming
/// a program in a role.
///
/// # Errors
/// [`ProgramError`].
pub fn choose_explicit<'a>(
    known: &[(&str, &'a dyn AgentProgram)],
    explicit: &[(&str, &'a dyn AgentProgram)],
    refused: &[(&str, &str)],
    implementer: Option<&str>,
    reviewer: Option<&str>,
    installed: &dyn Fn(&str) -> bool,
) -> Result<Programs<'a>, ProgramError> {
    for name in implementer.into_iter().chain(reviewer) {
        if let Some((_, why)) = refused.iter().find(|(refused, _)| *refused == name) {
            return Err(ProgramError::Refused {
                name: name.to_owned(),
                why: (*why).to_owned(),
            });
        }
    }
    let names = || {
        known
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let named = |name: &str| {
        let program = known
            .iter()
            .chain(explicit)
            .find(|(known, _)| *known == name)
            .map(|(_, program)| *program)
            .ok_or_else(|| ProgramError::Unknown {
                name: name.to_owned(),
                known: names(),
            })?;
        if !installed(program.command()) {
            return Err(ProgramError::NotInstalled {
                name: name.to_owned(),
                command: program.command().to_owned(),
            });
        }
        Ok(program)
    };
    let present = || {
        known
            .iter()
            .map(|(_, program)| *program)
            .filter(|program| installed(program.command()))
    };
    let implementer = match implementer {
        Some(name) => named(name)?,
        None => unnamed(present(), |_| false)
            .ok_or_else(|| ProgramError::NoneInstalled { known: names() })?,
    };
    let reviewer = match reviewer {
        Some(name) => named(name)?,
        None => unnamed(present(), |program| {
            program.command() == implementer.command()
        })
        .ok_or_else(|| ProgramError::NoneInstalled { known: names() })?,
    };
    Ok(Programs {
        implementer,
        reviewer,
        isolations: BTreeMap::new(),
    })
}

/// The program of a role that names none: the first of those `installed` that is not `taken` by the
/// implementer, or the first again where it is the only one. Nothing is taken when the implementer
/// itself is looked for.
pub(crate) fn unnamed<P>(
    mut installed: impl Iterator<Item = P> + Clone,
    taken: impl Fn(&P) -> bool,
) -> Option<P> {
    let other = installed.clone().find(|program| !taken(program));
    other.or_else(|| installed.next())
}

/// The program `command` in the first of the `directories` that has it: a file that can be started.
pub fn program_in(
    directories: impl IntoIterator<Item = PathBuf>,
    command: &str,
) -> Option<PathBuf> {
    let mut files = directories
        .into_iter()
        .map(|directory| directory.join(command));
    files.find(|file| {
        fs::metadata(file)
            .is_ok_and(|entry| entry.is_file() && entry.permissions().mode() & 0o111 != 0)
    })
}

#[cfg(test)]
mod tests {
    use std::fs::Permissions;

    use yw_run::{AgentKind, Answer, Exit, Invocation, Order, Said};

    use super::*;

    struct Named(&'static str);

    impl AgentKind for Named {
        fn name(&self) -> &'static str {
            self.0
        }

        fn command(&self) -> &'static str {
            self.0
        }
    }

    impl AgentProgram for Named {
        fn variables(&self) -> &'static [&'static str] {
            &[]
        }

        fn invocation(&self, order: &Order<'_>, _options: &[&'static str]) -> Invocation {
            Invocation {
                program: self.0.to_owned(),
                arguments: Vec::new(),
                input: order.prompt.to_owned(),
            }
        }

        fn read(&self, _order: &Order<'_>, _exit: &Exit) -> Answer {
            Answer {
                session: None,
                cost: None,
                tokens: None,
                context: None,
                shortened: 0,
                said: Said::Done(yw_run::Report::default()),
            }
        }

        fn without_hooks(&self) -> &'static str {
            ""
        }
    }

    const KNOWN: [(&str, &dyn AgentProgram); 2] =
        [("first", &Named("one")), ("second", &Named("two"))];

    const REFUSED: [(&str, &str); 1] = [("third", "it asks nobody")];

    /// The commands of the programs chosen, with `commands` installed.
    fn chosen(
        implementer: Option<&str>,
        reviewer: Option<&str>,
        commands: &[&str],
    ) -> Result<(&'static str, &'static str), ProgramError> {
        choose(&KNOWN, &REFUSED, implementer, reviewer, &|command| {
            commands.contains(&command)
        })
        .map(|programs| (programs.implementer.command(), programs.reviewer.command()))
    }

    #[test]
    fn the_reviewer_is_another_program_whenever_another_is_installed() {
        assert_eq!(chosen(None, None, &["one", "two"]), Ok(("one", "two")));
        assert_eq!(
            chosen(Some("second"), None, &["one", "two"]),
            Ok(("two", "one"))
        );
        assert_eq!(chosen(None, None, &["two"]), Ok(("two", "two")));
    }

    #[test]
    fn a_named_program_is_taken_as_named() {
        assert_eq!(
            chosen(Some("first"), Some("first"), &["one", "two"]),
            Ok(("one", "one"))
        );
        assert_eq!(
            chosen(Some("first"), Some("second"), &["one"]),
            Err(ProgramError::NotInstalled {
                name: "second".to_owned(),
                command: "two".to_owned()
            })
        );
        assert_eq!(
            chosen(Some("fourth"), None, &["one"]),
            Err(ProgramError::Unknown {
                name: "fourth".to_owned(),
                known: "first, second".to_owned()
            })
        );
        assert_eq!(
            chosen(Some("first"), Some("third"), &["one"]),
            Err(ProgramError::Refused {
                name: "third".to_owned(),
                why: "it asks nobody".to_owned()
            })
        );
        assert_eq!(
            chosen(None, None, &[]),
            Err(ProgramError::NoneInstalled {
                known: "first, second".to_owned()
            })
        );
    }

    #[test]
    fn a_program_is_the_first_file_of_its_name_that_can_be_started() {
        let [closed, holding, later] = [0o644, 0o755, 0o755].map(|mode| {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("one");
            fs::write(&file, "").unwrap();
            fs::set_permissions(file, Permissions::from_mode(mode)).unwrap();
            folder
        });
        let directories = || [&closed, &holding, &later].map(|folder| folder.path().to_owned());
        assert_eq!(
            program_in(directories(), "one"),
            Some(holding.path().join("one"))
        );
        assert_eq!(program_in(directories(), "two"), None);
    }
}
