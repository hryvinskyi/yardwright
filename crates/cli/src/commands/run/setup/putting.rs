//! What a person makes of a project that was looked at, written into the run settings of its checkout and
//! beside them.

use std::collections::BTreeSet;
use std::fmt::Display;
use std::path::Path;

use yw_client::private_file::{self, Principal};
use yw_domain::item::SendingKey;
use yw_domain::run::commands::{CommandsChange, CommandsPart, RunsInTheWay};
use yw_run::RunKey;
use yw_run_local::{CommandsFile, Decided};

use super::super::pipelines::is_link;
use super::super::settings::text_of;
use super::at_work::OpenRuns;
use super::first::{Place, Surveyed};
use super::made::Made;
use super::turn::SettingsTurn;
use crate::commands::kept::private_dir;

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

/// The runs that a person makes a change despite.
pub(super) enum Despite<'a> {
    All,
    These(&'a BTreeSet<RunKey>),
}

impl Surveyed {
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
        let runs = || OpenRuns::on_this_machine(state, &place.dirs, principal);
        let none = BTreeSet::new();
        let despite = if is_despite_runs {
            Despite::All
        } else {
            Despite::These(&none)
        };
        self.put_under(None, place, decided, &despite, runs, principal)
    }

    /// As [`put`](Self::put), with the open `runs` looked for during the turn. A change with a `key` is
    /// written down as made under it.
    pub(super) fn put_under(
        &self,
        key: Option<&SendingKey>,
        place: &Place,
        decided: &Decided,
        despite: &Despite<'_>,
        runs: impl FnOnce() -> OpenRuns,
        principal: &Principal,
    ) -> Result<BTreeSet<RunKey>, NotPut> {
        let settings = &place.settings;
        let failed = |why: &dyn Display| NotPut::Failed(why.to_string());
        if let Some(dir) = settings.parent() {
            private_dir(dir).map_err(|error| failed(&error))?;
        }
        let _turn = SettingsTurn::to_change(settings).map_err(|why| failed(&why))?;
        let answers = place.answers();
        let made = key.map(|key| Made::beside(settings).and(key));
        let written = [settings.as_path(), &answers];
        let written = written.into_iter().chain(made.as_ref().map(Made::path));
        if written.into_iter().any(is_link) {
            return Err(NotPut::Linked);
        }
        let now = text_of(settings).map_err(|why| NotPut::Failed(why.message))?;
        let answered = place.answered(principal).map_err(NotPut::Failed)?;
        if now.as_deref() != self.file.as_ref().map(CommandsFile::text) || answered != self.answers
        {
            return Err(NotPut::Changed);
        }
        let mut in_the_way = BTreeSet::new();
        let mut files: Vec<(&Path, String)> = Vec::new();
        if let Some(after) = &decided.settings {
            let runs = runs().beside(after);
            let despite = match despite {
                Despite::All => runs.all.keys().cloned().collect(),
                Despite::These(runs) => (*runs).clone(),
            };
            let change = self.change_to(after);
            in_the_way = change
                .made_despite(&runs, &despite)
                .map_err(NotPut::InTheWay)?;
            files.push((settings, after.text().to_owned()));
        }
        if let Some(given) = &decided.answers {
            files.push((&answers, given.text().map_err(|error| failed(&error))?));
        }
        files.extend(made.as_ref().map(|made| (made.path(), made.text())));
        private_file::write_all(&files, principal).map_err(|error| failed(&error))?;
        Ok(in_the_way)
    }

    /// What becomes of the file when it is `after`. An unfinished run can have begun with a file that is gone,
    /// so one that is made anew counts as changed in every part.
    fn change_to(&self, after: &CommandsFile) -> CommandsChange {
        self.file.as_ref().map_or_else(
            || CommandsChange {
                parts: CommandsPart::ALL.into(),
                new_keys: after.keys().clone(),
            },
            |before| CommandsChange {
                parts: before.differs_in(after),
                new_keys: before.lacks_keys_of(after),
            },
        )
    }
}

#[cfg(test)]
#[path = "putting_tests.rs"]
mod tests;
