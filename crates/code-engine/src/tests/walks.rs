//! What stands around a definition, how far it is looked at, and the ways between two.

use std::cell::Cell;

use yw_code_model::answer::Found;
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, TestResult};
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::names::Ecosystem;
use yw_code_model::reader::{GraphReader, Observation};
use yw_code_model::snapshot::Revision;

use super::programs::{
    begins, explored, limits, link, links, names, program, repository, tests, wide, with_reader,
};
use super::support::{Ends, a_dependency, a_package, a_root};
use crate::{Engine, EngineError, Likely, Limits, Question};

#[test]
fn both_directions_are_followed_away_from_the_root_and_a_circle_is_told_once() {
    let graph = program(&[(
        "a",
        "
        fn top_call { middle }
        fn middle { root }
        fn root { below middle }
        fn below { deepest }
        fn deepest
        fn sibling { below }
        ",
    )]);
    let answer = explored(&graph, "`root`", wide()).unwrap();
    assert_eq!(
        links(&answer.result),
        [
            "1 a#middle calls a#root",
            "1 a#root calls a#below",
            "1 a#root calls a#middle",
            "2 a#top_call calls a#middle",
            "2 a#below calls a#deepest",
        ]
    );
    assert_eq!((answer.found(), answer.stopped()), (Found::Yes, None));
    assert!(answer.more.is_none());
}

#[test]
fn inside_one_distance_the_surest_stand_first() {
    let graph = repository(&[
        ("a", "fn root\ntest fn checks { root }\nfn own { root }"),
        ("b", "fn perhaps { ~a::root }\nfn passes { &a::root }"),
        ("0_app/main", "fn starts { a::root }"),
    ])
    .package(a_package("app", Ecosystem::cargo(), "src/0_app"))
    .package(a_package("mail", Ecosystem::cargo(), "src"))
    .graph();
    let answer = explored(&graph, "`root`", wide()).unwrap();
    assert_eq!(
        links(&answer.result),
        [
            "1 a#own calls a#root",
            "1 b#passes references a#root",
            "1 0_app/main#starts calls a#root",
            "1 a#checks calls a#root",
            "1 b#perhaps may call a#root",
        ]
    );
}

#[test]
fn code_outside_every_definition_uses_what_its_file_names() {
    let graph = program(&[("a", "fn root"), ("b", "top a::root")]);
    let answer = explored(&graph, "`root`", wide()).unwrap();
    assert_eq!(links(&answer.result), ["1 b#<file> calls a#root"]);
}

const TRANSPORT: &str = "
trait Transport
  fn send
end
type Client
end
block Client : Transport
  fn send { connect }
end
fn connect
fn run { Transport.send }
";
const MOCK: &str = "
test type Mock
end
test block Mock : mail::Transport
  test fn send
end
";

#[test]
fn implementations_stand_apart_and_a_call_of_the_contract_is_none_of_theirs() {
    let graph = program(&[("a_mock", MOCK), ("mail", TRANSPORT)]);
    let answer = explored(&graph, "Transport::send", wide()).unwrap();
    assert_eq!(
        links(&answer.result),
        ["1 mail#run calls mail#Transport::send"]
    );
    let known = names(&answer.result.nodes);
    let told: Vec<(&str, &str, bool)> = answer
        .result
        .implementations
        .iter()
        .map(|one| {
            let node = answer.result.nodes.iter();
            let mut node = node.filter(|node| node.key == one.implementation);
            (
                known[&one.contract].as_str(),
                known[&one.implementation].as_str(),
                node.next().unwrap().test,
            )
        })
        .collect();
    let contract = "mail#Transport::send";
    assert_eq!(
        told,
        [
            (contract, "mail#<Client as Transport>::send", false),
            (contract, "a_mock#<Mock as Transport>::send", true),
        ]
    );
    let sure = answer.result.implementations.iter();
    assert!(
        sure.map(|one| one.confidence)
            .all(|one| one == Confidence::Proven)
    );
    let chosen = answer.result.implementations[0].chosen_by.as_ref().unwrap();
    assert!(chosen.contains("Client"), "{chosen}");
}

