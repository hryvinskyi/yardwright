//! A project beside what the run settings of its checkout say and what was answered here before.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use yw_client::git_dirs::GitDirs;
use yw_client::private_file::{self, Principal};
use yw_discovery::Told;
use yw_domain::run::machine_project::{BaseUnsaid, NewBase};
use yw_domain::run::story::plain_line;
use yw_run_local::{
    Answers, CommandsFile, Decided, Offers, ProjectFiles, ProjectLook, RunSettings, UsualBase,
    usual_base,
};

use super::super::settings::{commands_file, main_of, path_of_settings};
use crate::failure::{Failure, sentence};

/// The file with what was answered. It lies beside the settings.
const ANSWERS: &str = "init.toml";

/// The code of the failure to look at a project.
pub(super) const NO_LOOK: &str = "no_look";

/// What was found of a project.
pub(in crate::commands) struct Surveyed {
    /// Its folder.
    pub(in crate::commands) top: PathBuf,
    pub(in crate::commands) look: ProjectLook,
    /// `None` outside a repository.
    pub(in crate::commands) place: Option<Place>,
    pub(in crate::commands) file: Option<CommandsFile>,
    pub(super) answers: Answers,
    /// Why the earlier answers are not known.
    pub(in crate::commands) unread: Option<String>,
}

/// Where a repository keeps how its runs work here.
pub(in crate::commands) struct Place {
    pub(super) dirs: GitDirs,
    /// The file of the run settings, or where it would be.
    pub(in crate::commands) settings: PathBuf,
}

impl Place {
    /// Proves that runs of this repository can work here.
    ///
    /// # Errors
    /// A [`Failure`] when it has no main work tree.
    pub(in crate::commands) fn takes_runs(&self) -> Result<(), Failure> {
        main_of(&self.dirs).map(drop)
    }

    pub(super) fn answers(&self) -> PathBuf {
        self.settings.with_file_name(ANSWERS)
    }

    /// What was answered before; nothing where no file says so.
    pub(super) fn answered(&self, principal: &Principal) -> Result<Answers, String> {
        let path = self.answers();
        let text = private_file::read(&path, principal).map_err(|error| error.to_string())?;
        let answers = text.map(|text| Answers::read(&text)).transpose();
        let answers = answers.map_err(|why| format!("{} {why}", path.display()))?;
        Ok(answers.unwrap_or_default())
    }
}

impl Surveyed {
    /// Looks at the project around the folder `within`: at the repository, or at the folder itself outside
    /// one. It runs nothing but git, and has `ask` say what others tell of these files. The look itself may
    /// take `time`.
    ///
    /// # Errors
    /// A [`Failure`] when its files are not known in time, when `ask` gives one, and when there are run
    /// settings that no run could follow.
    pub(in crate::commands) fn around(
        within: &Path,
        principal: &Principal,
        time: Duration,
        ask: impl FnOnce(&ProjectFiles) -> Result<Vec<Told>, Failure>,
    ) -> Result<Self, Failure> {
        let deadline = Instant::now() + time;
        let mut above = within.ancestors();
        let repository = above.find(|folder| fs::symlink_metadata(folder.join(".git")).is_ok());
        let top = repository.unwrap_or(within);
        let files = ProjectFiles::of(top, repository.is_some(), deadline).map_err(|error| {
            let why = format!("{} cannot be looked at: {error}", top.display());
            Failure::config(NO_LOOK, sentence(&why))
        })?;
        let left = deadline.saturating_duration_since(Instant::now());
        let told = ask(&files)?;
        let look = files.look(&told, Instant::now() + left);
        let mut surveyed = Self {
            top: top.to_owned(),
            look,
            place: None,
            file: None,
            answers: Answers::default(),
            unread: None,
        };
        surveyed.place = repository.and_then(GitDirs::at).map(|dirs| {
            let settings = path_of_settings(&dirs);
            Place { dirs, settings }
        });
        surveyed.read_beside(principal)?;
        Ok(surveyed)
    }

    /// Reads the run settings and the earlier answers as they are now.
    ///
    /// # Errors
    /// A [`Failure`] when there are run settings that no run could follow.
    pub(super) fn read_beside(&mut self, principal: &Principal) -> Result<(), Failure> {
        let Some(place) = &self.place else {
            return Ok(());
        };
        self.file = commands_file(&place.dirs)?;
        (self.answers, self.unread) = match place.answered(principal) {
            Ok(answers) => (answers, None),
            Err(why) => (Answers::default(), Some(why)),
        };
        Ok(())
    }

    /// The same project beside the files as they were written by what was `decided`.
    pub(super) fn after(self, decided: Decided) -> Self {
        Self {
            file: decided.settings.or(self.file),
            answers: decided.answers.unwrap_or(self.answers),
            ..self
        }
    }

    /// What new settings say of the branch that work begins from; `None` where there are settings.
    ///
    /// # Errors
    /// A [`Failure`] when git does not say.
    pub(in crate::commands) fn base(&self) -> Result<Option<NewBase>, Failure> {
        if self.file.is_some() {
            return Ok(None);
        }
        let base = usual_base(&self.top).map_err(|error| {
            let why = format!("The branch that work begins from is not known: {error}");
            Failure::config("no_base", sentence(&why))
        })?;
        Ok(Some(new_base(base)))
    }

    /// What is proposed, beside what is there.
    pub(in crate::commands) fn offers(&self) -> Offers<'_> {
        let proposals = self.look.found.proposals.clone();
        Offers::of(
            proposals,
            &self.look.told_by,
            self.file.as_ref(),
            &self.answers,
        )
    }
}

/// By what the checkout says is the usual one. A name that a person would not see as it is written is theirs to
/// write down.
fn new_base(usual: UsualBase) -> NewBase {
    let (why, remote) = match usual {
        UsualBase::Named { base, .. } if plain_line(&base) == base => return NewBase::Named(base),
        UsualBase::Named { remote, .. } => (BaseUnsaid::NotShown(remote.clone()), Some(remote)),
        UsualBase::Unknown(remote) => (BaseUnsaid::Unknown(remote.clone()), Some(remote)),
        UsualBase::AnyOf(remotes) => (BaseUnsaid::AnyOf(remotes), None),
        UsualBase::NoRemote => (BaseUnsaid::NoRemote, None),
    };
    let begins = RunSettings::BASE;
    let is_of = |remote: &String| begins.split_once('/').is_some_and(|(its, _)| its == remote);
    NewBase::Unsaid {
        why,
        begins: remote.filter(is_of).map(|_| begins.to_owned()),
    }
}
