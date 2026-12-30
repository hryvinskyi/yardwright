//! PHP.
//!
//! A file is gone through three times. First it is learned what it declares and imports and which
//! variables its functions change where, since a name may stand before its declaration and a value
//! may come into a loop from its end. Then the facts are read, and last the digests are taken.

mod comments;
mod names;
mod outline;
mod portions;
mod reader;
mod terms;
mod written;

use tree_sitter::Tree;
use yw_code_model::facts::{
    Declaration, FileFacts, FileModule, GrammarVersion, LocalId, SupertypeRole,
};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::Lines;
use yw_code_model::reader::Budget;
use yw_code_model::terms::{Term, TermKind};

use crate::adapter::{Capabilities, ExtractError, LanguageAdapter};
use crate::parts::digests::{Digested, digests, with_types};
use crate::parts::gathering::Gathering;
use crate::parts::source::{Source, Unread};
use crate::parts::terms::is_all_stated;
use crate::parts::test_files::is_for_tests;
use crate::parts::trees::TreeParser;
use outline::Outline;
use portions::portion;
use reader::Reader;

/// The version of the crate that brings the grammar. The numbers of its kinds and states tell of a
/// change that this text would miss.
const GRAMMAR: &str = "tree-sitter-php 0.26.0";

/// The version of what is read out of a tree. It changes with every rule that gives a text other
/// facts.
const RULES: u32 = 1;

/// Reads PHP.
pub(crate) struct PhpAdapter;

impl LanguageAdapter for PhpAdapter {
    fn language(&self) -> Language {
        Language::php()
    }

    fn grammar(&self) -> GrammarVersion {
        let grammar = tree_sitter::Language::from(tree_sitter_php::LANGUAGE_PHP);
        let (kinds, states) = (grammar.node_kind_count(), grammar.parse_state_count());
        GrammarVersion(format!(
            "{GRAMMAR}, {kinds} kinds, {states} states, rules {RULES}"
        ))
    }

    fn reads(&self, path: &RelativePath) -> bool {
        path.file_name().ends_with(".php") || is_template(path)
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
        let mut parser = TreeParser::new(&tree_sitter_php::LANGUAGE_PHP.into())?;
        let read = Source::read(text, lines).and_then(|source| {
            let tree = parser.parse(source.all(), budget);
            let tree = tree.ok_or(Unread::STOPPED)?;
            gather(&tree, path, &source, budget).ok_or(Unread::STOPPED)
        });
        let (facts, module) = read.unwrap_or_else(|why| (Gathering::unread(why), Vec::new()));
        let module = FileModule::Named(module);
        let facts = facts.finish(self.language(), self.grammar(), module, starts);
        facts.check()?;
        Ok(facts)
    }
}

/// The facts of a tree and the namespace that all of them are in. None when the budget ended first.
fn gather(
    tree: &Tree,
    path: &RelativePath,
    source: &Source<'_>,
    budget: &dyn Budget,
) -> Option<(Gathering, Vec<String>)> {
    let root = tree.root_node();
    let declares = !is_template(path);
    let outline = Outline::read(root, source, declares, budget)?;
    let is_test = is_for_tests(path) || is_class_file_for_tests(path);
    let reader = Reader::new(source, &outline, budget, declares, is_test);
    let (mut facts, nodes) = reader.read(root)?;

    let digested = digests(
        root,
        source.all(),
        &|node, field, above| portion(node, field, above, source),
        budget,
    )?;
    let mut spaces: Vec<Vec<String>> = Vec::new();
    for (id, node) in (0..).zip(&nodes) {
        if let Some(own) = facts.declaration(LocalId(id)) {
            let found = node.and_then(|node| digested.get(&node));
            digest(own, found);
            if spaces.last() != Some(&own.module) {
                spaces.push(own.module.clone());
            }
        }
    }
    if declares && spaces.is_empty() {
        let named = outline.spaces.iter().skip(1);
        spaces.extend(named.map(|own| own.path.iter().map(|&part| part.to_owned()).collect()));
    }
    let module = common_beginning(&spaces);
    for (id, _) in (0..).zip(&nodes) {
        if let Some(own) = facts.declaration(LocalId(id)) {
            own.module.drain(..module.len());
        }
    }
    Some((facts, module))
}

/// Gives a declaration the digests of its text. What its users see of it that no token of it tells
/// counts as signature too: types that a comment states or that were found, and the traits whose
/// members a class takes in.
fn digest(own: &mut Declaration, found: Option<&Digested>) {
    if let Some(found) = found {
        own.signature = found.signature;
        own.body = found.body;
        own.tokens = found.tokens;
    }
    let mixed: Vec<Term> = own
        .supertypes
        .iter()
        .filter(|supertype| supertype.role == SupertypeRole::Mixes)
        .map(|supertype| {
            let (path, arguments) = (supertype.path.clone(), Vec::new());
            terms::stated(TermKind::Named { path, arguments }, supertype.site.span)
        })
        .collect();
    let parameters = own.parameters.iter().map(|parameter| &parameter.term);
    let told: Vec<&Term> = parameters
        .chain([&own.result])
        .filter(|term| !is_all_stated(term))
        .chain(&mixed)
        .collect();
    if !told.is_empty() {
        own.signature = with_types(own.signature, told);
    }
}

fn common_beginning(spaces: &[Vec<String>]) -> Vec<String> {
    let mut all = spaces.iter();
    let mut common = all.next().cloned().unwrap_or_default();
    for space in all {
        let same = common
            .iter()
            .zip(space)
            .take_while(|(one, other)| one == other);
        let same = same.count();
        common.truncate(same);
    }
    common
}

/// Whether a file is text that PHP fills in. It is run where it is shown, so nothing else can name
/// what it declares.
fn is_template(path: &RelativePath) -> bool {
    path.file_name().ends_with(".phtml")
}

/// Whether a file holds tests by the names that PHP gives to their directories and classes.
fn is_class_file_for_tests(path: &RelativePath) -> bool {
    let stem = path.file_name().strip_suffix(".php");
    stem.is_some_and(|stem| stem.ends_with("Test"))
        || path.parts().any(|part| matches!(part, "Test" | "Tests"))
}