#[test]
fn who_calls_a_contract_is_reached_from_an_implementation_through_the_contract() {
    let graph = program(&[("mail", TRANSPORT)]);
    let answer = explored(&graph, "Client::send", wide()).unwrap();
    assert_eq!(
        links(&answer.result),
        [
            "1 mail#<Client as Transport>::send implements mail#Transport::send",
            "1 mail#<Client as Transport>::send calls mail#connect",
            "2 mail#run calls mail#Transport::send",
        ]
    );
}

#[test]
fn who_names_a_contract_uses_no_type_that_fulfils_it() {
    let graph = program(&[(
        "mail",
        &format!("{TRANSPORT}\nfn takes {{ :Transport }}\nfn makes {{ :Client }}"),
    )]);
    let answer = explored(&graph, "`Client`", wide()).unwrap();
    let told = links(&answer.result);
    assert_eq!(
        told,
        [
            "1 mail#Client implements mail#Transport",
            "1 mail#Client defines mail#<Client as Transport>::send",
            "1 mail#makes references mail#Client",
        ]
    );
    // The one who names the contract is there to be found.
    let answer = explored(&graph, "`Transport`", wide()).unwrap();
    let of_contract = links(&answer.result);
    let takes = "mail#takes references mail#Transport";
    assert!(
        of_contract.contains(&format!("1 {takes}")),
        "{of_contract:?}"
    );
}

#[test]
fn a_block_says_its_contract_where_its_type_is_not_known() {
    let graph = program(&[(
        "mail",
        "
        trait Transport
          fn send
        end
        block Far : Transport
          fn send
        end
        ",
    )]);
    let answer = explored(&graph, "src/mail.rs#<Far as Transport>::send", wide()).unwrap();
    assert_eq!(
        links(&answer.result),
        ["1 mail#<Far as Transport>::send implements mail#Transport::send"]
    );
}

#[test]
fn what_stands_among_tests_is_there_for_tests() {
    let mut package = a_package("mail", Ecosystem::cargo(), "");
    let mut among_tests = a_root("src/checks", "");
    among_tests.test = true;
    package.roots = vec![a_root("src", ""), among_tests];
    let graph = repository(&[("a", "fn root"), ("checks/b", "fn helper { a::root }")])
        .package(package)
        .graph();
    let answer = explored(&graph, "`root`", wide()).unwrap();
    let known = names(&answer.result.nodes);
    let of_tests = answer.result.nodes.iter().filter(|node| node.test);
    let of_tests: Vec<&str> = of_tests.map(|node| known[&node.key].as_str()).collect();
    assert_eq!(of_tests, ["checks/b#helper"]);
}

#[test]
fn a_type_that_is_asked_for_tells_its_members_and_one_on_the_way_does_not() {
    let text = "
        type Client
          field zone
          fn send { helper }
        end
        block Client
          fn open
        end
        fn helper { Other.close }
        type Other
          fn close
        end
    ";
    let graph = program(&[("mail", text), ("low", "block mail::Client\n  fn far\nend")]);
    let answer = explored(&graph, "`Client`", wide()).unwrap();
    // In the order of their places, those of other files by the paths.
    let members = [
        "1 mail#Client defines low#Client::far",
        "1 mail#Client defines mail#Client::zone",
        "1 mail#Client defines mail#Client::send",
        "1 mail#Client defines mail#Client::open",
    ];
    assert_eq!(links(&answer.result), members);
    assert_eq!(answer.stopped(), None);

    // They count as every other definition does.
    let few = explored(&graph, "`Client`", limits(8, 2)).unwrap();
    assert_eq!(links(&few.result), members[..2]);
    assert_eq!(few.stopped(), Some(StopReason::Nodes));

    let above = program(&[("a", "fn asks { :Client }\ntype Client\n  fn send\nend")]);
    let answer = explored(&above, "`asks`", wide()).unwrap();
    assert_eq!(links(&answer.result), ["1 a#asks references a#Client"]);

    let method = explored(&graph, "Client::send", wide()).unwrap();
    assert!(
        links(&method.result)
            .iter()
            .all(|one| !one.contains("defines"))
    );
}

