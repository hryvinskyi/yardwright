//! A language of one line for each function.

use yw_code_model::facts::{
    DeclarationKind, FileFacts, FileModule, ModuleRef, NameGround, ReferenceRole, Target,
};
use yw_code_model::fakes::{FactsBuilder, leads_to, segments};
use yw_code_model::names::{Language, RelativePath};

pub fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

/// The facts of a file. Each line of its text is one function, `fn total { 1 }`, or a test,
/// `test fn adds_up { 1 }`, and a word `src/total#total` of its body calls a function of another file.
pub fn facts(file: &str, text: &str) -> FileFacts {
    let own = FileModule::Tree(module(file.strip_suffix(".rs").unwrap()));
    let mut facts = FactsBuilder::new(Language::rust(), own, text);
    for line in text.lines() {
        let function = line.strip_prefix("test ");
        let name = function.unwrap_or(line).split(' ').nth(1).unwrap();
        let declared = facts.declare(DeclarationKind::Function, line, name);
        declared.test = function.is_some();
    }
    for word in text.split_whitespace() {
        if let Some((file, name)) = word.split_once('#') {
            let called = leads_to(ModuleRef::Tree(module(file)), name, NameGround::Import);
            // The name stands behind the sign, and the path may hold it too.
            let piece = format!("#{name}");
            facts.refer(ReferenceRole::Call, &piece, name, Target::Path(called));
        }
    }
    facts.build().unwrap()
}

fn module(path: &str) -> Vec<String> {
    segments(&path.split('/').collect::<Vec<_>>())
}
