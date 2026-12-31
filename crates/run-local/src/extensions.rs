//! The programs that are plugged in to judge the work of a run: whether they can do that on this machine,
//! and whether they are still the ones that were found.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;
use yw_domain::run::tools::VariableName;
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
    /// The person gives it a variable that it does not ask for.
    #[error(
        "the extension '{id}' does not ask for the variable {variable}, which run.extensions gives it; \
         name it in variables of its manifest too, or take it out of run.extensions"
    )]
    NotAsked {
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
    /// It is another one than the run was started with, or it cannot be used any more.
    #[error("{}{}", not_the_same(pin), in_brackets(why.as_deref()))]
    Changed {
        /// The one that the run works with.
        pin: Box<Pin>,
        /// Which manifest cannot be used, when one cannot.
        why: Option<Box<Self>>,
    },
}

impl ExtensionRefused {
    /// The reason as it may leave this machine: without paths, and without what the run settings and the
    /// manifests hold, but for the identifier and the version of a program that a run works with.
    pub fn diagnostic(&self) -> Cow<'static, str> {
        match self {
            Self::Folders(_) => "the folders of the work could not be looked at".into(),
            Self::Unfit { .. } => "an extension that run.extensions names cannot be used".into(),
            Self::Twice(_) => "run.extensions names two manifests of one extension".into(),
            Self::Unknown { .. } => {
                "a check names an extension, and no manifest in run.extensions is of it".into()
            }
            Self::Settings { .. } => {
                "an extension does not take the settings of the check that names it".into()
            }
            Self::NotGiven { .. } | Self::NotExported { .. } => {
                "an extension lacks a variable that it asks for".into()
            }
            Self::NotAsked { .. } => {
                "run.extensions gives an extension a variable that it does not ask for".into()
            }
            Self::Changed { pin, .. } => not_the_same(pin).into(),
            Self::Trees(_) => self.to_string().into(),
        }
    }
}

fn not_the_same(pin: &Pin) -> String {
    let Pin { id, version, .. } = pin;
    format!(
        "the extension '{id}' is not the one any more that the run works with; put its version {version} \
         back as it was"
    )
}

fn in_brackets(why: Option<&ExtensionRefused>) -> String {
    why.map(|why| format!(" ({why})")).unwrap_or_default()
}

impl Extensions {
    /// Those that the checks of `settings` name, for the work in `trees`. They get their variables of the
    /// `terminal`. None of them is started, and nothing is looked at when no check names one. A run that
    /// began already did so with the programs of these `pins`.
    ///
    /// # Errors
    /// [`ExtensionRefused`] with the first thing that is in the way. A program that is another one than its
    /// pin says comes before what that other one lacks, which is nothing that the run needs.
    pub fn find(
        settings: &RunSettings,
        trees: &Trees,
        pins: &[Pin],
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
        let mut unfit = None;
        for source in &settings.extensions {
            let one = match find(&source.manifest, &barred) {
                Ok(one) => one,
                Err(why) => {
                    unfit.get_or_insert(why);
                    continue;
                }
            };
            let id = one.manifest().id().clone();
            if installed.insert(id.clone(), (source, one)).is_some() {
                return Err(ExtensionRefused::Twice(id));
            }
        }
        let is_there = |pin: &Pin| {
            let now = installed.get(&pin.id);
            now.is_some_and(|(_, one)| one.pin() == *pin)
        };
        if let Some(pin) = pins.iter().find(|pin| !is_there(pin)) {
            return Err(changed(pin, unfit));
        }
        if let Some(why) = unfit {
            return Err(why);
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
        let installed =
            find(&found.manifest, &barred).map_err(|why| changed(&found.pin, Some(why)))?;
        if installed.pin() != found.pin {
            return Err(changed(&found.pin, None));
        }
        Ok(Ready {
            installed,
            barred,
            variables: &found.variables,
        })
    }
}

/// The program of this `pin` is not there any more as it was. `why` tells of a manifest that cannot be used.
fn changed(pin: &Pin, why: Option<ExtensionRefused>) -> ExtensionRefused {
    ExtensionRefused::Changed {
        pin: Box::new(pin.clone()),
        why: why.map(Box::new),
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
    Installed::find(manifest, &[Operation::Check], barred).map_err(|why| ExtensionRefused::Unfit {
        manifest: manifest.to_owned(),
        why,
    })
}

/// The names of the variables that `one` asks for, when its `source` gives it those and no other, and the
/// `terminal` has them.
fn variables(
    source: &ExtensionSource,
    one: &Installed,
    terminal: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Vec<String>, ExtensionRefused> {
    let id = || one.manifest().id().clone();
    let asked = one.manifest().variables();
    let mut given = source.variables.iter().map(VariableName::as_str);
    if let Some(beside) = given.find(|name| !asked.contains(*name)) {
        return Err(ExtensionRefused::NotAsked {
            id: id(),
            variable: beside.to_owned(),
        });
    }
    asked
        .iter()
        .map(|name| {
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