#[test]
fn a_method_that_a_type_below_takes_over_fulfils_the_contract_of_that_type() {
    let graph = program(&[(
        "a",
        "
        trait Finder
          fn find
        end
        type Base
          fn find
        end
        type Shelf < Base : Finder
        end
        type Own < Base : Finder
          fn find
        end
        fn asks { Finder.find }
        ",
    )]);
    let fulfils = graph
        .engine()
        .implementations_of(graph.symbol("src/a.rs#Finder::find()"))
        .unwrap();
    let is_base = |label: &str| {
        let mut rows = fulfils.iter().map(|one| one.declaration.qualified.clone());
        rows.any(|own| own == label)
    };
    let answer = explored(&graph, "Base::find", wide()).unwrap();
    let told = links(&answer.result);
    let through = "2 a#asks calls a#Finder::find".to_owned();
    // The two directions of one question agree.
    assert!(is_base("Base::find"));
    assert!(told.contains(&through), "{told:?}");
}

#[test]
fn tests_that_calls_lead_from_are_recommended_and_only_a_report_saw_one_run() {
    let graph = program(&[(
        "a",
        "
        fn root
        fn helper { root }
        test fn direct { root }
        test fn far { helper }
        test fn names_it { &root }
        fn other
        ",
    )]);
    let root = graph.symbol("src/a.rs#root()");
    let seen = Observation {
        target: root,
        report: Digest::of(b"report"),
        test: Some("suite::saw_it".to_owned()),
        result: TestResult::Passed,
        revision: Revision::parse(&"a".repeat(40)).unwrap(),
    };
    let graph = with_reader(graph, |reader| reader.with_observations(vec![seen]));
    let answer = explored(&graph, "`root`", wide()).unwrap();
    let result = &answer.result;
    assert_eq!(
        tests(&result.nodes, &result.tests),
        [
            "suite::saw_it ran a#root",
            "a#direct leads to a#root",
            "a#far leads to a#root",
        ]
    );
    let Evidence::Coverage { result: ended, .. } = &result.tests[0].evidence[0] else {
        panic!("{:?}", result.tests[0].evidence);
    };
    assert_eq!(*ended, TestResult::Passed);
    // Both calls of the way are its evidence.
    assert_eq!(result.tests[2].evidence.len(), 2);
}

#[test]
fn a_test_is_told_for_each_root_that_it_leads_to_however_late_the_way_is_found() {
    let text =
        "fn one\nfn other\nfn both { one passes }\nfn passes { other }\ntest fn checks { both }";
    let graph = program(&[("a", text)]);
    let answer = explored(&graph, "`one` `other`", wide()).unwrap();
    assert_eq!(
        tests(&answer.result.nodes, &answer.result.tests),
        ["a#checks leads to a#one", "a#checks leads to a#other"]
    );
}

#[test]
fn places_that_may_be_uses_are_told_as_unknown_and_never_as_uses() {
    let unknown: String = (0..9)
        .map(|own| format!("fn f{own} {{ .send }}\n"))
        .collect();
    let text = format!("type Store\n  fn send {{ .launch }}\nend\ntop !send\n{unknown}");
    let graph = program(&[("a", &text)]);
    let answer = explored(&graph, "Store::send", wide()).unwrap();
    assert!(links(&answer.result).is_empty());
    let count = |reason: GapReason| {
        let gaps = answer.gaps().iter();
        gaps.filter(|gap| gap.reason == reason).count()
    };
    assert_eq!(count(GapReason::UnresolvedName), 1);
    // A few places are told one by one, and the others by their number.
    let summary = answer
        .gaps()
        .iter()
        .find(|gap| gap.reason == GapReason::UnknownReceiver && gap.site.is_none());
    let detail = summary.unwrap().detail.clone().unwrap();
    let told = count(GapReason::UnknownReceiver) - 1;
    assert!(told < 10, "{told}");
    // Ten places name something unknown, and one name stands hidden.
    assert!(
        detail.starts_with(&format!("{} more", 10 - told)),
        "{detail}"
    );
}

