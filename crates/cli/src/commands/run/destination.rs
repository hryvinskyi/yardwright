//! Where the pull requests of a run go, and whether that is still where they went when it started.

use std::path::Path;

use yw_run::RunKey;
use yw_run_local::{GhForge, RunSettings, Trees};

use super::super::journal::record::{BaseBranch, Destination, Record};
use super::means::not_beside;
use super::publication;
use crate::failure::{Failure, sentence};

/// The program a run reaches GitHub through, as the person signed in to it.
pub(in super::super) const GH: &str = "gh";

/// Where the work of a run goes from its checkout.
#[derive(Debug)]
pub(super) enum Goes {
    /// To this repository.
    To(Destination),
    /// Nowhere.
    Nowhere {
        /// The name of the branch that it is based on.
        base: String,
        /// Why nothing can be published from there.
        why: Box<Failure>,
    },
}

impl Goes {
    /// Where the work of runs with `settings` goes.
    ///
    /// # Errors
    /// A [`Failure`] when git cannot tell what the base of the settings is called.
    pub fn of(trees: &Trees, settings: &RunSettings) -> Result<Self, Failure> {
        let why = match destination(trees, settings) {
            Ok(to) => return Ok(Self::To(to)),
            Err(why) => Box::new(why),
        };
        let base = trees.forge_branch(&settings.base).map_err(not_beside)?;
        let base = base.to_owned();
        Ok(Self::Nowhere { base, why })
    }

    /// The branch that a run is based on whose work goes there.
    pub fn base_branch(&self) -> BaseBranch {
        match self {
            Self::To(Destination { repository, base }) => BaseBranch {
                repository: Some(repository.clone()),
                name: base.clone(),
            },
            Self::Nowhere { base, .. } => BaseBranch {
                repository: None,
                name: base.clone(),
            },
        }
    }

    /// The same for a run that publishes its work.
    ///
    /// # Errors
    /// Why nothing can be published from there.
    pub fn required(self) -> Result<Self, Failure> {
        match self {
            Self::To(_) => Ok(self),
            Self::Nowhere { why, .. } => Err(*why),
        }
    }
}

/// Where the pull requests of runs with `settings` go.
pub(super) fn destination(trees: &Trees, settings: &RunSettings) -> Result<Destination, Failure> {
    let forge = checkout_forge(trees, settings)?;
    let (repository, base) = forge.target().map_err(publication::forge_failure)?;
    Ok(Destination::new(repository, base))
}

/// The forge that the base of `settings` leads to.
pub(super) fn checkout_forge(trees: &Trees, settings: &RunSettings) -> Result<GhForge, Failure> {
    GhForge::for_base(Path::new(GH), trees, &settings.base)
        .map_err(|error| Failure::config("forge_target", sentence(&error.to_string())))
}

pub(super) fn checked_work_forge(
    trees: &Trees,
    settings: &RunSettings,
    record: &Record,
) -> Result<GhForge, Failure> {
    let key = record.progress.run.key();
    let saved = record.goes_to().ok_or_else(|| {
        Failure::refused(
            "run_destination_missing",
            format!(
                "Run {key} has no recorded publication destination. Save any changes in a still-preparing worktree before stopping this run. Then start a new run."
            ),
        )
    })?;
    let forge = checkout_forge(trees, settings)?;
    let (repository, base) = forge.target().map_err(publication::forge_failure)?;
    if !saved.matches(repository, base) {
        return Err(changed_destination(key));
    }
    Ok(forge)
}

pub(super) fn changed_destination(key: &RunKey) -> Failure {
    Failure::refused(
        "run_destination_changed",
        format!(
            "Run {key}'s publication destination changed. Restore its original repository and base to resume."
        ),
    )
}
