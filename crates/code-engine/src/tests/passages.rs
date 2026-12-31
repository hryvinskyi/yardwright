//! Who came to a definition through a file that no longer lets them through.

use yw_code_model::answer::{Answer, Found, Impact};
use yw_code_model::facts::DeclarationKind;
use yw_code_model::gaps::GapReason;

use super::programs::{changes, consumers, program, repository, wide};
use super::support::{Graph, build, build_outside, far_send, imported, tree};
use crate::{Delta, impact};

type Files<'f> = &'f [(&'f str, &'f str)];

fn between(before: &Graph, after: &Graph) -> Answer<Impact> {
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap()
}

/// What is told when `lib` changes from the first text to the second beside files that stay.
fn when_lib_changes(before: &str, after: &str, others: Files<'_>) -> (Vec<String>, Vec<String>) {
    let with = |lib: &str| {
        let files: Vec<(&str, &str)> = [("lib", lib)].into_iter().chain(others.to_vec()).collect();
        program(&files)
    };
    let answer = between(&with(before), &with(after));
    (changes(&answer.result), consumers(&answer.result))
}

const LIB_CHANGED: &str = "configuration changed src/lib.rs";
const QUEUE: (&str, &str) = ("queue", "fn push\nfn pull");

#[test]
fn who_came_through_a_name_that_is_passed_on_no_more_is_broken() {
    let user = "
        fn through { lib::push }
        fn straight { queue::push }
        fn other { lib::pull }
        fn above { through }
    ";
    let told = when_lib_changes(
        "pass push = queue::push\npass pull = queue::pull",
        "pass pull = queue::pull",
        &[QUEUE, ("use", user)],
    );
    assert_eq!(told.0, [LIB_CHANGED]);
    assert_eq!(
        told.1,
        [
            "broken before 1 use#through calls queue#push",
            "before 2 use#above calls use#through",
        ]
    );
}

#[test]
fn a_name_that_leads_elsewhere_now_has_consumers_and_breaks_none() {
    let told = when_lib_changes(
        "pass push = queue::push",
        "pass push = other::push",
        &[
            QUEUE,
            ("other", "fn push"),
            ("use", "fn through { lib::push }"),
        ],
    );
    assert_eq!(told.1, ["before 1 use#through calls queue#push"]);
}

#[test]
fn who_finds_the_same_definition_another_way_is_no_consumer_of_the_change() {
    let user = ("use", "fn through { lib::push }");
    let named = "pass push = queue::push";
    let told = when_lib_changes(named, "pass * = queue", &[QUEUE, user]);
    assert_eq!(told, (vec![LIB_CHANGED.to_owned()], Vec::new()));

    // The one who came through goes straight now.
    let with = |lib: &str, called: &str| {
        let user = format!("fn through {{ {called} }}\nfn stale {{ lib::push }}");
        program(&[("lib", lib), QUEUE, ("use", &user)])
    };
    let answer = between(&with(named, "lib::push"), &with("", "queue::push"));
    let consumers = consumers(&answer.result);
    let of_stale: Vec<&String> = consumers
        .iter()
        .filter(|one| one.contains("queue#"))
        .collect();
    assert_eq!(of_stale, ["broken before 1 use#stale calls queue#push"]);
}

#[test]
fn a_name_is_followed_through_every_module_that_passed_it_on_further() {
    let told = when_lib_changes(
        "pass push = queue::push",
        "",
        &[
            QUEUE,
            ("app", "pass shove = lib::push"),
            ("use", "fn through { app::shove }"),
        ],
    );
    assert_eq!(told.1, ["broken before 1 use#through calls queue#push"]);
}

#[test]
fn everything_of_a_module_that_is_passed_on_no_more_counts_name_by_name() {
    let others = [
        (
            "queue",
            "fn push\nfn pull\npass deep = low::deep\npass * = lower",
        ),
        ("low", "fn deep"),
        ("lower", "fn deepest"),
        (
            "use",
            "fn one { lib::push }\nfn two { lib::deep }\nfn three { lib::deepest }\nfn four { queue::pull }",
        ),
    ];
    let told = when_lib_changes("pass * = queue", "", &others);
    assert_eq!(
        told.1,
        [
            "broken before 1 use#one calls queue#push",
            "broken before 1 use#two calls low#deep",
            "broken before 1 use#three calls lower#deepest",
        ]
    );
}

#[test]
fn a_new_name_that_stands_before_everything_of_a_module_leads_its_users_elsewhere() {
    let told = when_lib_changes(
        "pass * = queue",
        "pass * = queue\npass push = other::push",
        &[
            QUEUE,
            ("other", "fn push"),
            ("use", "fn one { lib::push }\nfn two { lib::pull }"),
        ],
    );
    assert_eq!(told.1, ["before 1 use#one calls queue#push"]);

    // Beside another one it leaves open which of the two is meant.
    let others = [
        QUEUE,
        ("other", "fn push"),
        ("use", "fn one { lib::push }\nfn two { lib::pull }"),
    ];
    for (before, after) in [
        ("pass * = queue", "pass * = queue\npass * = other"),
        (
            "pass push = queue::push",
            "pass push = queue::push\npass push = other::push",
        ),
    ] {
        let told = when_lib_changes(before, after, &others);
        assert_eq!(told.1, ["before 1 use#one calls queue#push"], "{after}");
    }
}