#[test]
fn what_surely_leads_to_nothing_here_is_told_of_the_root_only_and_opens_no_search() {
    let mut package = a_package("mail", Ecosystem::cargo(), "");
    package.dependencies = vec![a_dependency("far", &[])];
    let text = "fn root { @far::post next }\nfn next { @far::other Bare.gone }\nfn alone\n\
                type Bare\nend";
    let graph = repository(&[("a", text)]).package(package).graph();
    let answer = explored(&graph, "`root` `alone`", wide()).unwrap();
    let [gap] = answer.gaps() else {
        panic!("one gap and not {:?}", answer.gaps());
    };
    assert_eq!(gap.reason, GapReason::ExternalPackage);
    assert_eq!(answer.result.paths[0].found, Found::No);
}

const CHAIN: &str = "
fn root
fn one { root }
fn two { one }
fn three { two }
fn apart
";

#[test]
fn a_limit_that_ends_the_walk_is_named_and_none_is_when_all_was_seen() {
    let graph = program(&[("a", CHAIN)]);
    let ask = |limits: Limits| explored(&graph, "`root`", limits).unwrap();
    let far = "3 a#three calls a#two".to_owned();

    let whole = ask(limits(4, 200));
    assert!(links(&whole.result).contains(&far));
    assert_eq!((whole.stopped(), whole.more.is_some()), (None, false));

    let shallow = ask(limits(2, 200));
    assert!(!links(&shallow.result).contains(&far));
    assert_eq!(shallow.stopped(), Some(StopReason::Depth));

    let few = ask(limits(8, 2));
    assert_eq!(links(&few.result).len(), 2);
    assert_eq!(few.stopped(), Some(StopReason::Nodes));
    assert!(few.more.is_some());

    let bytes = 3_000;
    let small = ask(Limits::new(8, 200, bytes).unwrap());
    assert_eq!(small.stopped(), Some(StopReason::Size));
    assert!(small.more.is_some());
    let written = serde_json::to_vec(&small).unwrap().len();
    assert!(written <= bytes, "{written}");

    let question = Question::parse("`root`").unwrap();
    let hasty = |budget: &Ends| {
        let engine = Engine::new(&graph.reader, budget);
        engine
            .explore(&question, Likely::Own, &wide(), None)
            .unwrap()
    };
    let hasty = hasty(&Ends(Cell::new(begins(hasty) + 3)));
    assert_eq!(hasty.stopped(), Some(StopReason::Time));
    assert!(hasty.more.is_some());

    let alone = explored(&graph, "`apart`", wide()).unwrap();
    assert_eq!((links(&alone.result).len(), alone.stopped()), (0, None));
    assert_eq!(alone.found(), Found::Yes);
}

#[test]
fn a_walk_that_has_seen_too_much_ends_without_a_way_to_go_on() {
    let graph = program(&[("a", CHAIN)]);
    let question = Question::parse("`root`").unwrap();
    let answer = graph
        .engine()
        .explore_within(&question, Likely::Own, &wide(), None, 3)
        .unwrap();
    assert_eq!(links(&answer.result).len(), 2);
    assert_eq!(answer.stopped(), Some(StopReason::Nodes));
    assert!(answer.more.is_none());
}

#[test]
fn limits_have_bounds() {
    assert!(Limits::new(8, 200, 1).is_ok());
    assert!(Limits::new(0, 1, 1).is_ok());
    for (depth, nodes) in [(9, 1), (0, 0), (0, 201)] {
        let refused = Limits::new(depth, nodes, 1).unwrap_err();
        assert!(matches!(refused, EngineError::OutOfBounds { .. }));
    }
}

