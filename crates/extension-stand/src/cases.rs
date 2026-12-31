//! The file with the cases of an extension.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use thiserror::Error;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use toml::value::Datetime;
#[cfg(feature = "schema")]
use yw_extension::schema::of_written;
use yw_extension::{Settings, lies_below};

/// The number of the rules that such a file is written by.
const CONTRACT: i64 = 1;

/// The longest time that a case gives, in seconds.
const LONGEST: u64 = 3600;

/// The headers that say how long an answer is and that it is the last one.
const OF_THE_SERVICE: [&str; 3] = ["content-length", "connection", "transfer-encoding"];

/// The statuses of the answers that have no body by HTTP.
pub(crate) const WITHOUT_BODY: [u16; 2] = [204, 304];

/// The cases on which an extension is tried.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "schema",
    derive(schemars::JsonSchema),
    schemars(title = "Cases of an extension", extend("required" = ["contract", "cases"]))
)]
struct File {
    /// The number of the rules that the file is written by.
    #[cfg_attr(feature = "schema", schemars(extend("const" = CONTRACT)))]
    contract: i64,
    /// The cases, one at least.
    // That there is none is told in words of its own.
    #[serde(default)]
    #[cfg_attr(feature = "schema", schemars(length(min = 1)))]
    cases: Vec<Case>,
}

/// The number alone, in a file that may be written by other rules.
#[derive(Deserialize)]
struct Contract {
    contract: i64,
}

/// Work, and how the extension has to judge it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Case {
    /// What the case is called. No other case has the name.
    pub name: String,
    /// What is in each file of the work, by the path from the top of it. All of them are in the commit.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    /// What the check is set to.
    #[serde(default)]
    pub settings: Settings,
    /// What the variables hold that the manifest asks for. None of these is taken from the terminal.
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    /// What stands in for the services that the extension asks.
    #[serde(default)]
    pub services: Vec<CaseService>,
    /// How many seconds the extension has, from 1 to 3600. When it says nothing, 60.
    #[serde(default = "minute")]
    #[cfg_attr(feature = "schema", schemars(range(min = 1, max = LONGEST)))]
    pub seconds_left: u64,
    /// The date and time, with its offset, at which the calendar of a module stands still. Only a module has
    /// a calendar that can be set.
    #[serde(default, deserialize_with = "moment")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<String>", extend("format" = "date-time"))
    )]
    pub now: Option<u64>,
    /// How the work has to be judged.
    pub outcome: Outcome,
    /// The places where the work breaks a rule, all of them and in any order. They go with the outcome
    /// `violated`, and are not compared when they are left out.
    #[serde(default)]
    pub findings: Option<Vec<Expected>>,
}

/// A server on this machine that answers as it is told, by HTTP/1.1 and without TLS.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CaseService {
    /// The variable that gets its address, such as `http://127.0.0.1:50000`.
    pub variable: String,
    /// What it answers. Any other request gets the status 404 and is told of.
    #[serde(default)]
    pub answers: Vec<ServiceAnswer>,
}

/// What a service answers to one request.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ServiceAnswer {
    /// The method of the request, in capital letters. When it says nothing, `GET`.
    #[serde(default = "get")]
    pub method: String,
    /// The path of the request, which begins with `/`, with what follows a `?`.
    pub path: String,
    /// The status of the answer, from 200 to 599. When it says nothing, 200.
    #[serde(default = "ok")]
    #[cfg_attr(feature = "schema", schemars(range(min = 200, max = 599)))]
    pub status: u16,
    /// The headers of the answer. The service adds `content-length` and `connection`.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The body of the answer. One with the status 204 or 304 has none.
    #[serde(default)]
    pub body: String,
}

/// A place where the work breaks a rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Expected {
    /// The file, from the top of the work.
    pub file: String,
    /// The line in it, from 1 on. It is not compared when it is left out.
    #[cfg_attr(feature = "schema", schemars(range(min = 1)))]
    pub line: Option<u32>,
    /// The rule.
    pub rule: String,
}

/// How work was judged, in one word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Outcome {
    /// It keeps the rules.
    Passed,
    /// It breaks one.
    Violated,
    /// There is too little to judge it by.
    Incomplete,
    /// The extension itself failed.
    Broken,
    /// A person has to decide something first.
    Asks,
}

const fn minute() -> u64 {
    60
}

const fn ok() -> u16 {
    200
}

fn get() -> String {
    "GET".to_owned()
}

/// The seconds since the beginning of 1970 at the date and time that is written.
fn moment<'de, D: Deserializer<'de>>(written: D) -> Result<Option<u64>, D::Error> {
    let written = Datetime::deserialize(written)?.to_string();
    let moment = OffsetDateTime::parse(&written, &Rfc3339).ok();
    let seconds = moment.and_then(|moment| u64::try_from(moment.unix_timestamp()).ok());
    let wanted = "it has to be a date and a time with its offset, not before 1970, such as 2026-01-31T12:00:00Z";
    seconds.map(Some).ok_or_else(|| D::Error::custom(wanted))
}

/// Why a file has no cases to try.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CasesError {
    /// It is not TOML, or has other keys and values than such a file.
    #[error("line {line}: {why}")]
    Form {
        /// Where.
        line: usize,
        /// What is wrong there.
        why: String,
    },
    /// It is written by other rules.
    #[error("it is written for contract {0}, and only {CONTRACT} is known here")]
    Contract(i64),
    /// It names none.
    #[error("it has no case; write one under [[cases]]")]
    None,
    /// A case has no name.
    #[error("the case number {0} has an empty name")]
    Nameless(usize),
    /// Two cases have one name.
    #[error("two cases are called '{0}'")]
    Twice(String),
    /// A case goes against a rule.
    #[error("the case '{case}': {why}")]
    Case {
        /// Which one.
        case: String,
        /// The rule.
        why: String,
    },
}

