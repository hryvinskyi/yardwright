//! The adapters of the languages as what the store asks for facts.

use yw_code_languages::Languages;
use yw_code_model::facts::{FactsVersion, FileFacts};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Language, RelativePath};
use yw_code_store::{ExtractError, Extractor, Versions};

use crate::asking::Unlimited;

/// The adapters of the languages, and what stands for a file that none of them reads.
pub(crate) struct Adapters<'a>(pub(crate) &'a Languages);

impl Extractor for Adapters<'_> {
    fn versions(&self) -> Versions {
        let languages = self.0.census().languages.into_iter();
        let text = self.0.text();
        Versions {
            facts: FactsVersion::CURRENT,
            grammars: languages
                .map(|entry| (entry.language, entry.grammar))
                .chain([(text.language(), text.grammar())])
                .collect(),
        }
    }

    fn extract(
        &self,
        path: &RelativePath,
        language: &Language,
        bytes: &[u8],
    ) -> Result<FileFacts, ExtractError> {
        let adapter = self
            .0
            .of(path)
            .or_else(|| Some(self.0.text()))
            .filter(|adapter| adapter.language() == *language)
            .ok_or_else(|| format!("nothing reads {path} as {language}"))?;
        // The facts are kept for every later question, so no question may end the reading of a file.
        Ok(adapter.extract(path, bytes, &Unlimited)?)
    }
}

/// Why a definition may stand in a file that its facts do not name; none when the file was read whole.
pub(crate) fn unread_part(facts: &FileFacts) -> Option<&'static str> {
    for gap in &facts.gaps {
        match gap.reason {
            GapReason::GrammarError => return Some("syntax_error"),
            GapReason::FileTooLarge => return Some("too_large"),
            GapReason::TooManyFacts => return Some("too_many_facts"),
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
            | GapReason::AdapterFailed
            | GapReason::AdapterSilent
            | GapReason::VersionUnknown
            | GapReason::BaseMoved
            | GapReason::NoSnapshot
            | GapReason::TextUnavailable
            | GapReason::Restricted
            | GapReason::OperationsUnread
            | GapReason::Other => {}
        }
    }
    None
}
