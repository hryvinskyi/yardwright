//! The adapters of the languages as what the store asks for facts.

use yw_code_languages::Languages;
use yw_code_model::facts::{FactsVersion, FileFacts};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Language, RelativePath};
use yw_code_store::{ExtractError, Extractor, Versions};

use crate::asking::Unlimited;

/// The adapters of the languages, and what stands for a file that none of them reads.
pub(crate) struct Adapters<'a> {
    languages: &'a Languages,
    /// The grammars as they were when the work began.
    versions: Versions,
}

impl<'a> Adapters<'a> {
    pub(crate) fn of(languages: &'a Languages) -> Self {
        let known = languages.census().languages.into_iter();
        let text = languages.text();
        let versions = Versions {
            facts: FactsVersion::CURRENT,
            grammars: known
                .map(|entry| (entry.language, entry.grammar))
                .chain([(text.language(), text.grammar())])
                .collect(),
        };
        Self {
            languages,
            versions,
        }
    }
}

impl Extractor for Adapters<'_> {
    fn versions(&self) -> Versions {
        self.versions.clone()
    }

    fn extract(
        &self,
        path: &RelativePath,
        language: &Language,
        bytes: &[u8],
    ) -> Result<FileFacts, ExtractError> {
        let adapter = self
            .languages
            .of(path)
            .or_else(|| Some(self.languages.text()))
            .filter(|adapter| adapter.language() == *language)
            .ok_or_else(|| format!("nothing reads {path} as {language}"))?;
        // The facts are kept for every later question, so no question may end the reading of a file.
        let facts = adapter.extract(path, bytes, &Unlimited)?;
        // A program that read the language may have given out since the work began. What stands in for it
        // is never kept under the program's version.
        if self.versions.grammars.get(language) != Some(&facts.grammar) {
            return Err(format!("something else reads {language} now").into());
        }
        Ok(facts)
    }
}

/// Why a definition may stand in a file that its facts do not name; none when the file was read whole.
pub(crate) fn unread_part(facts: &FileFacts) -> Option<&'static str> {
    for gap in &facts.gaps {
        match gap.reason {
            GapReason::GrammarError => return Some("syntax_error"),
            GapReason::FileTooLarge => return Some("too_large"),
            GapReason::TooManyFacts => return Some("too_many_facts"),
            GapReason::AdapterFailed => return Some("adapter_failed"),
            GapReason::UnknownLanguage
            | GapReason::TermTooLarge
            | GapReason::Conditional
            | GapReason::MacroCall
            | GapReason::DynamicName
            | GapReason::DynamicRegistration
            | GapReason::UnknownReceiver
            | GapReason::UnresolvedName
            | GapReason::MemberNotHere
            | GapReason::NotStated
            | GapReason::ExternalPackage
            | GapReason::SeveralTargets
            | GapReason::TypeCycle
            | GapReason::ConflictingEvidence
            | GapReason::NoSemanticIndex
            | GapReason::AdapterMissing
            | GapReason::AdapterSilent
            | GapReason::VersionUnknown
            | GapReason::BaseMoved
            | GapReason::NoSnapshot
            | GapReason::TextUnavailable
            | GapReason::Restricted
            | GapReason::OperationsUnread
            | GapReason::NamesUnread
            | GapReason::Other => {}
        }
    }
    None
}
