//! Python.
//!
//! A file is gone through three times. First it is learned which names each block binds, since a name
//! that a function gives a value anywhere is its own in all of it. Then the facts are read, and last
//! the digests are taken.

mod outline;
mod portions;
mod reader;
mod standing;
mod terms;
mod written;

use tree_sitter::Tree;
use yw_code_model::facts::{FileFacts, FileModule, GrammarVersion, LocalId};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::Lines;
use yw_code_model::reader::Budget;

use crate::adapter::{Capabilities, ExtractError, LanguageAdapter};
use crate::parts::digests::{digests, found_type, tell_digests};
use crate::parts::gathering::Gathering;
use crate::parts::source::{Source, Unread};
use crate::parts::test_files::is_for_tests;
use crate::parts::trees::TreeParser;
use outline::Outline;
use reader::Reader;
use written::File;

/// The version of the crate that brings the grammar. The numbers of its kinds and states tell of a
/// change that this text would miss.
const GRAMMAR: &str = "tree-sitter-python 0.25.0";

/// The version of what is read out of a tree. It changes with every rule that gives a text other
/// facts.
const RULES: u32 = 3;

/// Reads Python. A stub file is not read: it says again what the file beside it declares, and each
/// name would then lead to both.
pub(crate) struct PythonAdapter;

impl LanguageAdapter for PythonAdapter {
    fn language(&self) -> Language {
        Language::python()
    }

    fn grammar(&self) -> GrammarVersion {
        let grammar = tree_sitter::Language::from(tree_sitter_python::LANGUAGE);
        let (kinds, states) = (grammar.node_kind_count(), grammar.parse_state_count());
        GrammarVersion(format!(
            "{GRAMMAR}, {kinds} kinds, {states} states, rules {RULES}"
        ))
    }

    fn reads(&self, path: &RelativePath) -> bool {
        let name = path.file_name();
        name.ends_with(".py") || name.ends_with(".pyw")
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
        let mut parser = TreeParser::new(&tree_sitter_python::LANGUAGE.into())?;
        let file = File::of(path, is_for_tests(path) || is_named_for_tests(path));
        let read = Source::read(text, lines).and_then(|source| {
            let tree = parser.parse(source.all(), budget);
            let tree = tree.ok_or(Unread::STOPPED)?;
            gather(&tree, &file, &source, &mut parser, budget).ok_or(Unread::STOPPED)
        });
        let facts = read.unwrap_or_else(Gathering::unread);
        let module = FileModule::Tree(file.module);
        let facts = facts.finish(self.language(), self.grammar(), module, starts);
        facts.check()?;
        Ok(facts)
    }
}

/// The facts of a tree. None when the budget ended first.
fn gather(
    tree: &Tree,
    file: &File,
    source: &Source<'_>,
    parser: &mut TreeParser,
    budget: &dyn Budget,
) -> Option<Gathering> {
    let root = tree.root_node();
    let outline = Outline::read(root, source, file, budget)?;
    let reader = Reader::new(source, &outline, file, parser, budget);
    let (mut facts, told) = reader.read(root)?;

    let digested = digests(
        root,
        source.all(),
        &|node, field, above| portions::portion(node, field, above, &told.marks),
        budget,
    )?;
    for (id, own) in (0..).zip(&told.declarations) {
        if let Some(declaration) = facts.declaration(LocalId(id)) {
            let found = own.nodes.iter().filter_map(|node| digested.get(node));
            let found = portions::together(found.copied());
            let found = found.map(|found| portions::shaped(found, declaration, &outline.shape));
            let more = [own.more.clone(), found_type(declaration)].concat();
            tell_digests(declaration, found, &more);
        }
    }
    Some(facts)
}

/// Whether a file holds tests by the names that Python gives to its files.
fn is_named_for_tests(path: &RelativePath) -> bool {
    let name = path.file_name();
    let stem = name
        .strip_suffix(".py")
        .or_else(|| name.strip_suffix(".pyw"));
    stem.is_some_and(|stem| stem.ends_with("_test") || stem == "conftest")
}
