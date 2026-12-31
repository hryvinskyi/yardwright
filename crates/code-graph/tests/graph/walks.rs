//! How far an answer goes, and how it is gone on with.

use yw_code_graph::{Asking, Error, Limits, View};
use yw_code_model::answer::Continuation;
use yw_code_model::gaps::StopReason;
use yw_code_model::place::Place;
use yw_code_model::reader::Budget;

use crate::support::{Checkout, gaps, links, path, uses};

fn within(depth: u32, limit: usize) -> Asking<'static> {
    Asking {
        limits: Limits {
            depth,
            limit,
            ..Limits::default()
        },
        ..Asking::default()
    }
}

#[test]
fn a_circle_and_a_popular_definition_are_bounded_and_the_rest_is_asked_for() {
    let checkout = Checkout::of(&[(
        "circle.js",
        "function a() { b(); }\nfunction b() { a(); }\nfunction c() { a(); }\n",
    )]);
    let ask = |asking: &Asking<'_>| {
        checkout
            .graph
            .explore(&View::Working, "circle.js#a", asking)
            .unwrap()
    };
    let whole = ask(&within(8, 40));
    let mut all = links(&whole);
    all.sort();
    assert_eq!(
        all,
        [
            "circle.js#a calls circle.js#b",
            "circle.js#b calls circle.js#a",
            "circle.js#c calls circle.js#a",
        ]
    );
    assert_eq!((whole.stopped(), &whole.more), (None, &None));
    assert!(links(&ask(&within(0, 1))).is_empty());

    let mut part = ask(&within(8, 1));
    assert_eq!(part.stopped(), Some(StopReason::Nodes));
    let mut told = links(&part);
    let mut parts = 1;
    while let Some(more) = part.more.take() {
        part = ask(&Asking {
            more: Some(&more),
            ..within(8, 1)
        });
        told.extend(links(&part));
        parts += 1;
        assert!(parts <= 10, "the parts go on and on");
    }
    told.sort();
    told.dedup();
    assert_eq!(told, all);
    assert!(parts > 1);
}

#[test]
fn a_part_is_no_longer_than_was_asked_and_the_next_goes_on_where_it_ended() {
    let callers: String = (0..12)
        .map(|nth| format!("function caller{nth}() {{ send(); }}\n"))
        .collect();
    let checkout = Checkout::of(&[("post.js", &format!("function send() {{}}\n{callers}"))]);
    let ask = |bytes, more: Option<&Continuation>| {
        let limits = Limits {
            bytes,
            ..Limits::default()
        };
        let asking = Asking {
            limits,
            more,
            ..Asking::default()
        };
        let answer = checkout
            .graph
            .explore(&View::Working, "post.js#send", &asking);
        let answer = answer.unwrap();
        let length = serde_json::to_string(&answer).unwrap().len();
        assert!(length <= bytes, "{length} of {bytes}");
        answer
    };
    let whole = ask(1024 * 1024, None);
    assert_eq!((whole.stopped(), links(&whole).len()), (None, 12));

    let mut part = ask(4096, None);
    assert_eq!(part.stopped(), Some(StopReason::Size));
    let mut told = links(&part);
    while let Some(more) = part.more.take() {
        part = ask(4096, Some(&more));
        told.extend(links(&part));
    }
    assert_eq!(told, links(&whole));
}

#[test]
fn a_call_that_is_made_does_not_hide_a_longer_way_back_to_callers() {
    let checkout = Checkout::of(&[
        (
            "Cargo.toml",
            "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
        ),
        (
            "src/lib.rs",
            "fn send() { record(); }\nfn retry() { send(); }\nfn record() { retry(); }\nfn start() { record(); }\n",
        ),
    ]);
    let answer = checkout
        .graph
        .explore(&View::Working, "send()", &within(3, 12))
        .unwrap();
    let found = links(&answer);
    let far = "src/lib.rs#start calls src/lib.rs#record";
    let at = found.iter().position(|link| link == far).unwrap();
    assert_eq!(answer.result.links[at].distance(), 3);
}

#[test]
fn a_chain_that_is_too_long_to_follow_says_where_its_last_call_is_not_known() {
    let chain = ".with_item()".repeat(420);
    let text = format!(
        "pub struct Bag;\nimpl Bag {{\n    pub fn with_item(self) -> Self {{ self }}\n    pub fn finish(self) {{}}\n}}\npub fn run() {{ Bag{chain}.finish(); }}\n"
    );
    let checkout = Checkout::of(&[
        (
            "Cargo.toml",
            "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
        ),
        ("src/lib.rs", &text),
    ]);
    let answer = checkout.explore("Bag::finish");
    assert_eq!(gaps(&answer), ["TermTooLarge src/lib.rs:6"]);
}

struct Ended;

impl Budget for Ended {
    fn stop(&self) -> Option<StopReason> {
        Some(StopReason::Time)
    }
}

#[test]
fn a_question_ends_with_the_time_of_the_caller_and_what_was_read_stays_whole() {
    let checkout = Checkout::of(&[(
        "code.php",
        "<?php\nfunction send() {}\nfunction run() { send(); }\n",
    )]);
    let asking = Asking {
        budget: &Ended,
        ..Asking::default()
    };
    let ask = |asking: &Asking<'_>| checkout.graph.explore(&View::Working, "send()", asking);
    match ask(&asking) {
        Ok(answer) => assert_eq!(answer.stopped(), Some(StopReason::Time)),
        Err(error) => assert!(matches!(error, Error::Question(_)), "{error:?}"),
    }
    // The time of a question is no part of reading the files.
    assert!(checkout.graph.status(&View::Working).unwrap().current);
    assert_eq!(
        uses(&ask(&Asking::default()).unwrap()),
        ["code.php#run calls code.php#send"]
    );
}

#[test]
fn the_type_at_a_place_is_that_of_the_declared_result() {
    let text = "<?php\nclass Store { function close(): void {} }\nclass App {\n    function store(): Store { return new Store(); }\n    function run() { $s = 'Привіт 🌍'; $store = $this->store(); $store->close(); }\n}\n";
    let checkout = Checkout::of(&[("app.php", text)]);
    let line = text.lines().nth(4).unwrap();
    let column = u32::try_from(line.rfind("$store->").unwrap()).unwrap() + 1;
    let ask = |place| {
        let asking = Asking::default();
        checkout
            .graph
            .type_at(&View::Working, &path("app.php"), place, asking.budget)
    };
    let answer = ask(Place { line: 5, column }).unwrap();
    let names: Vec<_> = answer
        .result
        .variants
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["Store"]);
    let beyond = Place {
        line: 50,
        column: 1,
    };
    assert!(matches!(ask(beyond), Err(Error::Place { .. })));
}