#[test]
fn who_did_not_come_through_and_stopped_using_it_is_no_consumer() {
    let with = |lib: &str, user: &str, inside: &str| {
        let queue = format!("fn push\nfn inside {{ {inside} }}");
        program(&[
            ("lib", lib),
            ("lib/queue", &queue),
            ("app", "pass push = lib::queue::push"),
            ("use", user),
        ])
    };
    let answer = between(
        &with(
            "child queue\npass push = lib::queue::push",
            "fn straight { app::push }",
            "1",
        ),
        &with("child queue", "fn straight { 1 }", "1"),
    );
    assert!(consumers(&answer.result).is_empty());
    // Nor is the module itself, when it is taken out.
    let answer = between(
        &with("child queue", "fn straight", "push"),
        &with("", "fn straight", "1"),
    );
    assert!(consumers(&answer.result).is_empty());
}

#[test]
fn who_is_led_into_another_package_now_is_not_broken() {
    let with = |lib: &str| program(&[("lib", lib), QUEUE, ("use", "fn through { lib::push }")]);
    let after = with("");
    let reference = after.reference("src/use.rs", "w0_0", "w0_0");
    let far = build_outside("one", "index", reference, far_send("far", "1.0.0"));
    let answer = between(&with("pass push = queue::push"), &after.bound(vec![far]));
    let told = ["before 1 use#through calls queue#push"];
    assert_eq!(consumers(&answer.result), told);
}

#[test]
fn a_name_that_another_module_of_the_file_passes_on_now_is_gone_from_the_first() {
    let with = |first: &str, second: &str| {
        let text = format!("mod one {{ {first} }} mod two {{ {second} }}");
        repository(&[QUEUE, ("use", "fn through { lib::one::push }")])
            .file("src/lib.rs", "src::lib", &text, |file| {
                for (name, holds) in [("one", first), ("two", second)] {
                    let piece = format!("mod {name} {{ {holds} }}");
                    file.declare(DeclarationKind::Module, &piece, name);
                }
                let push = imported(tree("src::queue"), "push");
                file.import("pass;", Some("push"), push).exported = true;
            })
            .graph()
    };
    let answer = between(&with("pass;", ""), &with("", "pass;"));
    let told = consumers(&answer.result);
    assert_eq!(told, ["broken before 1 use#through calls queue#push"]);
}

#[test]
fn a_definition_that_changed_itself_is_told_once_and_its_broken_uses_as_broken() {
    let with = |lib: &str, queue: &str| {
        let user = "fn through { lib::push }\nfn straight { queue::push }";
        program(&[("lib", lib), ("queue", queue), ("use", user)])
    };
    let before = || with("pass push = queue::push", "fn push { 1 }");
    let gone = between(&before(), &with("", "fn pull"));
    assert_eq!(
        consumers(&gone.result),
        [
            "broken before 1 use#through calls queue#push",
            "broken before 1 use#straight calls queue#push",
        ]
    );
    let changed = between(&before(), &with("", "fn push { 2 }"));
    assert_eq!(
        consumers(&changed.result),
        [
            "broken before 1 use#through calls queue#push",
            "before 1 use#straight calls queue#push",
        ]
    );
}

#[test]
fn a_file_that_only_passed_names_on_and_is_gone_breaks_who_came_through_it() {
    let user = ("use", "fn through { lib::push }");
    let before = program(&[("lib", "pass push = queue::push"), QUEUE, user]);
    let after = program(&[QUEUE, user]);
    let answer = between(&before, &after);
    assert_eq!(changes(&answer.result), [LIB_CHANGED]);
    assert_eq!(answer.found(), Found::Yes);
    let broken = ["broken before 1 use#through calls queue#push"];
    assert_eq!(consumers(&answer.result), broken);
    // One that is new breaks nobody.
    let answer = between(&after, &before);
    assert_eq!(changes(&answer.result), [LIB_CHANGED]);
    assert!(consumers(&answer.result).is_empty());

    // Under another path it passes on the same, and nobody finds it there.
    let after = program(&[("moved", "pass push = queue::push"), QUEUE, user]);
    let mut delta = Delta::between(&before.reader, &after.reader).unwrap();
    let path = |name: &str| super::support::path(&format!("src/{name}.rs"));
    delta = delta.with_renamed(&path("lib"), &path("moved"));
    let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
    assert_eq!(
        changes(&answer.result),
        ["configuration changed src/moved.rs"]
    );
    assert_eq!(consumers(&answer.result), broken);
}

