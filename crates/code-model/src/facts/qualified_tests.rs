use super::{DeclarationKind, FileModule, LocalId, ModuleRef, NameGround, NamePath};
use crate::fakes::{FactsBuilder, leads_to, segments};
use crate::names::Language;

#[test]
fn a_member_is_told_by_the_modules_and_the_containers_that_hold_it() {
    let named = |name| leads_to(ModuleRef::Root(Vec::new()), name, NameGround::SameFile);
    let mut file = FactsBuilder::new(
        Language::rust(),
        FileModule::Tree(segments(&["src"])),
        "impl Client { fn open() { fn inner() {} } } mod tests { impl Send for Mock { fn send() {} } } \
         impl<T> Send for T { fn all() {} }",
    );
    file.declare(
        DeclarationKind::Implementation,
        "impl Client { fn open() { fn inner() {} } }",
        "Client",
    )
    .target = Some(named("Client"));
    file.declare(
        DeclarationKind::Method,
        "fn open() { fn inner() {} }",
        "open",
    );
    file.declare(DeclarationKind::Function, "fn inner() {}", "inner");
    let mock = file.declare(
        DeclarationKind::Implementation,
        "impl Send for Mock { fn send() {} }",
        "Mock",
    );
    mock.module = segments(&["tests"]);
    mock.target = Some(named("Mock"));
    // The file calls the trait by another name than it was declared with.
    mock.contract = Some(NamePath {
        written: "Transport".into(),
        ..named("Send")
    });
    file.declare(DeclarationKind::Method, "fn send() {}", "send")
        .module = segments(&["tests"]);
    let all = file.declare(
        DeclarationKind::Implementation,
        "impl<T> Send for T { fn all() {} }",
        "T",
    );
    all.target = Some(NamePath {
        candidates: Vec::new(),
        written: "T".into(),
    });
    all.contract = Some(named("Send"));
    file.declare(DeclarationKind::Method, "fn all() {}", "all");
    let facts = file.build().unwrap();
    for (id, qualified) in [
        (0, Some("Client")),
        (1, Some("Client::open")),
        (2, Some("Client::open::inner")),
        (3, Some("tests::<Mock as Send>")),
        (4, Some("tests::<Mock as Send>::send")),
        (6, Some("<T as Send>::all")),
        (7, None),
    ] {
        assert_eq!(facts.qualified(LocalId(id)).as_deref(), qualified, "{id}");
    }
}
