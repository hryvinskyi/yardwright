//! What the agents of a repository's runs are given on this machine beside their work, as its file says it
//! and as it is changed for the person who has the code of its terminal.

use std::collections::BTreeSet;

use yw_domain::item::SendingKey;
use yw_domain::run::tools::{
    GivenChange, StandingTools, ToolsAnswer, ToolsChange, ToolsClosed, ToolsDigest, ToolsDraft,
    ToolsFieldRefused, ToolsRefusal,
};
use yw_run::RunKey;
use yw_run_local::{Catalogue, ChangeRefused, RunFile, ToolsFile, ToolsUnread};

use super::at_work::OpenRuns;
use super::changing::{Told, Unchanged, Unwritten, price_for};
use super::made::Made;
use super::{Setups, Unread};

/// What becomes of the runs in the way of a change of what agents are given.
const PRICE: &str = "one that is led by a yw which cannot read the file as it is now ends and publishes nothing, with its work on its branch. Any other that is at work goes on with what it began with, and one that was interrupted or waits goes on once the server is back, or the variable, with a value where a header is sent with it.";

/// What agents are given as it was read.
struct Found {
    file: ToolsFile,
    catalogue: Catalogue,
    made: Made,
}

impl From<Unread> for ToolsClosed {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::NoFile => Self::NoFile,
            Unread::Unusable => Self::Unusable,
        }
    }
}

impl From<ToolsClosed> for Unchanged<ToolsAnswer> {
    fn from(closed: ToolsClosed) -> Self {
        Self::Told(ToolsAnswer::Closed(closed).into())
    }
}

impl From<Unread> for Unchanged<ToolsAnswer> {
    fn from(unread: Unread) -> Self {
        ToolsClosed::from(unread).into()
    }
}

impl From<ToolsRefusal> for Unchanged<ToolsAnswer> {
    fn from(refusal: ToolsRefusal) -> Self {
        Self::Told(ToolsAnswer::Refused(refusal).into())
    }
}

impl From<ToolsFieldRefused> for Unchanged<ToolsAnswer> {
    fn from(refused: ToolsFieldRefused) -> Self {
        ToolsRefusal::Field(refused).into()
    }
}

impl From<Unwritten> for Unchanged<ToolsAnswer> {
    fn from(unwritten: Unwritten) -> Self {
        match unwritten {
            Unwritten::Linked => ToolsRefusal::Linked.into(),
            Unwritten::Failed(why) => Self::NotWritten(why),
        }
    }
}

impl Setups {
    /// What agents are given as it stands.
    pub(in super::super) fn tools(&self) -> Told<ToolsAnswer> {
        self.found_tools()
            .map_or_else(closed, |found| stands(found).into())
    }

    /// Has agents be given what is `wanted` by a person who was shown what `seen` tells, and who makes the
    /// change `despite` the runs they name. One that was made under this `key` is not made again. The `runs`
    /// are looked for during the turn to change the file.
    pub(in super::super) fn change_tools(
        &self,
        key: &SendingKey,
        seen: &ToolsDigest,
        wanted: &ToolsDraft,
        despite: &BTreeSet<RunKey>,
        runs: impl FnOnce() -> OpenRuns,
    ) -> Told<ToolsAnswer> {
        self.changed_tools(key, seen, wanted, despite, runs)
            .unwrap_or_else(|unchanged| {
                let not_written = ToolsAnswer::Refused(ToolsRefusal::NotWritten);
                unchanged.told("What agents are given here", not_written)
            })
    }