#[test]
fn the_members_of_a_type_are_come_to_through_the_name_of_the_type() {
    let told = when_lib_changes(
        "pass Client = mail::Client",
        "",
        &[
            (
                "mail",
                "type Client\n  fn send\nend\nblock Client\n  fn open\nend",
            ),
            (
                "use",
                "fn asks { lib::Client.send lib::Client.open mail::Client.send }",
            ),
        ],
    );
    assert_eq!(
        told.1,
        [
            "broken before 1 use#asks calls mail#Client::send",
            "broken before 1 use#asks calls mail#Client::open",
        ]
    );
}

#[test]
fn a_child_module_that_is_taken_out_breaks_who_came_into_it() {
    let user = "
        fn through { lib::queue::push }
        fn deeper { lib::queue::low::deep }
        fn further { lib::queue::pull }
        fn asks { lib::queue::Client.open }
    ";
    let told = when_lib_changes(
        "child queue",
        "",
        &[
            (
                "lib/queue",
                "child low\nfn push\nfn inside { push }\npass pull = low::pull\ntype Client\nend",
            ),
            ("lib/queue/low", "fn deep"),
            ("low", "fn pull\nblock lib::queue::Client\n  fn open\nend"),
            ("use", user),
        ],
    );
    assert_eq!(told.0, [LIB_CHANGED]);
    assert_eq!(
        told.1,
        [
            "broken before 1 use#through calls lib/queue#push",
            "broken before 1 use#deeper calls lib/queue/low#deep",
            "broken before 1 use#further calls low#pull",
            "broken before 1 use#asks calls low#Client::open",
        ]
    );
}

#[test]
fn a_child_module_that_another_file_declares_now_is_still_there() {
    let with = |lib: &str, main: bool| {
        let files = [
            ("lib", lib),
            ("lib/queue", "fn push"),
            ("lib/low", "fn deep"),
            ("use", "fn through { lib::queue::push lib::low::deep }"),
        ];
        let child = tree("src::lib::queue");
        repository(&files)
            .file("src/main.rs", "src", "main", |file| {
                if main {
                    file.child(child, Vec::new());
                }
            })
            .graph()
    };
    let answer = between(&with("child queue\nchild low", false), &with("", true));
    assert_eq!(changes(&answer.result).len(), 2);
    let lost = ["broken before 1 use#through calls lib/low#deep"];
    assert_eq!(consumers(&answer.result), lost);
}

#[test]
fn what_is_there_under_a_condition_only_is_less_sure_and_not_broken() {
    let user = ("use", "fn through { lib::queue::push lib::pull }");
    let queue = ("lib/queue", "fn push");
    let low = ("low", "fn pull");
    let told = when_lib_changes(
        "child queue\npass pull = low::pull",
        "child queue if unix\npass pull = low::pull if unix",
        &[queue, low, user],
    );
    assert_eq!(
        told.1,
        [
            "before 1 use#through calls lib/queue#push",
            "before 1 use#through calls low#pull",
        ]
    );
}

#[test]
fn what_may_have_come_through_and_is_not_known_is_told() {
    let user = "fn hidden { gone::push }";
    let with = |lib: &str| program(&[("lib", lib), QUEUE, ("macro", "top !push"), ("use", user)]);
    let before = with("pass push = queue::push");
    let reference = before.reference("src/use.rs", "w0_0", "w0_0");
    let target = before.symbol("src/queue.rs#push()");
    let before = before.bound(vec![build("one", "index", reference, target)]);
    let answer = between(&before, &with(""));
    assert!(consumers(&answer.result).is_empty());
    let gaps = answer.gaps().iter();
    let told: Vec<_> = gaps
        .map(|gap| {
            (
                gap.path.as_ref().unwrap().as_str(),
                gap.reason,
                gap.site.is_some(),
            )
        })
        .collect();
    // Only a build says where the use led, and nobody read what stands in the macro.
    let expected = [
        ("src/macro.rs", GapReason::UnresolvedName, false),
        ("src/use.rs", GapReason::Other, true),
    ];
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(expected.iter().all(|one| told.contains(one)), "{told:?}");
}

#[test]
fn who_came_through_a_module_that_is_passed_on_no_more_is_broken() {
    let user = "
        fn into { lib::inner::push }
        fn further { lib::inner::deep }
        fn below { lib::inner::parts::cut }
        fn straight { mail::queue::push }
    ";
    let with = |lib: &str| {
        program(&[
            ("lib", lib),
            ("mail/queue", "fn push\npass deep = low::deep\nchild parts"),
            ("mail/queue/parts", "fn cut"),
            ("low", "fn deep"),
            ("use", user),
        ])
    };
    let answer = between(&with("pass inner = mail::queue"), &with(""));
    assert_eq!(
        consumers(&answer.result),
        [
            "broken before 1 use#into calls mail/queue#push",
            "broken before 1 use#further calls low#deep",
            "broken before 1 use#below calls mail/queue/parts#cut",
        ]
    );
    assert!(answer.gaps().is_empty(), "{:?}", answer.gaps());
}
