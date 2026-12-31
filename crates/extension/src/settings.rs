//! What a program is set to do, and what it says it can be set to.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// One value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    untagged,
    expecting = "a setting is a text, a list of texts, a whole number, or true or false"
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Setting {
    /// True or false.
    Boolean(bool),
    /// A whole number.
    Integer(i64),
    /// A text.
    Text(String),
    /// Several texts.
    Texts(Vec<String>),
}

/// The values by their names.
pub type Settings = BTreeMap<String, Setting>;

/// What a value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SettingKind {
    /// True or false.
    Boolean,
    /// A whole number.
    Integer,
    /// A text.
    Text,
    /// Several texts.
    Texts,
}

impl SettingKind {
    const fn of(value: &Setting) -> Self {
        match value {
            Setting::Boolean(_) => Self::Boolean,
            Setting::Integer(_) => Self::Integer,
            Setting::Text(_) => Self::Text,
            Setting::Texts(_) => Self::Texts,
        }
    }
}

impl fmt::Display for SettingKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Boolean => "true or false",
            Self::Integer => "a whole number",
            Self::Text => "a text",
            Self::Texts => "a list of texts",
        })
    }
}

/// What a program says of one of its settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SettingRule {
    /// What its value is.
    pub r#type: SettingKind,
    /// Whether the program does nothing without it.
    #[serde(default)]
    pub required: bool,
}

/// The settings a program takes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SettingsSchema(BTreeMap<String, SettingRule>);

/// Why a program does not take its settings.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SettingsRefused {
    /// It knows none of this name.
    #[error("it has no setting '{0}'")]
    Unknown(String),
    /// One it needs is not there.
    #[error("it needs the setting '{0}'")]
    Missing(String),
    /// One is not what it takes.
    #[error("its setting '{name}' is {wanted}, and here it is {given}")]
    OtherKind {
        /// The setting.
        name: String,
        /// What it takes.
        wanted: SettingKind,
        /// What it was given.
        given: SettingKind,
    },
}

impl<N: Into<String>> FromIterator<(N, SettingRule)> for SettingsSchema {
    fn from_iter<I: IntoIterator<Item = (N, SettingRule)>>(rules: I) -> Self {
        let rules = rules.into_iter().map(|(name, rule)| (name.into(), rule));
        Self(rules.collect())
    }
}

impl SettingsSchema {
    /// What it says of each setting, by the name of it.
    pub fn rules(&self) -> impl Iterator<Item = (&str, SettingRule)> {
        self.0.iter().map(|(name, rule)| (name.as_str(), *rule))
    }

    /// Whether these `settings` are what the program takes.
    ///
    /// # Errors
    /// [`SettingsRefused`] naming the first that is not.
    pub fn accept(&self, settings: &Settings) -> Result<(), SettingsRefused> {
        for (name, value) in settings {
            let rule = self.0.get(name);
            let rule = rule.ok_or_else(|| SettingsRefused::Unknown(name.clone()))?;
            let given = SettingKind::of(value);
            if given != rule.r#type {
                return Err(SettingsRefused::OtherKind {
                    name: name.clone(),
                    wanted: rule.r#type,
                    given,
                });
            }
        }
        let missing = |(name, rule): &(&String, &SettingRule)| {
            rule.required && !settings.contains_key(name.as_str())
        };
        match self.0.iter().find(missing) {
            Some((name, _)) => Err(SettingsRefused::Missing(name.clone())),
            None => Ok(()),
        }
    }
}
