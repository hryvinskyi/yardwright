//! What a repository counts, as its file says.

use std::collections::BTreeSet;

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use regex::bytes::{Regex, RegexBuilder};
use serde::Deserialize;
use thiserror::Error;

use super::RatchetError;

/// Why the file does not say what is counted.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RulesError {
    /// It is not UTF-8.
    #[error("the file is not UTF-8")]
    NotText,
    /// It is not the table it should be.
    #[error("{0}")]
    Form(String),
    /// Two counts have one name.
    #[error("two counts are called '{0}'")]
    SameName(String),
    /// A count names no file.
    #[error("'{0}' names no files to count in")]
    NoFiles(String),
    /// A pattern of files is none.
    #[error("'{name}' has files that are no pattern: {reason}")]
    Files {
        /// The count.
        name: String,
        /// What is wrong with the pattern.
        reason: String,
    },
    /// A count says neither what it counts nor what it adds up, or both.
    #[error("'{0}' takes one of match, which is counted, and sum, whose numbers are added up")]
    OneOf(String),
    /// What is looked for is no regular expression.
    #[error("'{name}' looks for what is no regular expression: {reason}")]
    Pattern {
        /// The count.
        name: String,
        /// What is wrong with it.
        reason: String,
    },
    /// What is looked for is found where nothing is.
    #[error("'{0}' looks for what also fits an empty text, so it would count every place")]
    Empty(String),
    /// A sum does not say where its number is.
    #[error("the sum of '{0}' has one group in parentheses, around the number")]
    NoNumber(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    count: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    files: Vec<String>,
    r#match: Option<String>,
    sum: Option<String>,
    instead: Option<String>,
}

/// Everything that is counted, in the order of the file.
#[derive(Default)]
pub struct Rules {
    pub counts: Vec<Count>,
}

impl Rules {
    /// Those of a file with this `content`; none without a file.
    ///
    /// # Errors
    /// [`RulesError`] naming the first rule broken.
    pub fn read(content: Option<&[u8]>) -> Result<Self, RulesError> {
        let Some(content) = content else {
            return Ok(Self::default());
        };
        let text = std::str::from_utf8(content).map_err(|_| RulesError::NotText)?;
        let file: File = toml::from_str(text)
            .map_err(|error| RulesError::Form(error.to_string().trim_end().to_owned()))?;
        let mut names = BTreeSet::new();
        for row in &file.count {
            if !names.insert(row.name.as_str()) {
                return Err(RulesError::SameName(row.name.clone()));
            }
        }
        let counts = file.count.into_iter().map(Count::read);
        Ok(Self {
            counts: counts.collect::<Result<_, _>>()?,
        })
    }

    /// These, and those of `others` whose names are not among them.
    pub fn with_new_of(mut self, others: Self) -> Self {
        let names: BTreeSet<String> = self.counts.iter().map(|count| count.name.clone()).collect();
        let new = others.counts.into_iter();
        self.counts
            .extend(new.filter(|count| !names.contains(&count.name)));
        self
    }
}

/// One thing that is counted.
pub struct Count {
    pub name: String,
    pub instead: Option<String>,
    files: GlobSet,
    looks_for: LooksFor,
}

enum LooksFor {
    /// Every place that fits is one.
    Places(Regex),
    /// Every place that fits has a number in its group.
    Numbers(Regex),
}

impl Count {
    fn read(row: Row) -> Result<Self, RulesError> {
        let Row {
            name,
            files,
            r#match,
            sum,
            instead,
        } = row;
        if files.is_empty() {
            return Err(RulesError::NoFiles(name));
        }
        let files = globs(&files).map_err(|error| RulesError::Files {
            name: name.clone(),
            reason: error.to_string(),
        })?;
        let looks_for = match (r#match, sum) {
            (Some(places), None) => LooksFor::Places(pattern(&name, &places)?),
            (None, Some(numbers)) => {
                let numbers = pattern(&name, &numbers)?;
                if numbers.captures_len() != 2 {
                    return Err(RulesError::NoNumber(name));
                }
                LooksFor::Numbers(numbers)
            }
            (None, None) | (Some(_), Some(_)) => return Err(RulesError::OneOf(name)),
        };
        Ok(Self {
            name,
            instead,
            files,
            looks_for,
        })
    }

