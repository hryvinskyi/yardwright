//! What shows how something looks: the `[[run.views]]` tables.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::Duration;

use yw_domain::run::view::ViewName;
use yw_domain::settings::parse_duration;

use super::SettingsError;

/// A command that takes a picture of something people see, before the work and after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewCommand {
    /// What it is called: part of the names of its pictures.
    pub name: ViewName,
    /// The command, run by `sh` in the run's tree. It leaves a PNG file at the path in `YW_VIEW_FILE`.
    pub command: String,
    /// Whether the run waits for a person when there is no picture after the work. One from before the
    /// work is never needed: what the work adds is not there yet.
    pub needed: bool,
    /// How long one run of it may take.
    pub timeout: Duration,
}

impl ViewCommand {
    /// The most views of a run.
    pub const MOST: usize = 12;

    /// How long a command may take that says nothing of it.
    const TIMEOUT: Duration = Duration::minutes(5);
}

/// A command that takes a picture of how something looks.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ViewTable {
    /// What it is called: 1 to 40 lowercase letters, digits and `-`, a letter or a digit first. No two
    /// views have the same name.
    name: String,
    /// The command, run by `sh` at the top of the tree. It leaves a PNG file at the path in
    /// `YW_VIEW_FILE`.
    command: String,
    /// Whether the run waits for a person when there is no picture after the work.
    #[serde(default)]
    needed: bool,
    /// How long the command may take. `5m` when not set.
    timeout: Option<String>,
}

impl ViewTable {
    fn parse(self) -> Result<ViewCommand, SettingsError> {
        let name = match ViewName::parse(&self.name) {
            Ok(name) => name,
            Err(why) => {
                let name = self.name;
                return Err(SettingsError::ViewName { name, why });
            }
        };
        if self.command.trim().is_empty() {
            return Err(SettingsError::EmptyView(name));
        }
        let timeout = match self.timeout.as_deref().map(parse_duration) {
            None => ViewCommand::TIMEOUT,
            Some(Ok(time)) if time > Duration::ZERO => time,
            Some(_) => return Err(SettingsError::ViewTimeout(name)),
        };
        Ok(ViewCommand {
            name,
            command: self.command,
            needed: self.needed,
            timeout,
        })
    }
}

/// The views of the file, in its order.
///
/// # Errors
/// [`SettingsError`] naming the first rule broken.
pub(super) fn parse(tables: Vec<ViewTable>) -> Result<Vec<ViewCommand>, SettingsError> {
    if tables.len() > ViewCommand::MOST {
        return Err(SettingsError::ManyViews);
    }
    let mut names = BTreeSet::new();
    tables
        .into_iter()
        .map(|table| {
            let view = table.parse()?;
            if names.insert(view.name.clone()) {
                Ok(view)
            } else {
                Err(SettingsError::SameView(view.name))
            }
        })
        .collect()
}
