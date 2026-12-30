//! Rust.
//!
//! A file is gone through four times. First it is learned what it declares and imports, since a name may
//! stand before its declaration. Then the arguments of macros are parsed that are known to be
//! expressions. Then the facts are read, and last the digests are taken.

mod fragments;
mod imports;
mod library;
mod lookup;
mod outline;
mod place;
mod portions;
mod reader;
mod standing;
mod terms;
mod written;

use std::cell::OnceCell;

use tree_sitter::Tree;
use yw_code_model::facts::{FileFacts, FileModule, GrammarVersion, LocalId};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::Lines;
use yw_code_model::reader::Budget;

use crate::adapter::{Capabilities, ExtractError, LanguageAdapter};
use crate::parts::digests::digests;
use crate::parts::gathering::Gathering;
use crate::parts::source::{Source, Unread};
use crate::parts::test_files::is_for_tests;
use crate::parts::trees::TreeParser;
use fragments::{DEEPEST, Fragments, Parsed, parse};
use lookup::Lookup;
use outline::Outline;
use place::FilePlace;
use portions::portion;
use reader::Reader;

/// The version of the crate that brings the grammar. The numbers of its kinds and states tell of a
/// change that this text would miss.
const GRAMMAR: &str = "tree-sitter-rust 0.24.2";

/// The version of what is read out of a tree. It changes with every rule that gives a text other
/// facts.
const RULES: u32 = 2;

/// Reads Rust.
pub(crate) struct RustAdapter;

impl LanguageAdapter for RustAdapter {
    fn language(&self) -> Language {
        Language::rust()
    }

    fn grammar(&self) -> GrammarVersion {
        let grammar = tree_sitter::Language::from(tree_sitter_rust::LANGUAGE);
        let (kinds, states) = (grammar.node_kind_count(), grammar.parse_state_count());
        GrammarVersion(format!(
            "{GRAMMAR}, {kinds} kinds, {states} states, rules {RULES}"
        ))
    }

    fn reads(&self, path: &RelativePath) -> bool {
        path.file_name().ends_with(".rs")
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            calls: true,
            types: true,
            narrowing: false,
            conditions: true,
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
        let place = FilePlace::of(path);
        let module = FileModule::Tree(place.module.clone());
        let mut parser = TreeParser::new(&tree_sitter_rust::LANGUAGE.into())?;
        let read = Source::read(text, lines).and_then(|source| {
            let tree = parser.parse(source.all(), budget);
            let tree = tree.ok_or(Unread::STOPPED)?;
            let is_test = is_for_tests(path) || is_module_for_tests(path.file_name());
            let facts = gather(&tree, place, is_test, &source, &mut parser, budget);
            facts.ok_or(Unread::STOPPED)
        });
        let facts = read.unwrap_or_else(Gathering::unread);
        let facts = facts.finish(self.language(), self.grammar(), module, starts);
        facts.check()?;
        Ok(facts)
    }
}

/// The facts of a tree. None when the budget ended first.
fn gather(
    tree: &Tree,
    place: FilePlace,
    is_test: bool,
    source: &Source<'_>,
    parser: &mut TreeParser,
    budget: &dyn Budget,
) -> Option<Gathering> {
    let root = tree.root_node();
    // The trees of the arguments of macros, those inside others in a level of their own.
    let levels: [OnceCell<Vec<Parsed>>; DEEPEST] = std::array::from_fn(|_| OnceCell::new());
    let mut fragments = Fragments::default();
    let mut outline = Outline::new(place);
    if !outline.read(root, 0, source, budget) {
        return None;
    }
    for level in &levels {
        let calls = std::mem::take(&mut outline.macro_calls);
        let parsed = parse(&calls, &outline, parser, source, budget)?;
        if parsed.is_empty() {
            break;
        }
        for (list, scope) in fragments.add(level.get_or_init(|| parsed)) {
            if !outline.read(list, scope, source, budget) {
                return None;
            }
        }
    }
    outline.close();

    let lookup = Lookup::new(&outline);
    let reader = Reader::new(source, lookup, &fragments, budget, is_test);
    let (mut facts, nodes) = reader.read(root)?;

    let mut digested = digests(root, source.all(), &portion, budget)?;
    for list in fragments.lists() {
        digested.extend(digests(list, source.all(), &portion, budget)?);
    }
    for (id, node) in (0..).zip(nodes) {
        if let (Some(own), Some(found)) = (facts.declaration(LocalId(id)), digested.get(&node)) {
            own.signature = found.signature;
            own.body = found.body;
            own.tokens = found.tokens;
        }
    }
    Some(facts)
}

/// Whether a file holds tests by the names that Rust gives to modules.
fn is_module_for_tests(file_name: &str) -> bool {
    let stem = file_name.strip_suffix(".rs").unwrap_or(file_name);
    stem == "tests" || stem.ends_with("_tests")
}