const TWO_ENDS: &str = "
fn start { step }
fn step { middle }
fn longer { middle end_of_it }
fn middle { helper }
fn end_of_it { helper }
fn helper
fn apart { alone }
fn alone
";

#[test]
fn the_shortest_way_between_two_definitions_is_told_step_by_step() {
    let graph = program(&[("a", TWO_ENDS)]);
    let answer = explored(&graph, "from `start` to `end_of_it`", limits(2, 200)).unwrap();
    let [path] = answer.result.paths.as_slice() else {
        panic!("{:?}", answer.result.paths);
    };
    let known = names(&answer.result.nodes);
    let steps: Vec<String> = path.links.iter().map(|one| link(&known, one)).collect();
    // Two ways are of one length, and the same one is told each time.
    assert_eq!(steps.len(), 4);
    assert_eq!(steps[0], "1 a#start calls a#step");
    assert_eq!(steps[1], "2 a#step calls a#middle");
    let by_helper = ["3 a#middle calls a#helper", "4 a#end_of_it calls a#helper"];
    let by_longer = ["3 a#longer calls a#middle", "4 a#longer calls a#end_of_it"];
    assert!(
        steps[2..] == by_helper || steps[2..] == by_longer,
        "{steps:?}"
    );
    assert_eq!(path.found, Found::Yes);
    assert!(path.links.iter().all(|one| !one.evidence().is_empty()));
}

#[test]
fn no_way_between_two_is_not_the_same_as_a_search_that_ended_early() {
    let graph = program(&[("a", TWO_ENDS)]);
    let way = |question: &str, limits: Limits| {
        let answer = explored(&graph, question, limits).unwrap();
        (answer.result.paths[0].found, answer.stopped())
    };
    assert_eq!(way("`start` `alone`", wide()), (Found::No, None));
    // The two ends are four steps apart, and each of them is gone one step away from.
    let ended = (Found::Incomplete, Some(StopReason::Depth));
    assert_eq!(way("`start` `end_of_it`", limits(1, 200)), ended);

    let question = Question::parse("`start` `alone`").unwrap();
    let hasty = |budget: &Ends| {
        let engine = Engine::new(&graph.reader, budget);
        engine
            .explore(&question, Likely::Own, &wide(), None)
            .unwrap()
    };
    let answer = hasty(&Ends(Cell::new(begins(hasty) + 9)));
    assert_eq!(answer.result.paths[0].found, Found::Incomplete);
    assert_eq!(answer.stopped(), Some(StopReason::Time));

    // Where something on the way is unknown, there may be a way through it.
    for text in [
        "fn start { .run }\nfn alone",
        "fn start\nfn alone\ntop !start",
    ] {
        let open = program(&[("a", text)]);
        let answer = explored(&open, "`start` `alone`", wide()).unwrap();
        assert_eq!(answer.result.paths[0].found, Found::Incomplete, "{text}");
        assert_eq!(answer.stopped(), None);
    }
    // So may one lead through a part of a definition that was not read.
    let unread = program(&[("a", "fn start\nfn alone")]);
    let start = unread.symbol("src/a.rs#start()");
    let row = unread.reader.declaration(start).unwrap().unwrap();
    let gap = Gap {
        path: Some(row.file.path.clone()),
        site: Some(row.declaration.site),
        ..Gap::new(GapReason::GrammarError)
    };
    let unread = with_reader(unread, |reader| reader.with_gaps(vec![gap]));
    let answer = explored(&unread, "`start` `alone`", wide()).unwrap();
    assert_eq!(answer.result.paths[0].found, Found::Incomplete);
}

