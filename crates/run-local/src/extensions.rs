//! The programs that are plugged in to judge the work of a run: whether they can do that on this machine,
//! and whether they are still the ones that were found.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;
use yw_extension::{ExtensionId, Operation, SettingsRefused};
use yw_extension_host::{Barred, Installed, NotInstalled, Pin};

use crate::settings::{ExtensionCheck, ExtensionSource, ProjectCheck, RunSettings};
use crate::trees::{TreeError, Trees};

/// Those that the checks of a run name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extensions(BTreeMap<ExtensionId, Found>);

/// One of them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    manifest: PathBuf,
    pin: Pin,
    /// The names of the variables of the terminal that it gets.
    variables: Vec<String>,
}

/// One of them, ready to be called.
pub(crate) struct Ready<'e> {
    pub(crate) installed: Installed,
    /// The folders where the work is done.
    pub(crate) barred: Barred,
    /// The names of the variables of the terminal that it gets.
    pub(crate) variables: &'e [String],
}

/// Why a check cannot be made by the program that it names.
#[derive(Debug, Error)]
pub enum ExtensionRefused {
    /// The folders where the work is done are not known.
    #[error("the folders of the work could not be listed: {}", .0.diagnostic())]
    Trees(#[from] TreeError),
    /// One of those folders cannot be looked at.
    #[error("the folders of the work could not be looked at: {0}")]
    Folders(#[from] io::Error),
    /// One that run.extensions names cannot be used.
    #[error("the extension of {} cannot be used: {why}", manifest.display())]
    Unfit {
        /// Its manifest.
        manifest: PathBuf,
        /// What is in the way.
        #[source]
        why: NotInstalled,
    },
    /// Two manifests are of one program.
    #[error("run.extensions names two manifests of the extension '{0}'; keep one of them")]
    Twice(ExtensionId),
    /// A check names one that has no manifest.
    #[error(
        "the check '{check}' names the extension '{id}', and no manifest in run.extensions is of it"
    )]
    Unknown {
        /// The check.
        check: String,
        /// What it names.
        id: ExtensionId,
    },
    /// It does not take what a check sets it to.
    #[error("the extension '{id}' does not take the settings of the check '{check}': {why}")]
    Settings {
        /// The check.
        check: String,
        /// The program.
        id: ExtensionId,
        /// Why not.
        #[source]
        why: SettingsRefused,
    },
    /// It asks for a variable that the person does not give it.
    #[error(
        "the extension '{id}' asks for the variable {variable}; name it in variables of its table in \
         run.extensions to give it"
    )]
    NotGiven {
        /// The program.
        id: ExtensionId,
        /// The variable.
        variable: String,
    },
    /// The terminal has nothing to give.
    #[error(
        "the extension '{id}' gets the variable {variable}, and the terminal that yw was started in has \
         none or an empty one; export it there and start yw again"
    )]
    NotExported {
        /// The program.
        id: ExtensionId,
        /// The variable.
        variable: String,
    },
    /// It is another one than the run was started with.
    #[error(
        "the extension '{id}' is not the one any more that the run works with; put its version {version} \
         back as it was"
    )]
    Changed {
        /// The program.
        id: ExtensionId,
        /// The version that the run works with.
        version: String,
    },
}

impl ExtensionRefused {
    /// The reason as it may leave this machine: without paths, the names of variables, and what a file says.
    pub fn diagnostic(&self) -> Cow<'static, str> {
        match self {
            Self::Folders(_) => "the folders of the work could not be looked at".into(),
            Self::Unfit { .. } => "an extension that run.extensions names cannot be used".into(),
            Self::NotGiven { id, .. } | Self::NotExported { id, .. } => {
                format!("the extension '{id}' lacks a variable that it asks for").into()
            }
            Self::Trees(_)
            | Self::Twice(_)
            | Self::Unknown { .. }
            | Self::Settings { .. }
            | Self::Changed { .. } => self.to_string().into(),
        }
    }
}

