//! What the runs of a repository execute on this machine, as its file says it and as it is changed for
//! the person who has the code of its terminal.

use std::collections::BTreeSet;

use yw_domain::item::SendingKey;
use yw_domain::run::commands::{
    CommandsAnswer, CommandsChange, CommandsClosed, CommandsDigest, CommandsDraft,
    CommandsFieldRefused, CommandsPart, CommandsRefusal, StandingCommands,
};
use yw_run::RunKey;
use yw_run_local::{ChangeRefused, CommandsFile};

use super::at_work::OpenRuns;
use super::changing::{Told, Unchanged, Unwritten};
use super::made::Made;
use super::{Setups, Unread};

/// The commands as they were read.
struct Found {
    file: CommandsFile,
    made: Made,
}

impl From<Unread> for CommandsClosed {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::NoFile => Self::NoFile,
            Unread::Unusable => Self::Unusable,
        }
    }
}

impl From<CommandsClosed> for Unchanged<CommandsAnswer> {
    fn from(closed: CommandsClosed) -> Self {
        Self::Told(CommandsAnswer::Closed(closed))
    }
}

impl From<Unread> for Unchanged<CommandsAnswer> {
    fn from(unread: Unread) -> Self {
        CommandsClosed::from(unread).into()
    }
}

impl From<CommandsRefusal> for Unchanged<CommandsAnswer> {
    fn from(refusal: CommandsRefusal) -> Self {
        Self::Told(CommandsAnswer::Refused(refusal))
    }
}

impl From<CommandsFieldRefused> for Unchanged<CommandsAnswer> {
    fn from(refused: CommandsFieldRefused) -> Self {
        CommandsRefusal::Field(refused).into()
    }
}

impl From<Unwritten> for Unchanged<CommandsAnswer> {
    fn from(unwritten: Unwritten) -> Self {
        match unwritten {
            Unwritten::Linked => CommandsRefusal::Linked.into(),
            Unwritten::Failed(why) => Self::NotWritten(why),
        }
    }
}

impl Setups {
    /// The commands as they stand.
    pub(in super::super) fn commands(&self) -> CommandsAnswer {
        self.found_commands()
            .map_or_else(CommandsAnswer::Closed, stands)
    }

    /// Has the commands be as is `wanted` by a person who was shown those that `seen` tells, and who
    /// makes the change `despite` the runs they name. One that was made under this `key` is not made
    /// again. The `runs` are looked for during the turn to change the file.
    pub(in super::super) fn change_commands(
        &self,
        key: &SendingKey,
        seen: &CommandsDigest,
        wanted: &CommandsDraft,
        despite: &BTreeSet<RunKey>,
        runs: impl FnOnce() -> OpenRuns,
    ) -> Told<CommandsAnswer> {
        self.changed_commands(key, seen, wanted, despite, runs)
            .unwrap_or_else(|unchanged| {
                let not_written = CommandsAnswer::Refused(CommandsRefusal::NotWritten);
                unchanged.told("What runs execute here", not_written)
            })
    }

    fn changed_commands(
        &self,
        key: &SendingKey,
        seen: &CommandsDigest,
        wanted: &CommandsDraft,
        despite: &BTreeSet<RunKey>,
        runs: impl FnOnce() -> OpenRuns,
    ) -> Result<Told<CommandsAnswer>, Unchanged<CommandsAnswer>> {
        let _turn = self.turn()?;
        let found = self.found_commands()?;
        if found.made.has(key) {
            return Ok(stands(found).into());
        }
        let file = &found.file;
        let next = match file.changed(seen, &wanted.parse()?) {
            Ok(next) => next,
            Err(ChangeRefused::Changed) => {
                return Err(CommandsRefusal::Changed(Box::new(standing(found))).into());
            }
            Err(ChangeRefused::Field(refused)) => return Err(refused.into()),
            Err(error @ (ChangeRefused::LineEnds | ChangeRefused::Unsafe)) => {
                return Err(Unchanged::NotWritten(error.to_string()));
            }
        };
        if next == *file {
            return Ok(stands(found).into());
        }
        let change = CommandsChange {
            parts: file.differs_in(&next),
            new_keys: file.lacks_keys_of(&next),
        };
        let in_the_way = change
            .made_despite(&runs().beside(&next), despite)
            .map_err(CommandsRefusal::RunsAtWork)?;
        let made = found.made.and(key);
        self.put(vec![(&self.settings, next.text().to_owned())], &made)?;
        Ok(Told {
            answer: stands(Found { file: next, made }),
            news: Some(news(&change.parts, &in_the_way)),
        })
    }

    fn found_commands(&self) -> Result<Found, CommandsClosed> {
        let file = CommandsFile::read(self.text()?).map_err(|_| CommandsClosed::Unusable)?;
        Ok(Found {
            file,
            made: Made::beside(&self.settings),
        })
    }
}

fn standing(found: Found) -> StandingCommands {
    StandingCommands {
        says: found.file.standing().clone(),
        digest: found.file.digest().clone(),
        made: found.made.into_keys(),
    }
}

fn stands(found: Found) -> CommandsAnswer {
    CommandsAnswer::Stands(Box::new(standing(found)))
}

/// What the terminal says of a change of `parts` that was made although it is in the way of the runs
/// `in_the_way`. A command can hold what is not for a terminal's history, so the parts are named alone.
fn news(parts: &BTreeSet<CommandsPart>, in_the_way: &BTreeSet<RunKey>) -> String {
    let parts: Vec<_> = parts.iter().map(|part| part.as_str()).collect();
    let mut news = format!(
        "What runs execute here was changed from the browser: {}. Every run that starts from now on works so, from this terminal too.",
        parts.join(", ")
    );
    if !in_the_way.is_empty() {
        let runs: Vec<_> = in_the_way.iter().map(RunKey::as_str).collect();
        news.push_str(&format!(
            " It is in the way of {}: a run at work that comes to publish before the settings are again what it began with ends and publishes nothing, with its work on its branch. One that was interrupted or waits goes on once they are.",
            runs.join(", ")
        ));
    }
    news
}
