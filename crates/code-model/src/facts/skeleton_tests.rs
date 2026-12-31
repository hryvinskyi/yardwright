use super::{DeclarationKind, FileModule, ModuleRef, NameGround, ReferenceRole, Skeleton, Target};
use crate::fakes::{FactsBuilder, leads_to, segments};
use crate::names::Language;

/// Only a macro outside every function may declare something that others see.
#[test]
fn a_skeleton_holds_the_macros_that_stand_in_no_function() {
    let text = "outer; fn run { hidden } impl Shop { given; fn go { deep } }";
    let module = FileModule::Tree(segments(&["src"]));
    let mut file = FactsBuilder::new(Language::rust(), module, text);
    for (kind, piece, name) in [
        (DeclarationKind::Function, "fn run { hidden }", "run"),
        (
            DeclarationKind::Implementation,
            "impl Shop { given; fn go { deep } }",
            "Shop",
        ),
        (DeclarationKind::Method, "fn go { deep }", "go"),
    ] {
        let declaration = file.declare(kind, piece, name);
        if kind == DeclarationKind::Implementation {
            let module = ModuleRef::Tree(segments(&["src"]));
            declaration.target = Some(leads_to(module, name, NameGround::SameFile));
        }
    }
    for name in ["outer", "hidden", "given", "deep"] {
        file.refer(ReferenceRole::Macro, name, name, Target::Dynamic);
    }
    let skeleton = Skeleton::of(&file.build().unwrap());
    let told = skeleton.macros.iter().map(|one| {
        let holder = one.source.and_then(|id| skeleton.declaration(id));
        let start = usize::try_from(one.site.span.start).unwrap();
        let word = text.split_at(start).1.split([';', ' ']).next();
        (word.unwrap(), holder.map(|holder| holder.name.as_str()))
    });
    assert_eq!(
        told.collect::<Vec<_>>(),
        [("outer", None), ("given", Some("Shop"))]
    );
}
