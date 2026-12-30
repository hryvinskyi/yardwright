//! What stands for a file that no adapter reads: the names in its text. That nothing more is known of it is
//! said by its language, and by no gap. Of the value of a secret no name is told, and a gap says so.

mod carried;
mod configuration;
mod entries;
mod kinds;
mod lines;
mod names;
mod programs;
mod secrets;
mod settings;

use std::collections::BTreeSet;

use yw_code_model::facts::{FileFacts, FileModule, GrammarVersion, MOST_FACTS};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::{Lines, Site, Span};
use yw_code_model::reader::Budget;

use crate::adapter::{Capabilities, ExtractError, LanguageAdapter};
use crate::parts::gathering::Gathering;
use crate::parts::limits::{MOST_FILE_BYTES, is_name};
use crate::parts::source::Unread;
use entries::Entries;
use kinds::Kind;
pub use kinds::is_program;
use secrets::Secrets;

/// How many bytes at the beginning of a file tell whether it is data.
pub const TELLING_BYTES: usize = 8_000;

/// Raised with every change by which another word would be found.
const RULES: u32 = 3;

const TOO_LARGE: Unread = Unread {
    reason: GapReason::FileTooLarge,
    detail: "a file is read up to a size of 2 MiB",
};

const TOO_MANY: Unread = Unread {
    reason: GapReason::TooManyFacts,
    detail: "the file holds more names than are kept of one file",
};

/// Whether a file is data rather than text, by its beginning.
pub fn is_data(bytes: &[u8]) -> bool {
    bytes.iter().take(TELLING_BYTES).any(|byte| *byte == 0)
}

/// Stands for every file that no other adapter reads.
pub struct TextAdapter;

impl LanguageAdapter for TextAdapter {
    fn language(&self) -> Language {
        Language::text()
    }

    fn grammar(&self) -> GrammarVersion {
        GrammarVersion(format!("names, rules {RULES}"))
    }

    fn reads(&self, _path: &RelativePath) -> bool {
        true
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn extract(
        &self,
        path: &RelativePath,
        text: &[u8],
        budget: &dyn Budget,
    ) -> Result<FileFacts, ExtractError> {
        let lines = Lines::of(text)?;
        let starts = lines.starts().clone();
        let facts = if is_data(text) {
            Gathering::new()
        } else {
            gather(text, Kind::of(path.file_name()), &lines, budget)
        };
        // With its ending, so that it is never the module of a source file beside it.
        let parts = path.parts().filter(|part| is_name(part));
        let module = FileModule::Tree(parts.map(str::to_owned).collect());
        let facts = facts.finish(self.language(), self.grammar(), module, starts);
        facts.check()?;
        Ok(facts)
    }
}

fn gather(text: &[u8], kind: Kind, lines: &Lines<'_>, budget: &dyn Budget) -> Gathering {
    if text.len() > MOST_FILE_BYTES {
        return Gathering::unread(TOO_LARGE);
    }
    let rows = || text.split_inclusive(|byte| *byte == b'\n');
    // A name may stand behind the value that it tells about.
    let mut entries = Entries::of(kind);
    for line in rows() {
        if budget.stop().is_some() {
            return Gathering::unread(Unread::STOPPED);
        }
        entries.read(row(&String::from_utf8_lossy(line)));
    }
    let mut words = BTreeSet::new();
    let mut secrets = Secrets::of(kind, entries.finish());
    let mut first_secret = None;
    let mut start = 0;
    for line in rows() {
        if budget.stop().is_some() {
            return Gathering::unread(Unread::STOPPED);
        }
        // Bytes that are no UTF-8 end a name, and the names around them are known all the same.
        let read = String::from_utf8_lossy(line);
        let told = secrets.read(row(&read));
        for name in names(told.text) {
            if !words.contains(name) {
                words.insert(name.to_owned());
            }
        }
        if told.is_first && first_secret.is_none() {
            first_secret = site_of(line, start, lines);
        }
        start += line.len();
    }
    let mut facts = if words.len() > MOST_FACTS {
        Gathering::unread(TOO_MANY)
    } else {
        Gathering::new()
    };
    if let Some(site) = first_secret {
        let detail = match secrets.count {
            1 => "1 value is not told, because it is a private key or its name speaks of a secret"
                .to_owned(),
            many => format!(
                "{many} values are not told, because they are private keys or their names speak of \
                 secrets"
            ),
        };
        facts.gap(GapReason::TextUnavailable, site, Some(&detail));
    }
    for word in words.into_iter().take(MOST_FACTS) {
        facts.word(&word);
    }
    facts
}

/// A line without its end.
fn row(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

/// Where the text of a line stands that begins at this offset. Of one that is no UTF-8 it may be known only
/// where its first letter of one byte does.
fn site_of(line: &[u8], start: usize, lines: &Lines<'_>) -> Option<Site> {
    let text = line.trim_ascii();
    let blank = line.len() - line.trim_ascii_start().len();
    let end = u32::try_from(start + blank + text.len()).ok()?;
    let at = |offset: usize| {
        let start = u32::try_from(start + blank + offset).ok()?;
        lines.site(Span { start, end })
    };
    at(0).or_else(|| at(text.iter().position(u8::is_ascii)?))
}

/// The names in a line. Some languages have the sign `$` in a name and others put it before the name,
/// so a name with the sign is told with it and without it.
fn names(line: &str) -> impl Iterator<Item = &str> {
    let is_part = |letter: char| letter.is_alphanumeric() || letter == '_' || letter == '$';
    line.split(move |letter| !is_part(letter))
        .flat_map(|run| {
            let parts = run.split('$').filter(move |part| *part != run);
            std::iter::once(run).chain(parts)
        })
        .filter(|word| is_name(word) && !word.starts_with(|first: char| first.is_ascii_digit()))
}
