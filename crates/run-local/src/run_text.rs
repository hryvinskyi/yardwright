//! Why the run settings are not changed for a form of the browser, and what they say beside what it
//! changes, by which it is told whether a change left the rest of them as it was.

use thiserror::Error;

use yw_domain::run::setup::FieldRefused;
use yw_settings_text::TextRefused;

/// Why the run settings were not changed; `F` says why a field of the form cannot be so.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ChangeRefused<F = FieldRefused> {
    /// They are no longer those the person was shown.
    #[error("the run settings are no longer those that were shown")]
    Changed,
    /// This field cannot be so.
    #[error(transparent)]
    Field(#[from] F),
    /// The editor writes every line with one kind of end.
    #[error("run.toml {}", TextRefused::LineEnds)]
    LineEnds,
    /// The file is written in a way in which the change would reach what is not to be changed.
    #[error("run.toml {}", TextRefused::Unsafe)]
    Unsafe,
}

impl<F> ChangeRefused<F> {
    /// The refusal of the text itself.
    pub(crate) const fn of_text(refused: TextRefused) -> Self {
        match refused {
            TextRefused::LineEnds => Self::LineEnds,
            TextRefused::Unsafe => Self::Unsafe,
        }
    }
}

/// What a form changes in a table.
pub(crate) struct Changed<'a> {
    /// The keys whose values it changes.
    pub(crate) keys: &'a [&'a str],
    /// The keys it changes in the tables under others.
    pub(crate) within: &'a [(&'a str, &'a [&'a str])],
}

impl Changed<'_> {
    /// What `table` says beside it. A table of which nothing else is left says no more than none.
    pub(crate) fn rest_of(&self, mut table: toml::Table) -> toml::Table {
        for key in self.keys {
            table.remove(*key);
        }
        for (key, changed) in self.within {
            let Some(inner) = table.get_mut(*key).and_then(toml::Value::as_table_mut) else {
                continue;
            };
            for key in *changed {
                inner.remove(*key);
            }
            if inner.is_empty() {
                table.remove(*key);
            }
        }
        table
    }
}

/// What a text of run settings says.
#[derive(PartialEq)]
pub(crate) struct Tables {
    /// The table of runs.
    pub(crate) run: toml::Table,
    /// The other tables.
    beside: toml::Table,
}

impl Tables {
    /// What `text` says, when it holds a table of runs.
    pub(crate) fn of(text: &str) -> Option<Self> {
        let mut beside: toml::Table = text.parse().ok()?;
        let toml::Value::Table(run) = beside.remove("run")? else {
            return None;
        };
        Some(Self { run, beside })
    }

    /// The same without what a form changes in the table of runs.
    pub(crate) fn without(self, changed: &Changed<'_>) -> Self {
        Self {
            run: changed.rest_of(self.run),
            beside: self.beside,
        }
    }
}
