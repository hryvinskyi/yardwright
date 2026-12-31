//! A program outside as the reader of a language.

use std::sync::Arc;

use yw_code_languages::{Capabilities, ExtractError, LanguageAdapter, Languages};
use yw_code_model::adapter::{FetchedFile, FileAsked};
use yw_code_model::digest::Digest;
use yw_code_model::facts::{FileFacts, GrammarVersion};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::Lines;
use yw_code_model::reader::Budget;

use super::Programs;
use crate::ports::{AdapterFault, Program};

/// Reads the files of a language by a program, and by what reads them otherwise once the program gave
/// out.
pub(super) struct ProgramReader {
    programs: Arc<Programs>,
    program: Program,
    language: Language,
    /// What reads the language without the program; none when nothing else does.
    otherwise: Option<Box<dyn LanguageAdapter>>,
    /// Holds the adapter that takes the names out of a text.
    plain: Languages,
}

impl ProgramReader {
    pub(super) fn new(
        programs: Arc<Programs>,
        program: Program,
        language: Language,
        otherwise: Option<Box<dyn LanguageAdapter>>,
    ) -> Self {
        Self {
            programs,
            program,
            language,
            otherwise,
            plain: Languages::none(),
        }
    }

    fn is_out(&self) -> bool {
        self.programs.is_out(self.program.program.id())
    }

    /// What stands for the program once it gave out.
    fn instead(&self) -> &dyn LanguageAdapter {
        match &self.otherwise {
            Some(adapter) => adapter.as_ref(),
            None => self.plain.text(),
        }
    }

    /// The facts that the program states of a file, held to its text.
    fn stated(&self, asked: &FileAsked, bytes: &[u8]) -> Result<FileFacts, AdapterFault> {
        let seen = self.programs.seen();
        let seen = seen.ok_or_else(|| AdapterFault::refused("nothing is read at this moment"))?;
        let fetched = self
            .programs
            .ask(&self.program, &seen, |adapter| adapter.facts(asked))?;
        let FetchedFile {
            path,
            digest,
            facts,
            error,
        } = fetched;
        if path != asked.path.as_str() || digest != asked.digest {
            return Err(AdapterFault::refused(OTHER_VERSION));
        }
        let Some(facts) = facts else {
            let error = error.unwrap_or_else(|| "it gave no facts and no reason".to_owned());
            return Err(AdapterFault::refused(error));
        };
        let mut facts = *facts;
        if facts.language != self.language {
            let detail = format!("it read the file as {}", facts.language);
            return Err(AdapterFault::refused(detail));
        }
        // What the program states is held to the lines of the text and not to those that it states.
        let lines = Lines::of(bytes).map_err(|error| AdapterFault::refused(error.to_string()))?;
        facts.lines = lines.starts().clone();
        facts.grammar = self.program.program.grammar();
        facts.unread = facts.unread.map(|_| asked.digest);
        let checked = facts.check();
        checked.map_err(|error| AdapterFault::refused(format!("its facts are wrong: {error}")))?;
        Ok(facts)
    }

    /// The names in the text, and that nothing else of the file is known. The next question about the
    /// same text gives the same.
    fn plain(
        &self,
        path: &RelativePath,
        text: &[u8],
        budget: &dyn Budget,
        fault: &AdapterFault,
    ) -> Result<FileFacts, ExtractError> {
        let mut facts = self.plain.text().extract(path, text, budget)?;
        facts.language = self.language.clone();
        facts.grammar = self.program.program.grammar();
        facts.gaps.push(Gap {
            detail: Some(shortened(&format!(
                "{}: {fault}",
                self.program.program.id()
            ))),
            ..Gap::new(GapReason::AdapterFailed)
        });
        Ok(facts)
    }
}

/// What is said of an answer that is about another state of the code.
pub(crate) const OTHER_VERSION: &str = "answered for another version";

/// The longest detail of a gap, in characters: of four bytes at most each they fit into what facts may
/// hold.
const MOST_DETAIL: usize = 250;

fn shortened(text: &str) -> String {
    text.chars().take(MOST_DETAIL).collect()
}

impl LanguageAdapter for ProgramReader {
    fn language(&self) -> Language {
        self.language.clone()
    }

    fn grammar(&self) -> GrammarVersion {
        if self.is_out() {
            return self.instead().grammar();
        }
        self.program.program.grammar()
    }

    fn reads(&self, path: &RelativePath) -> bool {
        match &self.otherwise {
            Some(adapter) => adapter.reads(path),
            None => {
                let ending = path.file_name().rsplit_once('.').map(|(_, ending)| ending);
                ending.is_some_and(|ending| self.program.endings.contains(ending)) && !self.is_out()
            }
        }
    }

    fn capabilities(&self) -> Capabilities {
        if self.is_out() {
            return self.instead().capabilities();
        }
        // What a program can state is all that facts can hold; what it does not state is not known.
        Capabilities {
            calls: true,
            types: true,
            narrowing: true,
            conditions: true,
        }
    }

    fn extract(
        &self,
        path: &RelativePath,
        text: &[u8],
        budget: &dyn Budget,
    ) -> Result<FileFacts, ExtractError> {
        if self.is_out() {
            return self.instead().extract(path, text, budget);
        }
        let asked = FileAsked {
            path: path.clone(),
            digest: Digest::of(text),
        };
        match self.stated(&asked, text) {
            Ok(facts) => Ok(facts),
            Err(fault) if fault.ends => Err(ExtractError::Program(fault.to_string())),
            Err(fault) => self.plain(path, text, budget, &fault),
        }
    }
}
