//! A project beside what the run settings of its checkout say and what was answered here before.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use yw_client::git_dirs::GitDirs;
use yw_client::private_file::{self, Principal};
use yw_run_local::{Answers, CommandsFile, Offers, ProjectLook, look_at_project};

use super::super::settings::{commands_file, path_of_settings};
use crate::failure::{Failure, sentence};

/// The file with what was answered. It lies beside the settings.
const ANSWERS: &str = "init.toml";

/// What was found of a project.
pub(in crate::commands) struct Surveyed {
    /// Its folder.
    pub(in crate::commands) top: PathBuf,
    pub(in crate::commands) look: ProjectLook,
    /// Where the run settings are, or would be; `None` outside a repository.
    pub(in crate::commands) settings: Option<PathBuf>,
    pub(in crate::commands) file: Option<CommandsFile>,
    answers: Answers,
    /// Why the earlier answers are not known.
    pub(in crate::commands) unread: Option<String>,
}

/// What the file `path` keeps of earlier answers; nothing where there is none.
fn answered(path: &Path, principal: &Principal) -> Result<Answers, String> {
    let text = private_file::read(path, principal).map_err(|error| error.to_string())?;
    let answers = text.map(|text| Answers::read(&text)).transpose();
    let answers = answers.map_err(|why| format!("{} {why}", path.display()))?;
    Ok(answers.unwrap_or_default())
}

impl Surveyed {
    /// Looks at the project around the folder `within`: at the repository, or at the folder itself outside
    /// one. It runs nothing but git.
    ///
    /// # Errors
    /// A [`Failure`] when its files are not known by the `deadline`, and when there are run settings that no
    /// run could follow.
    pub(in crate::commands) fn around(
        within: &Path,
        principal: &Principal,
        deadline: Instant,
    ) -> Result<Self, Failure> {
        let mut above = within.ancestors();
        let repository = above.find(|folder| fs::symlink_metadata(folder.join(".git")).is_ok());
        let top = repository.unwrap_or(within);
        let look = look_at_project(top, repository.is_some(), deadline).map_err(|error| {
            let why = format!("{} cannot be looked at: {error}", top.display());
            Failure::config("no_look", sentence(&why))
        })?;
        let mut surveyed = Self {
            top: top.to_owned(),
            look,
            settings: None,
            file: None,
            answers: Answers::default(),
            unread: None,
        };
        if let Some(dirs) = repository.and_then(GitDirs::at) {
            let settings = path_of_settings(&dirs);
            match answered(&settings.with_file_name(ANSWERS), principal) {
                Ok(answers) => surveyed.answers = answers,
                Err(why) => surveyed.unread = Some(why),
            }
            surveyed.file = commands_file(&dirs)?;
            surveyed.settings = Some(settings);
        }
        Ok(surveyed)
    }

    /// What is proposed, beside what is there.
    pub(in crate::commands) fn offers(&self) -> Offers<'_> {
        let proposals = self.look.found.proposals.clone();
        Offers::of(proposals, self.file.as_ref(), &self.answers)
    }
}
