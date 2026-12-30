//! The languages and the ecosystems that can be read.

use yw_code_model::facts::GrammarVersion;
use yw_code_model::names::{Ecosystem, Language, RelativePath};

use crate::adapter::{Capabilities, LanguageAdapter};
use crate::interfaces::{AsyncApiReader, InterfaceReader, OpenApiReader};
use crate::manifests::{CargoReader, ComposerReader, ManifestReader, NpmReader, PythonReader};
use crate::php::PhpAdapter;
use crate::python::PythonAdapter;
use crate::rust::RustAdapter;
use crate::text::TextAdapter;
use crate::typescript::ScriptAdapter;

/// The adapters of languages, and the readers of manifests and of documents that describe interfaces.
#[derive(Default)]
pub struct Languages {
    adapters: Vec<Box<dyn LanguageAdapter>>,
    manifests: Vec<Box<dyn ManifestReader>>,
    interfaces: Vec<Box<dyn InterfaceReader>>,
}

/// One language that can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageEntry {
    /// The language.
    pub language: Language,
    /// The version of its grammar and of its adapter.
    pub grammar: GrammarVersion,
    /// What its facts can state.
    pub capabilities: Capabilities,
}

/// Everything that can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Census {
    /// The languages, by name.
    pub languages: Vec<LanguageEntry>,
    /// The ecosystems, by name.
    pub ecosystems: Vec<Ecosystem>,
}

impl Languages {
    /// None at all.
    pub fn none() -> Self {
        Self::default()
    }

    /// Those that this crate brings.
    pub fn standard() -> Self {
        Self::none()
            .with(Box::new(RustAdapter))
            .with(Box::new(PhpAdapter))
            .with(Box::new(PythonAdapter))
            .with(Box::new(ScriptAdapter::TypeScript))
            .with(Box::new(ScriptAdapter::JavaScript))
            .with_manifests(Box::new(CargoReader))
            .with_manifests(Box::new(ComposerReader))
            .with_manifests(Box::new(NpmReader))
            .with_manifests(Box::new(PythonReader))
            .with_interfaces(Box::new(OpenApiReader))
            .with_interfaces(Box::new(AsyncApiReader))
    }

    /// The same with one more language. Of two adapters that read a file the later one is asked.
    #[must_use]
    pub fn with(mut self, adapter: Box<dyn LanguageAdapter>) -> Self {
        self.adapters.push(adapter);
        self
    }

    /// The same with another adapter for a language, made of the one that reads it so far, if there is one.
    /// The two never stand beside each other, so that a language has one version of its grammar.
    #[must_use]
    pub fn replacing(
        mut self,
        language: &Language,
        make: impl FnOnce(Option<Box<dyn LanguageAdapter>>) -> Box<dyn LanguageAdapter>,
    ) -> Self {
        let known = self
            .adapters
            .iter()
            .rposition(|adapter| adapter.language() == *language);
        let known = known.map(|place| self.adapters.remove(place));
        self.with(make(known))
    }

    /// The same with one more ecosystem.
    #[must_use]
    pub fn with_manifests(mut self, reader: Box<dyn ManifestReader>) -> Self {
        self.manifests.push(reader);
        self
    }

    /// The same with one more kind of document. Of two readers that read a file the later one is
    /// asked.
    #[must_use]
    pub fn with_interfaces(mut self, reader: Box<dyn InterfaceReader>) -> Self {
        self.interfaces.push(reader);
        self
    }

    /// The adapter that reads a file; none when its language is not known.
    pub fn of(&self, path: &RelativePath) -> Option<&dyn LanguageAdapter> {
        self.adapters
            .iter()
            .rev()
            .find(|adapter| adapter.reads(path))
            .map(AsRef::as_ref)
    }

    /// What stands for a file that no adapter reads. It is no language of [`Self::of`] or of
    /// [`Self::census`], since it tells the names in a text and nothing of what they are.
    pub fn text(&self) -> &dyn LanguageAdapter {
        &TextAdapter
    }

    /// The readers of manifests, each of an ecosystem.
    pub fn manifests(&self) -> impl Iterator<Item = &dyn ManifestReader> {
        self.manifests.iter().map(AsRef::as_ref)
    }

    /// The reader of a file that describes an interface; none when it is no such document.
    pub fn interfaces_of(&self, path: &RelativePath) -> Option<&dyn InterfaceReader> {
        self.interfaces
            .iter()
            .rev()
            .find(|reader| reader.reads(path.file_name()))
            .map(AsRef::as_ref)
    }

    /// What can be read.
    pub fn census(&self) -> Census {
        let mut languages: Vec<LanguageEntry> = self
            .adapters
            .iter()
            .map(|adapter| LanguageEntry {
                language: adapter.language(),
                grammar: adapter.grammar(),
                capabilities: adapter.capabilities(),
            })
            .collect();
        languages.sort_by(|one, other| one.language.cmp(&other.language));
        let mut ecosystems: Vec<Ecosystem> = self
            .manifests
            .iter()
            .map(|reader| reader.ecosystem())
            .collect();
        ecosystems.sort();
        ecosystems.dedup();
        Census {
            languages,
            ecosystems,
        }
    }
}
