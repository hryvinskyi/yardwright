use std::collections::BTreeMap;

use yw_code_model::digest::Digest;
use yw_code_model::facts::{
    DeclarationKind, FileFacts, FileModule, ModuleRef, NameGround, Visibility,
};
use yw_code_model::fakes::{FactsBuilder, leads_to, segments};
use yw_code_model::names::{Directory, Ecosystem, Language};
use yw_code_model::packages::{Package, Reach, SourceRoot};
use yw_code_model::reader::{FileId, SourceFile};

use crate::chosen::Choice;
use crate::testing::programs::path;

fn file(id: u64, at: &str, declare: impl Fn(&mut FactsBuilder)) -> (SourceFile, FileFacts) {
    let text = "struct Bill { amountDue } const LIMIT; fn addUp; impl Bill; fn hidden; fn checks;";
    let module = FileModule::Tree(segments(&[at]));
    let mut facts = FactsBuilder::new(Language::rust(), module.clone(), text);
    declare(&mut facts);
    let file = SourceFile {
        id: FileId(id),
        path: path(at),
        content: Digest::of(text.as_bytes()),
        language: Language::rust(),
        module,
        conditions: Vec::new(),
    };
    (file, facts.build().unwrap())
}

fn package() -> Package {
    let root = |at: &str, test| SourceRoot {
        directory: Directory::of(path(at)),
        prefix: Vec::new(),
        each_file_alone: false,
        test,
        reach: Reach::default(),
    };
    Package {
        name: "acme-billing".to_owned(),
        version: None,
        ecosystem: Ecosystem::cargo(),
        directory: Directory::root(),
        manifest: path("Cargo.toml"),
        roots: vec![root("src", false), root("tests", true)],
        dependencies: Vec::new(),
        features: BTreeMap::new(),
    }
}

/// The texts of those that are chosen when at most so many are, and how many are left out.
fn chosen(most: usize) -> (Vec<String>, u64) {
    let everything = |facts: &mut FactsBuilder| {
        facts.declare(DeclarationKind::Constant, "const LIMIT;", "LIMIT");
        facts.declare(DeclarationKind::Type, "struct Bill { amountDue }", "Bill");
        facts.declare(DeclarationKind::Field, "amountDue", "amountDue");
        let own = leads_to(
            ModuleRef::Tree(segments(&["bill"])),
            "Bill",
            NameGround::SameFile,
        );
        let block = facts.declare(DeclarationKind::Implementation, "impl Bill;", "Bill");
        block.target = Some(own);
        facts.declare(DeclarationKind::Function, "fn addUp;", "addUp");
        let hidden = facts.declare(DeclarationKind::Function, "fn hidden;", "hidden");
        hidden.visibility = Visibility::Private;
        facts
            .declare(DeclarationKind::Function, "fn checks;", "checks")
            .test = true;
    };
    let function = |facts: &mut FactsBuilder| {
        facts.declare(DeclarationKind::Function, "fn addUp;", "addUp");
    };
    let mut choice = Choice::default();
    for (file, facts) in [
        file(1, "src/bill.rs", everything),
        file(2, "src/later.rs", function),
        file(3, "tests/bill.rs", function),
    ] {
        let mut of_file = Choice::default();
        of_file.add(&file, &facts, &[package()], most);
        choice.join(of_file, most);
    }
    let (chosen, left_out) = choice.end(most);
    (chosen.into_iter().map(|one| one.text).collect(), left_out)
}

#[test]
fn functions_and_types_are_chosen_first_and_what_is_left_out_is_counted() {
    let all = [
        "type Bill in acme-billing",
        "function add Up in acme-billing",
        "function add Up in acme-billing",
        "constant LIMIT in acme-billing",
    ];
    assert_eq!(chosen(4), (all.map(str::to_owned).to_vec(), 0));
    let first = all[..2].iter().map(|text| (*text).to_owned()).collect();
    assert_eq!(chosen(2), (first, 2));
}
