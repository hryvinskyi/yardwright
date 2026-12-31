//! What a program found in a project, as it says so.

use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::path::lies_below;
use crate::protocol::AnswerError;

/// The most components that an answer names, and the most commands.
const MOST: usize = 200;

/// The longest command with the folder that it is started in, in bytes.
const LONGEST_COMMAND: usize = 900;

/// What a project consists of. A key without a value is left out: `null` is none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[non_exhaustive]
pub struct DiscoverAnswer {
    /// Its parts, 200 at most.
    #[serde(
        default,
        deserialize_with = "all_by_keys",
        skip_serializing_if = "Vec::is_empty"
    )]
    #[cfg_attr(feature = "schema", schemars(length(max = 200)))]
    pub components: Vec<FoundComponent>,
    /// The commands that make it ready for work and that judge the work, 200 at most.
    #[serde(
        default,
        deserialize_with = "all_by_keys",
        skip_serializing_if = "Vec::is_empty"
    )]
    #[cfg_attr(feature = "schema", schemars(length(max = 200)))]
    pub commands: Vec<FoundCommand>,
}

/// A part of the project that is built and judged by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[non_exhaustive]
pub struct FoundComponent {
    /// Its folder, by its path from the top of the project. Left out or empty for the top itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root: String,
    /// What it is one of, such as the name of its language or of what builds it. It is one word of letters
    /// from `a` to `z`, large or small, digits and `_-./:@+`, and does not begin with `-`: `csharp`, not `c#`.
    #[cfg_attr(
        feature = "schema",
        schemars(regex(pattern = "^[A-Za-z0-9_./:@+][A-Za-z0-9_./:@+-]*$"))
    )]
    pub kind: String,
    /// What it calls itself.
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    pub name: Option<String>,
    /// The file that tells of it, by its path from the top of the project.
    pub file: String,
    /// How many packages it has below its own.
    #[serde(default)]
    pub packages: u32,
    /// The ends of the names of the files that are its own, each without the dot before it, such as `zig` or
    /// `html.twig`. Files below its folder that end so are no longer told as files that nothing knows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covers: Vec<String>,
}

/// A command that a person may take into the settings of the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[non_exhaustive]
pub struct FoundCommand {
    /// When it is run.
    pub stage: CommandStage,
    /// The folder of the component that it is for, by its path from the top of the project. Left out or empty
    /// for the top itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root: String,
    /// What the component is one of, in the same one word.
    #[cfg_attr(
        feature = "schema",
        schemars(regex(pattern = "^[A-Za-z0-9_./:@+][A-Za-z0-9_./:@+-]*$"))
    )]
    pub kind: String,
    /// What it does, such as `test`: one word with the same signs as `kind`. One that makes a component ready
    /// may have none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(
        feature = "schema",
        schemars(regex(pattern = "^([A-Za-z0-9_./:@+][A-Za-z0-9_./:@+-]*)?$"))
    )]
    pub name: String,
    /// The command line for a shell, started in the folder `root`. Several when the project does not decide
    /// between them: a person does then. Each has 900 bytes at most, those of `root` counted with it.
    #[cfg_attr(
        feature = "schema",
        schemars(length(min = 1), inner(regex(pattern = "\\S")))
    )]
    pub commands: Vec<String>,
    /// The file that says so, by its path from the top of the project.
    pub file: String,
    /// The line in it, counted from 1.
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "schema", schemars(range(min = 1)))]
    pub line: Option<u32>,
    /// How the command is known.
    pub certainty: CommandCertainty,
}

/// When a command is run. Another value comes only with another version of the calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CommandStage {
    /// Before work begins, to make a tree ready.
    Prepare,
    /// After the work, to judge it.
    Check,
}

/// How a command is known. Another value comes only with another version of the calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CommandCertainty {
    /// The project names it.
    Named,
    /// Components of the kind usually have it.
    Usual,
}

