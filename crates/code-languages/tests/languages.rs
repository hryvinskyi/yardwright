//! Which adapter reads a file.
#![cfg(test)]

use yw_code_languages::{Capabilities, ExtractError, LanguageAdapter, Languages};
use yw_code_model::facts::{FileFacts, GrammarVersion};
use yw_code_model::gaps::StopReason;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::Budget;

struct Unlimited;

impl Budget for Unlimited {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

/// Reads files of any name as Rust, and says that they are something else.
struct Everything;

impl LanguageAdapter for Everything {
    fn language(&self) -> Language {
        Language::parse("anything").unwrap()
    }

    fn grammar(&self) -> GrammarVersion {
        GrammarVersion("1".to_owned())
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
        let standard = Languages::standard();
        let rust = standard.of(path).expect("Rust");
        rust.extract(path, text, budget)
    }
}

#[test]
fn a_file_is_read_by_the_last_adapter_that_takes_its_name() {
    let of = |languages: &Languages, file: &str| {
        languages
            .of(&path(file))
            .map(|adapter| adapter.language().to_string())
    };
    let standard = Languages::standard();
    assert_eq!(of(&standard, "src/lib.rs").as_deref(), Some("rust"));
    assert_eq!(of(&standard, "notes.zig"), None);
    assert_eq!(of(&standard, "rs"), None);
    let more = Languages::standard().with(Box::new(Everything));
    assert_eq!(of(&more, "notes.zig").as_deref(), Some("anything"));
    assert_eq!(of(&more, "src/lib.rs").as_deref(), Some("anything"));
}

#[test]
fn facts_name_the_language_and_the_grammar_that_the_census_tells_of() {
    let standard = Languages::standard();
    let census = standard.census();
    let rust = census
        .languages
        .iter()
        .find(|entry| entry.language == Language::rust())
        .expect("Rust");
    assert!(rust.capabilities.calls && rust.capabilities.types && rust.capabilities.conditions);
    let file = path("src/lib.rs");
    let adapter = standard.of(&file).expect("Rust");
    let facts = adapter.extract(&file, b"fn a() {}", &Unlimited).unwrap();
    assert_eq!(
        (facts.language, facts.grammar),
        (rust.language.clone(), rust.grammar.clone())
    );
    assert!(rust.grammar.0.contains("tree-sitter-rust"));
}

#[test]
fn an_adapter_put_in_the_place_of_another_gets_it_and_stands_alone_for_the_language() {
    let mut handed = None;
    let languages = Languages::standard().with(Box::new(Everything)).replacing(
        &Language::parse("anything").unwrap(),
        |known| {
            handed = known.map(|adapter| adapter.language().to_string());
            Box::new(Everything)
        },
    );
    assert_eq!(handed.as_deref(), Some("anything"));
    let of_it = |entry: &&yw_code_languages::LanguageEntry| entry.language.as_str() == "anything";
    assert_eq!(languages.census().languages.iter().filter(of_it).count(), 1);

    let mut was_there = true;
    let _ = Languages::none().replacing(&Language::rust(), |known| {
        was_there = known.is_some();
        Box::new(Everything)
    });
    assert!(!was_there);
}
