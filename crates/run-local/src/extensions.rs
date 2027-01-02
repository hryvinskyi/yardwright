//! What does something for a run by an identifier: the programs and modules that are plugged in, and the
//! checks that are built in. Whether they can do that on this machine, and whether they are still the ones
//! that were found.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;
use yw_domain::run::tools::VariableName;
use yw_extension::{ExtensionId, SettingsRefused};
use yw_extension_host::{Barred, Finder, Installed, MadeOf, NotInstalled, Pin};

pub use self::uses::ExtensionUser;
pub(crate) use self::uses::Use;
use self::variables::{VariableRefused, variables_of};
use crate::settings::RunSettings;
use crate::trees::{TreeError, Trees};

pub(crate) mod asked;
pub(crate) mod by_hand;
pub(crate) mod file_list;
pub(crate) mod looking;
pub(crate) mod recorded;
mod uses;
pub(crate) mod variables;

/// Those that the checks and the executors of a run name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extensions(BTreeMap<ExtensionId, Found>);

/// One of them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    /// Its manifest; none for one that is built in.
    manifest: Option<PathBuf>,
    /// What found it.
    finder: Finder,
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
    /// The settings name one that has no manifest.
    #[error("the {user} names the extension '{id}', and no manifest in run.extensions is of it")]
    Unknown {
        /// Who names it.
        user: ExtensionUser,
        /// What it names.
        id: ExtensionId,
    },
    /// The settings name one that can only be built in, and it cannot be used.
    #[error("the {user} names the extension '{id}', which cannot be used: {why}")]
    NotBuiltIn {
        /// Who names it.
        user: ExtensionUser,
        /// What it names.
        id: ExtensionId,
        /// What is in the way.
        #[source]
        why: NotInstalled,
    },
    /// It does not take what it is set to.
    #[error("the extension '{id}' does not take the settings of the {user}: {why}")]
    Settings {
        /// Who names it.
        user: ExtensionUser,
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
    fn of_a_variable(id: &ExtensionId, why: VariableRefused) -> Self {
        let id = id.clone();
        match why {
            VariableRefused::Withheld(variable) => Self::NotGiven { id, variable },
            VariableRefused::Unasked(variable) => Self::NotAsked { id, variable },
            VariableRefused::Missing(variable) => Self::NotExported { id, variable },
        }
    }

    /// The reason as it may leave this machine: without paths, and without what the run settings and the
    /// manifests hold, but for the identifier and the version of a program that a run works with.
    pub fn diagnostic(&self) -> Cow<'static, str> {
        match self {
            Self::Folders(_) => "the folders of the work could not be looked at".into(),
            Self::Unfit { .. } => "an extension that run.extensions names cannot be used".into(),
            Self::Twice(_) => "run.extensions names two manifests of one extension".into(),
            Self::Unknown { user, .. } => format!(
                "{} names an extension, and no manifest in run.extensions is of it",
                one(user)
            )
            .into(),
            Self::NotBuiltIn {
                user,
                why: NotInstalled::NotBuiltIn(_),
                ..
            } => format!(
                "{} names an extension that is not built into this yw",
                one(user)
            )
            .into(),
            Self::NotBuiltIn { .. } => {
                "yw cannot start its own checks: the file of yw is not known, or it lies where the work is done"
                    .into()
            }
            Self::Settings { user, .. } => format!(
                "an extension does not take the settings of the {} that names it",
                user.kind()
            )
            .into(),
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

/// One of those that the `user` is among, which goes unnamed.
fn one(user: &ExtensionUser) -> &'static str {
    match user {
        ExtensionUser::Check(_) => "a check",
        ExtensionUser::Executor(_) => "an executor",
    }
}

fn not_the_same(pin: &Pin) -> String {
    let Pin { id, version, .. } = pin;
    match pin.made_of {
        MadeOf::Program { .. } | MadeOf::Module { .. } => format!(
            "the extension '{id}' is not the one any more that the run works with; put its version {version} \
             back as it was"
        ),
        MadeOf::BuiltIn => format!(
            "yw was updated since the run began, and its check '{id}' is not the version {version} any more \
             that the run works with"
        ),
    }
}

fn in_brackets(why: Option<&ExtensionRefused>) -> String {
    why.map(|why| format!(" ({why})")).unwrap_or_default()
}

impl Extensions {
    /// Those that the checks and the executors of `settings` name, as the `finder` finds them, for the work in `trees`. They
    /// get their variables of the `terminal`. None of them is started, and nothing is looked at when
    /// nothing names one. A run that began already did so with those of these `pins`.
    ///
    /// # Errors
    /// [`ExtensionRefused`] with the first thing that is in the way. A program that is another one than its
    /// pin says comes before what that other one lacks, which is nothing that the run needs.
    pub fn find(
        settings: &RunSettings,
        trees: &Trees,
        finder: &Finder,
        pins: &[Pin],
        terminal: &(dyn Fn(&str) -> Option<OsString> + Sync),
    ) -> Result<Self, ExtensionRefused> {
        let named = uses::of(settings);
        if named.is_empty() {
            return Ok(Self::default());
        }
        let barred = Barred::of(trees.places_of_work()?)?;
        let mut installed = BTreeMap::new();
        let mut unfit = None;
        for source in &settings.extensions {
            let one = match find(finder, &source.manifest, &barred) {
                Ok(one) => one,
                Err(why) => {
                    unfit.get_or_insert(why);
                    continue;
                }
            };
            let id = one.id().clone();
            if installed.insert(id.clone(), (Some(source), one)).is_some() {
                return Err(ExtensionRefused::Twice(id));
            }
        }
        for used in named.iter().filter(|used| finder.is_own(used.extension)) {
            match built_in(finder, used, &barred) {
                Ok(one) => drop(installed.insert(used.extension.clone(), (None, one))),
                Err(why) => drop(unfit.get_or_insert(why)),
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
        for used in &named {
            let id = used.extension;
            let (source, one) = installed.get(id).ok_or_else(|| unknown(used))?;
            does_all(one, used, source.map(|source| source.manifest.as_path()))?;
            let accepted = one.settings().accept(used.settings);
            accepted.map_err(|why| ExtensionRefused::Settings {
                user: used.user.clone(),
                id: id.clone(),
                why,
            })?;
            let given: &[VariableName] = source.map_or(&[], |source| &source.variables);
            let variables = variables_of(one, given, terminal)
                .map_err(|why| ExtensionRefused::of_a_variable(id, why))?;
            let found = Found {
                manifest: source.map(|source| source.manifest.clone()),
                finder: finder.clone(),
                pin: one.pin(),
                variables,
            };
            extensions.insert(id.clone(), found);
        }
        Ok(Self(extensions))
    }

    /// What tells whether they are still the same.
    pub fn pins(&self) -> Vec<Pin> {
        self.0.values().map(|found| found.pin.clone()).collect()
    }

    /// The one of this use as it lies there now, for the work in `trees`.
    ///
    /// # Errors
    /// [`ExtensionRefused`] when it is not the same any more.
    pub(crate) fn ready(
        &self,
        used: &Use<'_>,
        trees: &Trees,
    ) -> Result<Ready<'_>, ExtensionRefused> {
        let found = self.0.get(used.extension).ok_or_else(|| unknown(used))?;
        let barred = Barred::of(trees.places_of_work()?)?;
        let now = match &found.manifest {
            Some(manifest) => find(&found.finder, manifest, &barred),
            None => built_in(&found.finder, used, &barred),
        };
        let installed = now.map_err(|why| changed(&found.pin, Some(why)))?;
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

fn unknown(used: &Use<'_>) -> ExtensionRefused {
    ExtensionRefused::Unknown {
        user: used.user.clone(),
        id: used.extension.clone(),
    }
}

/// That `one`, which is built in when it has no `manifest`, does everything that it is `used` for.
fn does_all(
    one: &Installed,
    used: &Use<'_>,
    manifest: Option<&Path>,
) -> Result<(), ExtensionRefused> {
    let does = one.operations();
    let mut wanted = used.operations.iter();
    let Some(lacking) = wanted.find(|operation| !does.contains(operation.name())) else {
        return Ok(());
    };
    let why = NotInstalled::DoesNot(*lacking);
    Err(match manifest {
        Some(manifest) => ExtensionRefused::Unfit {
            manifest: manifest.to_owned(),
            why,
        },
        None => ExtensionRefused::NotBuiltIn {
            user: used.user.clone(),
            id: used.extension.clone(),
            why,
        },
    })
}

/// What the `manifest` is of, outside the `barred` folders.
fn find(finder: &Finder, manifest: &Path, barred: &Barred) -> Result<Installed, ExtensionRefused> {
    let found = finder.find(manifest, &[], barred);
    found.map_err(|why| ExtensionRefused::Unfit {
        manifest: manifest.to_owned(),
        why,
    })
}

/// The one of this use that is built in, when what runs it lies outside the `barred` folders.
fn built_in(
    finder: &Finder,
    used: &Use<'_>,
    barred: &Barred,
) -> Result<Installed, ExtensionRefused> {
    let found = finder.built_in(used.extension, barred);
    found.map_err(|why| ExtensionRefused::NotBuiltIn {
        user: used.user.clone(),
        id: used.extension.clone(),
        why,
    })
}