impl Extensions {
    /// Those that the checks of `settings` name, for the work in `trees`. They get their variables of the
    /// `terminal`. None of them is started, and nothing is looked at when no check names one.
    ///
    /// # Errors
    /// [`ExtensionRefused`] with the first thing that is in the way.
    pub fn find(
        settings: &RunSettings,
        trees: &Trees,
        terminal: &dyn Fn(&str) -> Option<OsString>,
    ) -> Result<Self, ExtensionRefused> {
        let mut named = settings
            .checks
            .iter()
            .filter_map(ProjectCheck::extension)
            .peekable();
        if named.peek().is_none() {
            return Ok(Self::default());
        }
        let barred = Barred::of(trees.places_of_work()?)?;
        let mut installed = BTreeMap::new();
        for source in &settings.extensions {
            let one = find(&source.manifest, &barred)?;
            let id = one.manifest().id().clone();
            if installed.insert(id.clone(), (source, one)).is_some() {
                return Err(ExtensionRefused::Twice(id));
            }
        }
        let mut extensions = BTreeMap::new();
        for check in named {
            let id = &check.extension;
            let (source, one) = installed.get(id).ok_or_else(|| unknown(check))?;
            let accepted = one.manifest().settings().accept(&check.settings);
            accepted.map_err(|why| ExtensionRefused::Settings {
                check: check.name.clone(),
                id: id.clone(),
                why,
            })?;
            let found = Found {
                manifest: source.manifest.clone(),
                pin: one.pin(),
                variables: variables(source, one, terminal)?,
            };
            extensions.insert(id.clone(), found);
        }
        Ok(Self(extensions))
    }

    /// What tells whether they are still the same.
    pub fn pins(&self) -> Vec<Pin> {
        self.0.values().map(|found| found.pin.clone()).collect()
    }

    /// The one that this `check` names as it lies there now, to judge the work in `trees`.
    ///
    /// # Errors
    /// [`ExtensionRefused`] when it is not the same any more.
    pub(crate) fn ready(
        &self,
        check: &ExtensionCheck,
        trees: &Trees,
    ) -> Result<Ready<'_>, ExtensionRefused> {
        let id = &check.extension;
        let found = self.0.get(id).ok_or_else(|| unknown(check))?;
        let barred = Barred::of(trees.places_of_work()?)?;
        let installed = find(&found.manifest, &barred)?;
        if installed.pin() != found.pin {
            return Err(ExtensionRefused::Changed {
                id: id.clone(),
                version: found.pin.version.to_string(),
            });
        }
        Ok(Ready {
            installed,
            barred,
            variables: &found.variables,
        })
    }
}

fn unknown(check: &ExtensionCheck) -> ExtensionRefused {
    ExtensionRefused::Unknown {
        check: check.name.clone(),
        id: check.extension.clone(),
    }
}

/// The program of the `manifest`, outside the `barred` folders.
fn find(manifest: &Path, barred: &Barred) -> Result<Installed, ExtensionRefused> {
    Installed::find(manifest, Operation::Check, barred).map_err(|why| ExtensionRefused::Unfit {
        manifest: manifest.to_owned(),
        why,
    })
}

/// The names of the variables that `one` asks for, when its `source` gives it all of them and the
/// `terminal` has them.
fn variables(
    source: &ExtensionSource,
    one: &Installed,
    terminal: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Vec<String>, ExtensionRefused> {
    let asked = one.manifest().variables().iter();
    asked
        .map(|name| {
            let id = || one.manifest().id().clone();
            if !source.variables.iter().any(|given| given.as_str() == name) {
                return Err(ExtensionRefused::NotGiven {
                    id: id(),
                    variable: name.clone(),
                });
            }
            if terminal(name).is_none_or(|value| value.is_empty()) {
                return Err(ExtensionRefused::NotExported {
                    id: id(),
                    variable: name.clone(),
                });
            }
            Ok(name.clone())
        })
        .collect()
}