/// The schema of such a file, as TOML has it.
#[cfg(feature = "schema")]
pub fn schema() -> serde_json::Value {
    of_written::<File>()
}

/// The cases in the `text` of a file.
///
/// # Errors
/// [`CasesError`] with the first thing that is wrong. That the file is written by other rules comes before
/// everything else.
pub fn cases_in(text: &str) -> Result<Vec<Case>, CasesError> {
    let file = toml::from_str::<File>(text);
    let contract = file.as_ref().map(|file| file.contract);
    let contract = contract.or_else(|_| toml::from_str(text).map(|Contract { contract }| contract));
    if let Ok(contract) = contract
        && contract != CONTRACT
    {
        return Err(CasesError::Contract(contract));
    }
    let cases = file.map_err(|error| form(text, &error))?.cases;
    if cases.is_empty() {
        return Err(CasesError::None);
    }
    let mut names = BTreeSet::new();
    for (at, case) in cases.iter().enumerate() {
        if case.name.trim().is_empty() {
            return Err(CasesError::Nameless(at + 1));
        }
        if !names.insert(&case.name) {
            return Err(CasesError::Twice(case.name.clone()));
        }
        case.hold().map_err(|why| CasesError::Case {
            case: case.name.clone(),
            why,
        })?;
    }
    Ok(cases)
}

fn form(text: &str, error: &toml::de::Error) -> CasesError {
    let before = text.bytes().take(error.span().unwrap_or_default().start);
    CasesError::Form {
        line: before.filter(|byte| *byte == b'\n').count() + 1,
        why: error.message().to_owned(),
    }
}

impl Case {
    /// That it goes against no rule that its form does not show.
    fn hold(&self) -> Result<(), String> {
        let is_of_git = |file: &str| {
            file.split('/')
                .any(|part| part.eq_ignore_ascii_case(".git"))
        };
        let is_work = |file: &str| lies_below(file) && !is_of_git(file);
        if let Some(file) = self.files.keys().find(|file| !is_work(file)) {
            return Err(format!(
                "files names '{file}', which is no path of a file from the top of the work"
            ));
        }
        if !(1..=LONGEST).contains(&self.seconds_left) {
            return Err(format!("seconds_left has to be from 1 to {LONGEST}"));
        }
        match (&self.findings, self.outcome) {
            (Some(findings), Outcome::Violated) if findings.is_empty() => {
                return Err(
                    "findings is empty; name one, or leave the key out to compare none".to_owned(),
                );
            }
            (None, _) | (Some(_), Outcome::Violated) => {}
            (Some(_), Outcome::Passed | Outcome::Incomplete | Outcome::Broken | Outcome::Asks) => {
                return Err("findings goes with the outcome 'violated' only".to_owned());
            }
        }
        let mut places = self.findings.iter().flatten();
        if let Some(place) = places.find(|place| place.line == Some(0)) {
            return Err(format!(
                "findings names the line 0 of '{}', and the first line of a file is 1",
                place.file
            ));
        }
        let mut named: BTreeSet<&str> = self.variables.keys().map(String::as_str).collect();
        for service in &self.services {
            if !named.insert(&service.variable) {
                return Err(format!(
                    "the variable {} is given twice, once to a service",
                    service.variable
                ));
            }
            let mut answered = BTreeSet::new();
            for answer in &service.answers {
                answer.hold()?;
                if !answered.insert((&answer.method, &answer.path)) {
                    return Err(format!(
                        "the service of {} has two answers for '{} {}'",
                        service.variable, answer.method, answer.path
                    ));
                }
            }
        }
        Ok(())
    }
}

impl ServiceAnswer {
    fn hold(&self) -> Result<(), String> {
        let is_line = |text: &str| !text.contains(|c: char| c.is_control());
        let is_method = |byte: u8| byte.is_ascii_uppercase() || byte == b'-';
        if self.method.is_empty() || !self.method.bytes().all(is_method) {
            return Err(format!(
                "'{}' is no method of a request, such as GET",
                self.method
            ));
        }
        if !self.path.starts_with('/') || !is_line(&self.path) || self.path.contains(' ') {
            return Err(format!("'{}' is no path of a request", self.path));
        }
        if !(200..=599).contains(&self.status) {
            return Err("status has to be from 200 to 599".to_owned());
        }
        if WITHOUT_BODY.contains(&self.status) && !self.body.is_empty() {
            return Err(format!(
                "an answer with the status {} has no body",
                self.status
            ));
        }
        let is_name = |name: &str| {
            let is_part = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
            !name.is_empty() && name.bytes().all(is_part)
        };
        for (name, value) in &self.headers {
            if !is_name(name) || !is_line(value) {
                return Err(format!("'{name}' is no header of an answer"));
            }
            if OF_THE_SERVICE
                .iter()
                .any(|own| name.eq_ignore_ascii_case(own))
            {
                return Err(format!("the header '{name}' is set by the service itself"));
            }
        }
        Ok(())
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Passed => "passed",
            Self::Violated => "violated",
            Self::Incomplete => "incomplete",
            Self::Broken => "broken",
            Self::Asks => "asks",
        })
    }
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.file)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        write!(f, " ({})", self.rule)
    }
}

#[cfg(test)]
#[path = "cases_tests.rs"]
mod tests;
