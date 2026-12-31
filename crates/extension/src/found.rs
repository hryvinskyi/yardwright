//! What a program found in a project, as it says so.

use serde::{Deserialize, Serialize};

use crate::path::lies_below;
use crate::protocol::AnswerError;

/// The most components that an answer names, and the most commands.
const MOST: usize = 200;

/// What a project consists of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DiscoverAnswer {
    /// Its parts, 200 at most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "schema", schemars(length(max = 200)))]
    pub components: Vec<FoundComponent>,
    /// The commands that make it ready for work and that judge the work, 200 at most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "schema", schemars(length(max = 200)))]
    pub commands: Vec<FoundCommand>,
}

/// A part of the project that is built and judged by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FoundComponent {
    /// Its folder, by its path from the top of the project. Left out or empty for the top itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root: String,
    /// What it is one of, in one word, such as the name of its language or of what builds it.
    pub kind: String,
    /// What it calls itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The file that tells of it, by its path from the top of the project.
    pub file: String,
    /// How many packages it has below its own.
    #[serde(default)]
    pub packages: u32,
    /// The ends of the names of the files that are its own, each without the dot before it. Files below its
    /// folder that end so are no longer told as files that nothing knows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covers: Vec<String>,
}

/// A command that a person may take into the settings of the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FoundCommand {
    /// When it is run.
    pub stage: CommandStage,
    /// The folder of the component that it is for, by its path from the top of the project. Left out or empty
    /// for the top itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root: String,
    /// What the component is one of.
    pub kind: String,
    /// What it does, in one word such as `test`: letters, digits and `_-./:@+`. One that makes a component
    /// ready may have none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The command line for a shell, started in the folder `root`. Several when the project does not decide
    /// between them: a person does then.
    #[cfg_attr(feature = "schema", schemars(length(min = 1)))]
    pub commands: Vec<String>,
    /// The file that says so, by its path from the top of the project.
    pub file: String,
    /// The line in it, counted from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(range(min = 1)))]
    pub line: Option<u32>,
    /// How the command is known.
    pub certainty: CommandCertainty,
}

/// When a command is run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CommandStage {
    /// Before work begins, to make a tree ready.
    Prepare,
    /// After the work, to judge it.
    Check,
}

/// How a command is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum CommandCertainty {
    /// The project names it.
    Named,
    /// Components of the kind usually have it.
    Usual,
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
                !component.kind.trim().is_empty(),
                "it names a component and not what kind it is",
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
                !command.kind.trim().is_empty(),
                "it proposes a command and not for what kind of component",
            )?;
            rule(
                command.stage == CommandStage::Prepare || is_there(&command.name),
                "it proposes a check and not what it is called",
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