    /// Whether `file` is one of those counted in.
    pub fn is_in(&self, file: &str) -> bool {
        self.files.is_match(file)
    }

    /// The count in `file`, which holds `content`.
    ///
    /// # Errors
    /// [`RatchetError::NotANumber`] when a number to add up is none.
    pub fn of(&self, file: &str, content: &[u8]) -> Result<i64, RatchetError> {
        let numbers = match &self.looks_for {
            LooksFor::Places(places) => {
                return Ok(places.find_iter(content).map(|_| 1).sum());
            }
            LooksFor::Numbers(numbers) => numbers,
        };
        let mut sum: i64 = 0;
        for found in numbers.captures_iter(content) {
            let found = found.get(1).map_or(&b""[..], |number| number.as_bytes());
            let number: Option<u32> = std::str::from_utf8(found)
                .ok()
                .and_then(|number| number.parse().ok());
            let number = number.ok_or_else(|| RatchetError::NotANumber {
                count: self.name.clone(),
                file: file.to_owned(),
                found: String::from_utf8_lossy(found).into_owned(),
            })?;
            sum += i64::from(number);
        }
        Ok(sum)
    }
}

fn globs(files: &[String]) -> Result<GlobSet, globset::Error> {
    let mut set = GlobSetBuilder::new();
    for glob in files {
        set.add(GlobBuilder::new(glob).literal_separator(true).build()?);
    }
    set.build()
}

fn pattern(name: &str, looked_for: &str) -> Result<Regex, RulesError> {
    let pattern = RegexBuilder::new(looked_for)
        .multi_line(true)
        .crlf(true)
        .build()
        .map_err(|error| RulesError::Pattern {
            name: name.to_owned(),
            reason: error.to_string(),
        })?;
    if pattern.is_match(b"") {
        return Err(RulesError::Empty(name.to_owned()));
    }
    Ok(pattern)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(rows: &str) -> RulesError {
        Rules::read(Some(rows.as_bytes())).err().unwrap()
    }

    #[test]
    fn a_count_that_would_count_nothing_or_everything_is_refused() {
        let named = |rest: &str| format!("[[count]]\nname = 'a'\n{rest}");
        let name = || "a".to_owned();
        assert_eq!(
            refusal(&named("files = []\nmatch = 'x'")),
            RulesError::NoFiles(name())
        );
        assert_eq!(refusal(&named("files = ['*']")), RulesError::OneOf(name()));
        assert_eq!(
            refusal(&named("files = ['*']\nmatch = 'x'\nsum = '(1)'")),
            RulesError::OneOf(name())
        );
        assert_eq!(
            refusal(&named("files = ['*']\nmatch = 'x*'")),
            RulesError::Empty(name())
        );
        assert_eq!(
            refusal(&named("files = ['*']\nsum = 'count: \\d+'")),
            RulesError::NoNumber(name())
        );
    }

    #[test]
    fn two_counts_of_one_name_are_refused_since_one_would_stand_for_the_other() {
        let row = "[[count]]\nname = 'a'\nfiles = ['*']\nmatch = 'x'\n";
        assert_eq!(
            refusal(&row.repeat(2)),
            RulesError::SameName("a".to_owned())
        );
    }

    #[test]
    fn a_number_that_cannot_be_added_up_is_refused_rather_than_left_out() {
        let rows = "[[count]]\nname = 'a'\nfiles = ['*']\nsum = 'count: (\\S+)'";
        let rules = Rules::read(Some(rows.as_bytes())).unwrap();
        let count = &rules.counts[0];
        assert_eq!(count.of("f", b"count: 2\r\ncount: 40\r\n").unwrap(), 42);
        assert!(matches!(
            count.of("f", b"count: many"),
            Err(RatchetError::NotANumber { .. })
        ));
    }
}