/// A `T` that is written with its keys. By itself it is read from a list of its values too.
pub(crate) struct ByKeys<T>(pub(crate) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for ByKeys<T> {
    fn deserialize<D: Deserializer<'de>>(written: D) -> Result<Self, D::Error> {
        struct Keys<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for Keys<T> {
            type Value = ByKeys<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, keys: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(keys)).map(ByKeys)
            }
        }

        written.deserialize_map(Keys(PhantomData))
    }
}

fn all_by_keys<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    written: D,
) -> Result<Vec<T>, D::Error> {
    let all = Vec::<ByKeys<T>>::deserialize(written)?;
    Ok(all.into_iter().map(|ByKeys(one)| one).collect())
}

/// The value of a key that is there, which `null` is none of.
fn given<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    written: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(written).map(Some)
}

impl FoundComponent {
    /// The component of this `kind` at the top of the project that the `file` tells of.
    pub fn new(kind: impl Into<String>, file: impl Into<String>) -> Self {
        Self {
            root: String::new(),
            kind: kind.into(),
            name: None,
            file: file.into(),
            packages: 0,
            covers: Vec::new(),
        }
    }
}

impl FoundCommand {
    /// The `command` for the component of this `kind` at the top of the project, which the `file` tells of.
    /// It has no name yet, and a check owes one.
    pub fn new(
        stage: CommandStage,
        kind: impl Into<String>,
        command: impl Into<String>,
        file: impl Into<String>,
        certainty: CommandCertainty,
    ) -> Self {
        Self {
            stage,
            root: String::new(),
            kind: kind.into(),
            name: String::new(),
            commands: vec![command.into()],
            file: file.into(),
            line: None,
            certainty,
        }
    }
}

/// Whether the `text` can stand in the name of a proposal, which a person types.
fn is_word(text: &str) -> bool {
    let is_sign = |c: char| c.is_ascii_alphanumeric() || "_-./:@+".contains(c);
    !text.is_empty() && !text.starts_with('-') && text.chars().all(is_sign)
}

impl DiscoverAnswer {
    /// That it keeps the rules that its form does not show.
    pub(crate) fn hold(&self) -> Result<(), AnswerError> {
        let rule = |holds: bool, broken| holds.then_some(()).ok_or(AnswerError::Rule(broken));
        let is_folder = |root: &str| root.is_empty() || lies_below(root);
        rule(
            self.components.len() <= MOST,
            "it names more than 200 components",
        )?;
        rule(
            self.commands.len() <= MOST,
            "it names more than 200 commands",
        )?;
        for component in &self.components {
            rule(
                is_word(&component.kind),
                "it names a component whose kind is not one word of letters, digits and _-./:@+",
            )?;
            rule(
                is_folder(&component.root) && lies_below(&component.file),
                "it names a component by another path than one from the top of the project",
            )?;
        }
        for command in &self.commands {
            let is_there = |text: &String| !text.trim().is_empty();
            rule(
                !command.commands.is_empty() && command.commands.iter().all(is_there),
                "it proposes a command without its text",
            )?;
            rule(
                is_word(&command.kind),
                "it proposes a command for a kind that is not one word of letters, digits and _-./:@+",
            )?;
            rule(
                command.stage == CommandStage::Prepare || !command.name.is_empty(),
                "it proposes a check and not what it is called",
            )?;
            rule(
                command.name.is_empty() || is_word(&command.name),
                "it proposes a command whose name is not one word of letters, digits and _-./:@+",
            )?;
            let is_short = |text: &String| command.root.len() + text.len() <= LONGEST_COMMAND;
            rule(
                command.commands.iter().all(is_short),
                "it proposes a command that is longer than 900 bytes, with its folder",
            )?;
            rule(
                is_folder(&command.root) && lies_below(&command.file),
                "it proposes a command by another path than one from the top of the project",
            )?;
            rule(
                command.line != Some(0),
                "it names the line 0, and the first is 1",
            )?;
        }
        Ok(())
    }
}
