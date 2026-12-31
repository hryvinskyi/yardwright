//! TypeScript and JavaScript.
//!
//! Both are read by one adapter, since the trees of their grammars differ in few places. A file is
//! gone through three times. First it is learned what its blocks declare and which variables its
//! functions change where, since a name may stand before its declaration and a value may come into a
//! loop from its end. Then the facts are read, and last the digests are taken.

mod comments;
mod modules;
mod outline;
mod passing;
mod portions;
mod reader;
mod terms;
mod written;

use tree_sitter::Tree;
use yw_code_model::digest::Digester;
use yw_code_model::facts::{FileFacts, FileModule, GrammarVersion, LocalId};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::Lines;
use yw_code_model::reader::Budget;

use crate::adapter::{Capabilities, ExtractError, LanguageAdapter};
use crate::parts::digests::{Digested, digests, found_type, tell_digests};
use crate::parts::gathering::Gathering;
use crate::parts::source::{Source, Unread};
use crate::parts::test_files::is_for_tests;
use crate::parts::trees::TreeParser;
use outline::Outline;
use portions::portion;
use reader::{File, Reader};

pub(crate) use modules::{is_source, module_of};

/// Reads one of the two languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScriptAdapter {
    TypeScript,
    /// Its types stand in comments.
    JavaScript,
}

impl ScriptAdapter {
    /// The version of what is read out of a tree. It changes with every rule that gives a text of the
    /// language other facts.
    const fn rules(self) -> u32 {
        match self {
            Self::TypeScript => 3,
            Self::JavaScript => 2,
        }
    }

    /// The version of the crate that brings the grammar. The numbers of its kinds and states tell of
    /// a change that this text would miss.
    const fn crate_of_grammar(self) -> &'static str {
        match self {
            Self::TypeScript => "tree-sitter-typescript 0.23.2",
            Self::JavaScript => "tree-sitter-javascript 0.25.0",
        }
    }

    const fn endings(self) -> &'static [&'static str] {
        match self {
            Self::TypeScript => &[".ts", ".tsx", ".mts", ".cts"],
            Self::JavaScript => &[".js", ".jsx", ".mjs", ".cjs"],
        }
    }

    /// The grammars, the one of files with elements of a page last.
    fn grammars(self) -> Vec<tree_sitter::Language> {
        match self {
            Self::TypeScript => vec![
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                tree_sitter_typescript::LANGUAGE_TSX.into(),
            ],
            Self::JavaScript => vec![tree_sitter_javascript::LANGUAGE.into()],
        }
    }

    /// In a file of TypeScript without elements `<A>b` is a cast, so the ending decides.
    fn grammar_of(self, path: &RelativePath) -> tree_sitter::Language {
        match self {
            Self::TypeScript if path.file_name().ends_with(".tsx") => {
                tree_sitter_typescript::LANGUAGE_TSX.into()
            }
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        }
    }
}

impl LanguageAdapter for ScriptAdapter {
    fn language(&self) -> Language {
        match self {
            Self::TypeScript => Language::typescript(),
            Self::JavaScript => Language::javascript(),
        }
    }

    fn grammar(&self) -> GrammarVersion {
        let sizes = self.grammars().into_iter().map(|grammar| {
            let (kinds, states) = (grammar.node_kind_count(), grammar.parse_state_count());
            format!("{kinds} kinds, {states} states, ")
        });
        let sizes: String = sizes.collect();
        let name = self.crate_of_grammar();
        GrammarVersion(format!("{name}, {sizes}rules {}", self.rules()))
    }

    fn reads(&self, path: &RelativePath) -> bool {
        let name = path.file_name();
        self.endings().iter().any(|ending| name.ends_with(ending))
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            calls: true,
            types: true,
            narrowing: true,
            conditions: false,
        }
    }

    fn extract(
        &self,
        path: &RelativePath,
        text: &[u8],
        budget: &dyn Budget,
    ) -> Result<FileFacts, ExtractError> {
        let lines = Lines::of(text)?;
        let starts = lines.starts().clone();
        let mut parser = TreeParser::new(&self.grammar_of(path))?;
        let module = module_of(path);
        let read = Source::read(text, lines).and_then(|source| {
            let tree = parser.parse(source.all(), budget);
            let tree = tree.ok_or(Unread::STOPPED)?;
            self.gather(&tree, path, &module, &source, budget)
                .ok_or(Unread::STOPPED)
        });
        let facts = read.unwrap_or_else(Gathering::unread);
        let module = FileModule::Tree(module);
        let facts = facts.finish(self.language(), self.grammar(), module, starts);
        facts.check()?;
        Ok(facts)
    }
}

impl ScriptAdapter {
    /// The facts of a tree. None when the budget ended first.
    fn gather(
        self,
        tree: &Tree,
        path: &RelativePath,
        module: &[String],
        source: &Source<'_>,
        budget: &dyn Budget,
    ) -> Option<Gathering> {
        let root = tree.root_node();
        let directory = path.directory();
        let file = File {
            module,
            directory: &directory,
            hears: self == Self::JavaScript,
            is_test: is_for_tests(path),
        };
        let outline = Outline::read(root, source, &directory, file.hears, budget)?;
        let (mut facts, nodes, marked) = Reader::new(source, &outline, budget, file).read(root)?;
        let digested = digests(
            root,
            source.all(),
            &|node, field, above| portion(node, field, above, &marked),
            budget,
        )?;
        for (id, own) in (0..).zip(&nodes) {
            let found = own.iter().filter_map(|node| digested.get(node).copied());
            if let Some(own) = facts.declaration(LocalId(id)) {
                tell_digests(own, together(found), &found_type(own));
            }
        }
        Some(facts)
    }
}

/// The digests of a declaration that is written in several parts.
fn together(mut parts: impl Iterator<Item = Digested>) -> Option<Digested> {
    let first = parts.next()?;
    Some(parts.fold(first, |own, part| {
        let both = |one: &[u8], other: &[u8]| {
            let mut digester = Digester::new();
            digester.part(one);
            digester.part(other);
            digester.finish()
        };
        Digested {
            signature: both(own.signature.as_bytes(), part.signature.as_bytes()),
            body: both(own.body.as_bytes(), part.body.as_bytes()),
            tokens: own.tokens.saturating_add(part.tokens),
        }
    }))
}
