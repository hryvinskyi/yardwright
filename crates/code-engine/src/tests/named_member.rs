//! What a type has under a name, whoever declares it.

use yw_code_model::facts::{DeclarationKind, SupertypeRole};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::GapReason;
use yw_code_model::reader::{SymbolAddressDigest, Used};

use super::support::{Graph, Repository, imported, label_of, namespace, path, stands_under};

const OWN: &str = "class Own extends Base { go }";

fn base(text: &str, state: impl FnOnce(&mut FactsBuilder)) -> Graph {
    Repository::default()
        .file("Own.php", "App", OWN, |file| {
            let own = file.declare(DeclarationKind::Type, OWN, "Own");
            stands_under(
                own,
                SupertypeRole::Extends,
                imported(namespace("App"), "Base"),
            );
            file.declare(DeclarationKind::Method, "go", "go");
        })
        .file("Base.php", "App", text, state)
        .graph()
}

fn told(graph: &Graph, name: &str) -> (Vec<String>, Vec<GapReason>) {
    let member = graph
        .engine()
        .member_named(graph.symbol("Own.php#Own"), name);
    let member = member.unwrap();
    let rows = member.rows.iter().map(label_of).collect();
    (rows, member.gaps.iter().map(|gap| gap.reason).collect())
}

#[test]
fn a_type_has_what_it_declares_and_else_what_a_type_above_it_declares() {
    let graph = base("class Base { go stop size }", |file| {
        file.declare(DeclarationKind::Type, "class Base { go stop size }", "Base");
        file.declare(DeclarationKind::Method, "go", "go");
        file.declare(DeclarationKind::Method, "stop", "stop");
        file.declare(DeclarationKind::Constant, "size", "size")
            .on_type = true;
    });
    for (name, rows, gaps) in [
        ("go", vec!["Own.php#Own::go()"], vec![]),
        ("stop", vec!["Base.php#Base::stop()"], vec![]),
        ("size", vec!["Base.php#Base::size"], vec![]),
        ("gone", vec![], vec![GapReason::MemberNotHere]),
    ] {
        let rows = rows.into_iter().map(str::to_owned).collect();
        assert_eq!(told(&graph, name), (rows, gaps), "{name}");
    }
}

#[test]
fn that_a_member_is_missing_is_not_sure_while_a_type_above_is_not_known() {
    let graph = base("nothing", |_| {});
    let (rows, gaps) = told(&graph, "stop");
    assert_eq!(rows, [""; 0]);
    assert!(
        !gaps.is_empty() && !gaps.contains(&GapReason::MemberNotHere),
        "{gaps:?}"
    );
    assert_eq!(
        told(&graph, "go"),
        (vec!["Own.php#Own::go()".to_owned()], vec![])
    );
}

#[test]
fn an_inherited_member_rests_on_every_type_up_to_the_one_that_declares_it() {
    let graph = base("class Base { stop }", |file| {
        file.declare(DeclarationKind::Type, "class Base { stop }", "Base");
        file.declare(DeclarationKind::Method, "stop", "stop");
    });
    let own = graph.symbol("Own.php#Own");
    let used = graph.engine().member_named(own, "stop").unwrap().used;
    let (at, above) = (path("Own.php"), path("Base.php"));
    for needed in [
        Used::File(above.clone()),
        Used::Members(SymbolAddressDigest::of(&at, "Own")),
        Used::Members(SymbolAddressDigest::of(&above, "Base")),
    ] {
        assert!(used.contains(&needed), "{needed:?} is not in {used:?}");
    }
}
