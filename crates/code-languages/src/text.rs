//! What stands for a file that no adapter reads: the names in its text. That nothing more is known of it is
//! said by its language, and by no gap. The names may be secrets, so the facts say of which text they are,
//! and with that leave them out of what others are given.

mod kinds;

use std::collections::BTreeSet;

use yw_code_model::digest::Digest;
use yw_code_model::facts::{FileFacts, FileModule, GrammarVersion, MOST_FACTS};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::Lines;
use yw_code_model::reader::Budget;

use crate::adapter::{Capabilities, ExtractError, LanguageAdapter};
use crate::parts::gathering::Gathering;
use crate::parts::limits::{MOST_FILE_BYTES, is_name};
use crate::parts::source::Unread;
pub use kinds::is_program;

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
        let starts = Lines::of(text)?.starts().clone();
        let facts = if is_data(text) {
            Gathering::new()
        } else {
            gather(text, budget)
        };
        // With its ending, so that it is never the module of a source file beside it.
        let parts = path.parts().filter(|part| is_name(part));
        let module = FileModule::Tree(parts.map(str::to_owned).collect());
        let mut facts = facts.finish(self.language(), self.grammar(), module, starts);
        facts.unread = (!facts.words.is_empty()).then(|| Digest::of(text));
        facts.check()?;
        Ok(facts)
    }
}

fn gather(text: &[u8], budget: &dyn Budget) -> Gathering {
    if text.len() > MOST_FILE_BYTES {
        return Gathering::unread(TOO_LARGE);
    }
    let mut words = BTreeSet::new();
    for line in text.split_inclusive(|byte| *byte == b'\n') {
        if budget.stop().is_some() {
            return Gathering::unread(Unread::STOPPED);
        }
        // Bytes that are no UTF-8 end a name, and the names around them are known all the same.
        for name in names(&String::from_utf8_lossy(line)) {
            if !words.contains(name) {
                words.insert(name.to_owned());
            }
        }
    }
    let mut facts = if words.len() > MOST_FACTS {
        Gathering::unread(TOO_MANY)
    } else {
        Gathering::new()
    };
    for word in words.into_iter().take(MOST_FACTS) {
        facts.word(&word);
    }
    facts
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