#[test]
fn a_type_its_members_and_its_implementations_lie_on_the_ways_between_definitions() {
    let graph = program(&[("mail", TRANSPORT)]);
    let answer = explored(&graph, "`run` and Client::send and `Transport`", wide()).unwrap();
    let known = names(&answer.result.nodes);
    let told: Vec<Vec<String>> = answer
        .result
        .paths
        .iter()
        .map(|path| path.links.iter().map(|one| link(&known, one)).collect())
        .collect();
    let implements = "mail#<Client as Transport>::send implements mail#Transport::send";
    assert_eq!(
        told[..2],
        [
            vec![
                "1 mail#run calls mail#Transport::send".to_owned(),
                format!("2 {implements}"),
            ],
            vec![
                "1 mail#run calls mail#Transport::send".to_owned(),
                "2 mail#Transport defines mail#Transport::send".to_owned(),
            ],
        ]
    );
    // By the member of the contract or by the type, the way is as short.
    assert_eq!(told[2].len(), 2);
    // One step from each end is enough where a contract leads to what fulfils it.
    let answer = explored(&graph, "Transport::send `connect`", limits(1, 200)).unwrap();
    assert_eq!(answer.result.paths[0].found, Found::Yes);
    assert_eq!(answer.result.paths[0].links.len(), 2);
}

#[test]
fn a_test_that_names_a_definition_before_it_calls_it_is_told_by_its_call() {
    let graph = program(&[(
        "a",
        "
        fn root
        fn helper { root }
        test fn direct { &root root }
        test fn far { &helper helper }
        ",
    )]);
    let result = explored(&graph, "`root`", wide()).unwrap().result;
    assert_eq!(
        tests(&result.nodes, &result.tests),
        ["a#direct leads to a#root", "a#far leads to a#root"]
    );
    let known = names(&result.nodes);
    let mut links = result.links.iter();
    let call = links.find(|one| link(&known, one) == "1 a#direct calls a#root");
    assert_eq!(result.tests[0].evidence, call.unwrap().evidence());
}

#[test]
fn a_test_is_told_only_of_the_definitions_to_which_its_calls_lead() {
    // The definitions are gone through in the order of their names, so each is met first once.
    for [named, called] in [["alpha", "omega"], ["omega", "alpha"]] {
        let text = format!(
            "
            fn {named}
            fn {called}
            fn helper {{ {named} }}
            test fn mentions {{ &{named} {called} }}
            test fn mentions_far {{ &helper {called} }}
            test fn reaches {{ &{named} {called} helper }}
            "
        );
        let graph = program(&[("a", &text)]);
        let question = format!("`{named}` `{called}`");
        let result = explored(&graph, &question, wide()).unwrap().result;
        let mut told = tests(&result.nodes, &result.tests);
        told.sort();
        let mut expected = vec![
            format!("a#mentions leads to a#{called}"),
            format!("a#mentions_far leads to a#{called}"),
            format!("a#reaches leads to a#{called}"),
            format!("a#reaches leads to a#{named}"),
        ];
        expected.sort();
        assert_eq!(told, expected, "{question}");

        // What it only mentions is no step of the calls that are told.
        let known = names(&result.nodes);
        let evidence = |told: &str| {
            let mut links = result.links.iter();
            let found = links.find(|one| link(&known, one).ends_with(told));
            found.unwrap().evidence().to_vec()
        };
        let mut related = result.tests.iter();
        let far = related.find(|one| {
            let test = one.test.as_ref().map(|key| known[key].as_str());
            test == Some("a#reaches") && known[&one.of] == format!("a#{named}")
        });
        let steps = [
            evidence("a#reaches calls a#helper"),
            evidence(&format!("a#helper calls a#{named}")),
        ];
        assert_eq!(far.unwrap().evidence, steps.concat(), "{question}");
    }
}

#[test]
fn whether_a_way_is_ruled_out_does_not_follow_the_order_of_the_names() {
    let found = |text: &str| {
        let graph = program(&[("a", text)]);
        ["`lonely` `asks`", "`asks` `lonely`"].map(|question| {
            let answer = explored(&graph, question, wide()).unwrap();
            answer.result.paths[0].found
        })
    };
    let beside = found("fn lonely\nfn asks { .run }");
    assert_eq!(beside, [Found::Incomplete; 2]);
    // What is not known stands one step away from the name.
    let [one, other] = found("fn lonely\nfn asks { next }\nfn next { .run }");
    assert_eq!(one, other);
}
