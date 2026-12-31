//! A tool server: a program that is started for an agent, or an address that it connects to.
//!
//! All that is said of one but the variables' values is kept openly with a run.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::place::{RowRefused, ToolsFault, ToolsField};
use super::variable::VariableName;
use crate::run::typed::keeps_to;
use crate::text::{has_control, string_value};

/// The name of a tool server.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ToolServerName(String);

impl ToolServerName {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 40;

    /// Parses a name. A program of agents parts the name of a server from that of its tool with two
    /// underscores, so a name that has them, or has one at its end, could be taken for another server's.
    ///
    /// # Errors
    /// [`ToolsFault`] for the first rule that the text breaks.
    pub fn parse(text: &str) -> Result<Self, ToolsFault> {
        let is_long = text.chars().count() > Self::MAX_CHARS;
        keeps_to(text, is_long, |c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_')
        })?;
        if text.contains("__") {
            return Err(ToolsFault::TwoUnderscores);
        }
        if text.ends_with('_') {
            return Err(ToolsFault::Character);
        }
        Ok(Self(text.to_owned()))
    }
}

string_value!(ToolServerName, ToolsFault);

/// Whether a program of agents takes `text` as it stands: it would put the value of a variable in the
/// place of `${NAME}`.
fn stands_as_it_is(text: &str) -> Result<(), ToolsFault> {
    if text.contains("${") {
        Err(ToolsFault::Expands)
    } else {
        Ok(())
    }
}

/// A program that is started without a shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ProgramFields")]
pub struct ServerProgram {
    command: String,
    arguments: Vec<String>,
}

/// A program as it travels.
#[derive(Deserialize)]
struct ProgramFields {
    command: String,
    arguments: Vec<String>,
}

impl ServerProgram {
    /// The program `command` with these `arguments`, each of which can be empty.
    ///
    /// # Errors
    /// [`RowRefused`] for the first rule that one of them breaks.
    pub fn parse(command: String, arguments: Vec<String>) -> Result<Self, RowRefused> {
        is_command(&command).map_err(|why| ToolsField::Command.refused(why))?;
        for (at, argument) in arguments.iter().enumerate() {
            is_argument(argument).map_err(|why| ToolsField::Argument.refused_at(at, why))?;
        }
        Ok(Self { command, arguments })
    }

    /// The program: a path, or a name that is looked for on the path of the environment.
    pub fn command(&self) -> &str {
        &self.command
    }

    /// What it is started with.
    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }
}

impl TryFrom<ProgramFields> for ServerProgram {
    type Error = RowRefused;

    fn try_from(fields: ProgramFields) -> Result<Self, Self::Error> {
        Self::parse(fields.command, fields.arguments)
    }
}

fn is_command(text: &str) -> Result<(), ToolsFault> {
    keeps_to(text, false, |c| !c.is_control())?;
    if text.starts_with('~') {
        return Err(ToolsFault::HomeDirectory);
    }
    stands_as_it_is(text)
}

fn is_argument(text: &str) -> Result<(), ToolsFault> {
    if has_control(text) {
        return Err(ToolsFault::Character);
    }
    stands_as_it_is(text)
}

/// A header that is sent to an address, with the whole value of an environment variable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerHeader {
    name: String,
    variable: VariableName,
}

impl ServerHeader {
    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The variable that holds its value.
    pub const fn variable(&self) -> &VariableName {
        &self.variable
    }
}

/// An address that an agent connects to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "AddressFields")]
pub struct ServerAddress {
    url: String,
    headers: Vec<ServerHeader>,
}

/// An address as it travels.
#[derive(Deserialize)]
struct AddressFields {
    url: String,
    headers: Vec<HeaderFields>,
}

/// A header as it travels.
#[derive(Deserialize)]
struct HeaderFields {
    name: String,
    variable: String,
}

impl ServerAddress {
    /// The address `url` with these `headers`, each the name of one and that of the variable which holds
    /// its value.
    ///
    /// # Errors
    /// [`RowRefused`] for the first rule that one of them breaks.
    pub fn parse(url: String, headers: Vec<(String, String)>) -> Result<Self, RowRefused> {
        is_address(&url).map_err(|why| ToolsField::Url.refused(why))?;
        let mut named = BTreeSet::new();
        let headers = headers.into_iter().enumerate();
        let headers = headers.map(|(at, (name, variable))| {
            let refused = |why: ToolsFault| ToolsField::Header.refused_at(at, why);
            keeps_to(&name, false, stands_in_a_header).map_err(|why| refused(why.into()))?;
            if !named.insert(name.to_ascii_lowercase()) {
                return Err(refused(ToolsFault::Twice));
            }
            let variable = VariableName::parse(&variable)
                .map_err(|why| ToolsField::HeaderVariable.refused_at(at, why))?;
            Ok(ServerHeader { name, variable })
        });
        let headers = headers.collect::<Result<_, _>>()?;
        Ok(Self { url, headers })
    }

    /// The address.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// What is sent to it with every request.
    pub fn headers(&self) -> &[ServerHeader] {
        &self.headers
    }
}

impl TryFrom<AddressFields> for ServerAddress {
    type Error = RowRefused;

    fn try_from(fields: AddressFields) -> Result<Self, Self::Error> {
        let headers = fields.headers.into_iter();
        let headers = headers.map(|header| (header.name, header.variable));
        Self::parse(fields.url, headers.collect())
    }
}

/// Whether HTTP lets the name of a header have `c`.
fn stands_in_a_header(c: char) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)
}

/// Whether `text` is an address of HTTP that names a host and nobody to sign in as.
fn is_address(text: &str) -> Result<(), ToolsFault> {
    // Many programs read a backslash as a slash, and would find another host than is found here.
    let stands = |c: char| !c.is_control() && !c.is_whitespace() && c != '\\';
    keeps_to(text, false, stands)?;
    stands_as_it_is(text)?;
    let (scheme, rest) = text.split_once("://").ok_or(ToolsFault::NoAddress)?;
    let is_http = ["http", "https"]
        .iter()
        .any(|known| scheme.eq_ignore_ascii_case(known));
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !is_http || host.is_empty() || host.starts_with(':') {
        Err(ToolsFault::NoAddress)
    } else if host.contains('@') {
        Err(ToolsFault::SignIn)
    } else {
        Ok(())
    }
}

/// How an agent reaches a tool server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerIs {
    /// It is this program, started for the agent.
    Program(ServerProgram),
    /// It answers at this address.
    Address(ServerAddress),
}

/// A tool server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolServer {
    /// What a person calls it.
    pub name: ToolServerName,
    /// How it is reached.
    pub is: ServerIs,
}

impl ToolServer {
    /// What is sent to it with every request; nothing to a program.
    pub fn headers(&self) -> &[ServerHeader] {
        match &self.is {
            ServerIs::Program(_) => &[],
            ServerIs::Address(address) => address.headers(),
        }
    }

    /// Whether what its headers hold by a file may go to its address by that file: one of the `servers`
    /// there, whatever it is called, has the same address and the same headers. Nothing is asked of a
    /// server that is sent no header.
    pub fn keeps_its_address_in(&self, servers: &[Self]) -> bool {
        self.headers().is_empty() || servers.iter().any(|server| server.is == self.is)
    }
}