    fn changed_tools(
        &self,
        key: &SendingKey,
        seen: &ToolsDigest,
        wanted: &ToolsDraft,
        despite: &BTreeSet<RunKey>,
        runs: impl FnOnce() -> OpenRuns,
    ) -> Result<Told<ToolsAnswer>, Unchanged<ToolsAnswer>> {
        let _turn = self.turn()?;
        let found = self
            .found_tools()
            .map_err(|why| Unchanged::Told(closed(why)))?;
        if found.made.has(key) {
            return Ok(stands(found).into());
        }
        let file = &found.file;
        let bytes = serde_json::to_vec(wanted).map_or(usize::MAX, |body| body.len());
        let next = match file.changed(seen, &wanted.parse(bytes)?, &found.catalogue) {
            Ok(next) => next,
            Err(ChangeRefused::Changed) => {
                return Err(ToolsRefusal::Changed(Box::new(standing(found))).into());
            }
            Err(ChangeRefused::Field(refused)) => return Err(refused.into()),
            Err(error @ (ChangeRefused::LineEnds | ChangeRefused::Unsafe)) => {
                return Err(Unchanged::NotWritten(error.to_string()));
            }
        };
        if next == *file {
            return Ok(stands(found).into());
        }
        let change = ToolsChange {
            given: GivenChange {
                before: file.gives().clone(),
                after: next.gives().clone(),
            },
            has_first_key: file.lacks_keys_of(&next),
        };
        let in_the_way = change
            .made_despite(&runs().agents, despite)
            .map_err(ToolsRefusal::RunsAtWork)?;
        let made = found.made.and(key);
        self.put(vec![(&self.settings, next.text().to_owned())], &made)?;
        let news = news(file, &next, &in_the_way);
        Ok(Told {
            answer: stands(Found {
                file: next,
                made,
                ..found
            }),
            news: Some(news),
        })
    }

    fn found_tools(&self) -> Result<Found, NotFound> {
        let text = self.text()?;
        let file = RunFile::parse(&text).map_err(|_| Unread::Unusable)?;
        let catalogue = self.catalogue(&file)?;
        Ok(Found {
            file: ToolsFile::read(text, &catalogue)?,
            catalogue,
            made: Made::beside(&self.settings),
        })
    }
}

/// Why there is nothing to show.
enum NotFound {
    /// The run settings are not there or cannot be used.
    Settings(Unread),
    /// They can be used, and the form does not hold what they say.
    Form(ToolsUnread),
}

impl From<Unread> for NotFound {
    fn from(unread: Unread) -> Self {
        Self::Settings(unread)
    }
}

impl From<ToolsUnread> for NotFound {
    fn from(unread: ToolsUnread) -> Self {
        match unread {
            ToolsUnread::Unusable => Self::Settings(Unread::Unusable),
            ToolsUnread::Large => Self::Form(unread),
        }
    }
}

/// What is told where there is nothing to show. That the settings cannot be used is said on this terminal
/// with the agents of the machine; what only the form cannot hold is said here.
fn closed(why: NotFound) -> Told<ToolsAnswer> {
    match why {
        NotFound::Settings(unread) => ToolsAnswer::Closed(unread.into()).into(),
        NotFound::Form(why) => Told {
            answer: ToolsAnswer::Closed(ToolsClosed::Unusable),
            news: Some(format!(
                "What agents are given here cannot be read or changed in the browser: {why}."
            )),
        },
    }
}

fn standing(found: Found) -> StandingTools {
    found.file.standing(found.made.into_keys())
}

fn stands(found: Found) -> ToolsAnswer {
    ToolsAnswer::Stands(Box::new(standing(found)))
}

/// What the terminal says of a change that was made although it is in the way of the runs `in_the_way`. A
/// variable can hold a password, and its name tells of what: only the kinds of what changed are named.
fn news(before: &ToolsFile, after: &ToolsFile, in_the_way: &BTreeSet<RunKey>) -> String {
    let parts = [
        (after.has_servers_of(before), "tool servers"),
        (after.has_variables_of(before), "variables of agents"),
    ];
    let parts = parts
        .into_iter()
        .filter_map(|(is_same, name)| (!is_same).then_some(name));
    let parts: Vec<_> = parts.collect();
    format!(
        "What agents are given here was changed from the browser: {}. Every run that starts from now on works so, from this terminal too.{}",
        parts.join(", "),
        price_for(in_the_way, PRICE)
    )
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
