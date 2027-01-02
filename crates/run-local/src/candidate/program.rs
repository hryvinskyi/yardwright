//! The program that publishes candidates, as it lies on this machine.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use thiserror::Error;

use yw_domain::proposal::{
    NotADigest, NotAProposedName, NotASetting, ProposedName, ProposedSetting, WayDigest,
    WayToPublish,
};
use yw_extension::{Operation, Settings, SettingsRefused};
use yw_extension_host::{Barred, Finder, Installed, NotInstalled, Pin};
use yw_settings_text::sha256_of;

use super::publication::ReleasePublication;
use crate::extensions::variables::{VariableRefused, variables_of};
use crate::trees::{TreeError, Trees};

/// Such a program, with what it is set to. It is the one that was found, or it is not called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseProgram {
    finder: Finder,
    manifest: PathBuf,
    pin: Pin,
    settings: Settings,
    /// The names of the variables of the terminal that it gets.
    variables: Vec<String>,
    way: WayToPublish,
}

/// Why nothing can be published by the program that the file names.
#[derive(Debug, Error)]
pub enum ReleaseProgramRefused {
    /// The folders where the work is done are not known.
    #[error("the folders of the work could not be listed: {}", .0.diagnostic())]
    Trees(#[from] TreeError),
    /// One of those folders cannot be looked at.
    #[error("the folders of the work could not be looked at: {0}")]
    Folders(#[from] io::Error),
    /// It cannot be used.
    #[error("the program of {} cannot publish: {why}", manifest.display())]
    Unfit {
        /// Its manifest.
        manifest: PathBuf,
        /// What is in the way.
        #[source]
        why: NotInstalled,
    },
    /// It does not take what it is set to.
    #[error("the program that publishes does not take its settings: {0}")]
    Settings(#[from] SettingsRefused),
    /// It asks for a variable that the file does not give it.
    #[error(
        "the program that publishes asks for the variable {0}; name it in variables of \
         [candidates.publication] to give it"
    )]
    NotGiven(String),
    /// The file gives it a variable that it does not ask for.
    #[error(
        "the program that publishes does not ask for the variable {0}, which [candidates.publication] gives \
         it; name it in variables of its manifest too, or take it out of the file"
    )]
    NotAsked(String),
    /// The terminal has nothing to give.
    #[error(
        "the program that publishes gets the variable {0}, and this terminal has none or an empty one; \
         export it and give the command again"
    )]
    NotExported(String),
    /// What tells it from other programs cannot be written down.
    #[error("the program that publishes cannot be told from others: {0}")]
    Untold(#[from] Untold),
    /// It is another one than the one that was found.
    #[error("the program that publishes was changed while this command worked")]
    Changed,
}

/// Why a way to publish cannot be written down.
#[derive(Debug, Error)]
pub enum Untold {
    /// It has no name for a person.
    #[error(transparent)]
    Name(#[from] NotAProposedName),
    /// What one of its settings holds has no place in a proposal.
    #[error("{name}: {why}")]
    Setting {
        /// The setting.
        name: String,
        /// What is wrong with it.
        #[source]
        why: NotASetting,
    },
    /// It is not written as text.
    #[error(transparent)]
    Written(#[from] serde_json::Error),
    /// Its digest is none.
    #[error(transparent)]
    Digest(#[from] NotADigest),
}

impl From<VariableRefused> for ReleaseProgramRefused {
    fn from(why: VariableRefused) -> Self {
        match why {
            VariableRefused::Withheld(variable) => Self::NotGiven(variable),
            VariableRefused::Unasked(variable) => Self::NotAsked(variable),
            VariableRefused::Missing(variable) => Self::NotExported(variable),
        }
    }
}

/// What tells one way to publish from every other. The values of the variables are not in it.
#[derive(Serialize)]
struct Way<'a> {
    program: &'a Pin,
    settings: &'a Settings,
    variables: &'a [String],
}

impl ReleaseProgram {
    /// The program of the `publication` as the `finder` finds it, for candidates among the commits of
    /// `trees`. It gets its variables of the `terminal`. It is not started.
    ///
    /// # Errors
    /// [`ReleaseProgramRefused`] with the first thing that is in the way.
    pub fn find(
        publication: &ReleasePublication,
        trees: &Trees,
        finder: &Finder,
        terminal: &(dyn Fn(&str) -> Option<OsString> + Sync),
    ) -> Result<Self, ReleaseProgramRefused> {
        let (installed, _) = found(finder, &publication.manifest, trees)?;
        let settings = &publication.settings;
        installed.settings().accept(settings)?;
        let variables = variables_of(&installed, &publication.variables, terminal)?;
        let pin = installed.pin();
        let way = way(&pin, settings, &variables)?;
        Ok(Self {
            finder: finder.clone(),
            manifest: publication.manifest.clone(),
            pin,
            settings: settings.clone(),
            variables,
            way,
        })
    }

    /// What somebody approves of it, and what tells it from every other one.
    pub const fn way(&self) -> &WayToPublish {
        &self.way
    }

    /// What it is set to.
    pub(super) const fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The names of the variables of the terminal that it gets.
    pub(super) fn variables(&self) -> &[String] {
        &self.variables
    }

    /// It as it lies there now, and the folders where the work is done.
    ///
    /// # Errors
    /// [`ReleaseProgramRefused`] when it is not the same any more.
    pub(super) fn ready(
        &self,
        trees: &Trees,
    ) -> Result<(Installed, Barred), ReleaseProgramRefused> {
        let (installed, barred) = found(&self.finder, &self.manifest, trees)?;
        if installed.pin() == self.pin {
            Ok((installed, barred))
        } else {
            Err(ReleaseProgramRefused::Changed)
        }
    }
}

/// The program of the `manifest`, outside the folders where work of `trees` is done, and those folders.
fn found(
    finder: &Finder,
    manifest: &Path,
    trees: &Trees,
) -> Result<(Installed, Barred), ReleaseProgramRefused> {
    let barred = Barred::of(trees.places_of_work()?)?;
    let operations = [Operation::Publish, Operation::Published];
    let installed = finder.find(manifest, &operations, &barred);
    let installed = installed.map_err(|why| ReleaseProgramRefused::Unfit {
        manifest: manifest.to_owned(),
        why,
    })?;
    Ok((installed, barred))
}

fn way(pin: &Pin, settings: &Settings, variables: &[String]) -> Result<WayToPublish, Untold> {
    let digest = sha256_of(&Way {
        program: pin,
        settings,
        variables,
    })?;
    let told = settings.iter().map(|(name, value)| {
        let value = ProposedSetting::of(&serde_json::to_string(value)?);
        let value = value.map_err(|why| Untold::Setting {
            name: name.clone(),
            why,
        })?;
        Ok((ProposedName::parse(name)?, value))
    });
    let names = variables.iter().map(|name| ProposedName::parse(name));
    Ok(WayToPublish {
        program: ProposedName::parse(&pin.id.to_string())?,
        version: ProposedName::parse(&pin.version.to_string())?,
        settings: told.collect::<Result<_, Untold>>()?,
        variables: names.collect::<Result<_, _>>()?,
        digest: WayDigest::parse(&digest)?,
    })
}
