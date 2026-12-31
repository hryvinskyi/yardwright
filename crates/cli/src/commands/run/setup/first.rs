//! A project beside what the run settings of its checkout say and what was answered here before, and what
//! a person makes of it.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use yw_client::git_dirs::GitDirs;
use yw_client::private_file::{self, Principal};
use yw_discovery::Told;
use yw_domain::run::commands::{CommandsChange, RunsInTheWay};
use yw_run::RunKey;
use yw_run_local::{Answers, CommandsFile, Decided, Offers, ProjectFiles, ProjectLook};

use super::super::pipelines::is_link;
use super::super::settings::{commands_file, main_of, path_of_settings, text_of};
use super::at_work::OpenRuns;
use super::turn::SettingsTurn;
use crate::commands::kept::private_dir;
use crate::failure::{Failure, sentence};

/// The file with what was answered. It lies beside the settings.
const ANSWERS: &str = "init.toml";

/// What was found of a project.
pub(in crate::commands) struct Surveyed {
    /// Its folder.
    pub(in crate::commands) top: PathBuf,
    pub(in crate::commands) look: ProjectLook,
    /// `None` outside a repository.
    pub(in crate::commands) place: Option<Place>,
    pub(in crate::commands) file: Option<CommandsFile>,
    answers: Answers,
    /// Why the earlier answers are not known.
    pub(in crate::commands) unread: Option<String>,
}

/// Where a repository keeps how its runs work here.
pub(in crate::commands) struct Place {
    dirs: GitDirs,
    /// The file of the run settings, or where it would be.
    pub(in crate::commands) settings: PathBuf,
}

/// Why nothing was written.
pub(in crate::commands) enum NotPut {
    /// The settings, or the answers, were changed since the project was looked at.
    Changed,
    /// A file that it goes into is a link, which yw does not write through.
    Linked,
    /// Runs that are not over began with other commands.
    InTheWay(RunsInTheWay),
    Failed(String),
}

impl Place {
    /// Proves that runs of this repository can work here.
    ///
    /// # Errors
    /// A [`Failure`] when it has no main work tree.
    pub(in crate::commands) fn takes_runs(&self) -> Result<(), Failure> {
        main_of(&self.dirs).map(drop)
    }

    fn answers(&self) -> PathBuf {
        self.settings.with_file_name(ANSWERS)
    }

    /// What was answered before; nothing where no file says so.
    fn answered(&self, principal: &Principal) -> Result<Answers, String> {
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
            Failure::config("no_look", sentence(&why))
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
        if let Some(dirs) = repository.and_then(GitDirs::at) {
            surveyed.file = commands_file(&dirs)?;
            let settings = path_of_settings(&dirs);
            let place = Place { dirs, settings };
            match place.answered(principal) {
                Ok(answers) => surveyed.answers = answers,
                Err(why) => surveyed.unread = Some(why),
            }
            surveyed.place = Some(place);
        }
        Ok(surveyed)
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

    /// Writes what was `decided` to the `place` during the turn at the run settings, which have to be still
    /// what they were. The runs in its way, if it is made although they are: the open ones are those that
    /// the state directory `state` knows.
    ///
    /// # Errors
    /// [`NotPut`], and everything is as it was.
    pub(in crate::commands) fn put(
        &self,
        place: &Place,
        decided: &Decided,
        is_despite_runs: bool,
        state: &Path,
        principal: &Principal,
    ) -> Result<BTreeSet<RunKey>, NotPut> {
        let settings = &place.settings;
        let failed = |why: &dyn std::fmt::Display| NotPut::Failed(why.to_string());
        if let Some(dir) = settings.parent() {
            private_dir(dir).map_err(|error| failed(&error))?;
        }
        let _turn = SettingsTurn::to_change(settings).map_err(|why| failed(&why))?;
        let answers = place.answers();
        if [settings, &answers].into_iter().any(|path| is_link(path)) {
            return Err(NotPut::Linked);
        }
        let now = text_of(settings).map_err(|why| NotPut::Failed(why.message))?;
        let answered = place.answered(principal).map_err(NotPut::Failed)?;
        if now.as_deref() != self.file.as_ref().map(CommandsFile::text) || answered != self.answers
        {
            return Err(NotPut::Changed);
        }
        let mut in_the_way = BTreeSet::new();
        if let (Some(before), Some(after)) = (&self.file, &decided.settings) {
            let runs = OpenRuns::on_this_machine(state, &place.dirs, principal).beside(after);
            let despite = runs.all.keys().filter(|_| is_despite_runs).cloned();
            let change = CommandsChange {
                parts: before.differs_in(after),
                new_keys: before.lacks_keys_of(after),
            };
            in_the_way = change
                .made_despite(&runs, &despite.collect())
                .map_err(NotPut::InTheWay)?;
        }
        let mut files: Vec<(&Path, String)> = Vec::new();
        if let Some(after) = &decided.settings {
            files.push((settings, after.text().to_owned()));
        }
        if let Some(given) = &decided.answers {
            files.push((&answers, given.text().map_err(|error| failed(&error))?));
        }
        private_file::write_all(&files, principal).map_err(|error| failed(&error))?;
        Ok(in_the_way)
    }
}

#[cfg(test)]
#[path = "first_tests.rs"]
mod tests;
