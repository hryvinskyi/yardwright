//! Judges whether each source file of the work names an allowed licence at its beginning, by a line
//! with `SPDX-License-Identifier:`.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

use std::io::{BufRead as _, BufReader, Read as _};

use serde::Deserialize;
use yw_extension_kit::{Finding, SettingKind, SettingRule, Unjudged, Verdict, Work, WorkFile};

/// Its version. When it judges the same work otherwise than before, it is another one.
pub const VERSION: &str = "1.0.0";

/// A list of texts that has to be there.
const TEXTS: SettingRule = SettingRule {
    r#type: SettingKind::Texts,
    required: true,
};

/// The settings that it takes.
pub const SETTINGS: [(&str, SettingRule); 2] = [("allow", TEXTS), ("endings", TEXTS)];

/// What a line says before the licence.
const MARK: &str = "SPDX-License-Identifier:";

/// How many lines of a file are looked at.
const LINES: usize = 10;

/// How much of a file is read for them, in bytes, however long the lines are.
const LONGEST: u64 = 64 * 1024;

/// What the check calls the rule.
const RULE: &str = "licence-header";

/// What the check is set to.
#[derive(Deserialize)]
struct Allowed {
    /// The licences, each as a file has to name it.
    allow: Vec<String>,
    /// What the names of the files that are looked at end with.
    endings: Vec<String>,
}

/// Judges the work.
///
/// # Errors
/// [`Unjudged`] when a file cannot be looked at, or the settings are others.
pub fn judge(work: &Work<'_>) -> Result<Verdict, Unjudged> {
    let set: Allowed = work.settings()?;
    let is_source = |file: &WorkFile<'_>| set.endings.iter().any(|ending| file.ends_with(ending));
    let mut looked_at = 0_usize;
    let mut findings = Vec::new();
    for file in work.files().filter(is_source) {
        looked_at += 1;
        for (line, text) in faults(&beginning(&file)?, &set.allow) {
            findings.push(Finding {
                file: file.name()?.to_owned(),
                line,
                rule: RULE.to_owned(),
                text,
            });
        }
    }
    if looked_at == 0 {
        let endings = set.endings.join(", ");
        let reason = format!("No file of the work ends with what is set as 'endings': {endings}.");
        return Ok(Verdict::Incomplete(reason));
    }
    let covered = format!(
        "files that end with {}: {looked_at}",
        set.endings.join(", ")
    );
    Ok(if findings.is_empty() {
        Verdict::Passed { covered }
    } else {
        Verdict::Violated { covered, findings }
    })
}

/// The lines at the beginning of `file` that are looked at.
fn beginning(file: &WorkFile<'_>) -> Result<Vec<String>, Unjudged> {
    let lines = BufReader::new(file.open()?.take(LONGEST)).split(b'\n');
    let mut read = Vec::new();
    for line in lines.take(LINES) {
        read.push(String::from_utf8_lossy(&line?).into_owned());
    }
    Ok(read)
}

/// What is wrong with a file that begins with these `lines`, and in which line, counted from 1.
fn faults(lines: &[String], allow: &[String]) -> Vec<(Option<u32>, String)> {
    let allowed = allow.join(", ");
    let named = (1_u32..).zip(lines);
    let named: Vec<_> = named
        .filter_map(|(number, line)| Some((number, licence(line)?)))
        .collect();
    if named.is_empty() {
        let text = format!("The first {LINES} lines name no licence. Allowed: {allowed}.");
        return vec![(None, text)];
    }
    let refused = named
        .into_iter()
        .filter(|(_, licence)| !allow.contains(licence));
    refused
        .map(|(line, licence)| {
            let text = format!("The licence '{licence}' is not allowed. Allowed: {allowed}.");
            (Some(line), text)
        })
        .collect()
}

/// The licence that a `line` names, if any: all that stands after the mark, without what closes a
/// comment there. So an expression of several licences is one that has to be allowed as a whole.
fn licence(line: &str) -> Option<String> {
    let (_, after) = line.split_once(MARK)?;
    let says_nothing = |word: &&str| !word.contains(char::is_alphanumeric) && *word != ")";
    let mut words: Vec<&str> = after.split_whitespace().collect();
    while words.last().is_some_and(says_nothing) {
        words.pop();
    }
    let whole = words.join(" ");
    let is_of_a_comment = |letter: char| !letter.is_alphanumeric() && !matches!(letter, ')' | '+');
    let licence = whole.trim_end_matches(is_of_a_comment);
    (!licence.is_empty()).then(|| licence.to_owned())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
