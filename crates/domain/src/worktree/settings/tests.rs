//! What a person can want of a pool of worktrees, how it travels, and whom a change of it takes a
//! worktree from.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::*;
use crate::run::RunKey;
use crate::worktree::{PoolId, WorktreeName};

/// A pool of three, of which nothing but the required is typed.
fn draft() -> PoolDraft {
    PoolDraft {
        count: 3,
        prepare: Some("./scripts/prepare".to_owned()),
        reset: Some("./scripts/reset".to_owned()),
        idle: None,
        idle_after: None,
        root: None,
        prefix: None,
        base: None,
    }
}

fn with(change: impl FnOnce(&mut PoolDraft)) -> PoolDraft {
    let mut draft = draft();
    change(&mut draft);
    draft
}

/// The draft with this text typed into `field`.
fn typed(field: PoolField, text: &str) -> PoolDraft {
    let text = Some(text.to_owned());
    with(|draft| match field {
        PoolField::Count => panic!("the count is no text"),
        PoolField::Prepare => draft.prepare = text,
        PoolField::Reset => draft.reset = text,
        PoolField::Idle => draft.idle = text,
        PoolField::IdleAfter => draft.idle_after = text,
        PoolField::Root => draft.root = text,
        PoolField::Prefix => draft.prefix = text,
        PoolField::Base => draft.base = text,
    })
}

#[test]
fn what_no_pool_can_have_is_named_by_its_field_and_the_rule_it_breaks() {
    use PoolFault::{Character, Empty, Long, NoDuration, NoNames, NoRef, Range};
    use PoolField::{Base, Count, Idle, IdleAfter, Prefix, Prepare, Reset, Root};
    let long = "é".repeat(501);
    // With the number of the last worktree it is one character longer than a name can be.
    let long_names = |draft: &mut PoolDraft| {
        draft.count = 10;
        draft.prefix = Some("a".repeat(63));
    };
    let cases = [
        (with(|draft| draft.count = 0), Count, Range),
        (with(|draft| draft.count = 33), Count, Range),
        (typed(Prepare, " \n "), Prepare, Empty),
        (typed(Reset, &long), Reset, Long),
        (typed(Idle, "stop\tnow"), Idle, Character),
        (typed(IdleAfter, "soon"), IdleAfter, NoDuration),
        (typed(IdleAfter, "0m"), IdleAfter, NoDuration),
        (typed(Root, ""), Root, Empty),
        (typed(Root, "../pool\n"), Root, Character),
        (typed(Prefix, ""), Prefix, Empty),
        (typed(Prefix, "Tree"), Prefix, NoNames),
        (with(long_names), Prefix, NoNames),
        (typed(Base, "--force"), Base, NoRef),
        (typed(Base, "origin/main now"), Base, NoRef),
    ];
    for (draft, field, why) in cases {
        let refused = Err(PoolFieldRefused { field, why });
        assert_eq!(draft.parse(), refused, "{draft:?}");
    }
}

#[test]
fn what_reaches_the_bounds_and_no_further_is_wanted_as_it_was_typed() {
    let command = format!("{}\n{}", "a".repeat(499), "b".repeat(500));
    let prefix = "a".repeat(62);
    let draft = PoolDraft {
        count: 32,
        reset: None,
        idle_after: Some("1s".to_owned()),
        prefix: Some(prefix.clone()),
        ..typed(PoolField::Prepare, &command)
    };
    let wanted = draft.parse().unwrap();
    assert_eq!(wanted.count(), 32);
    let texts: Vec<_> = PoolField::ALL
        .into_iter()
        .filter_map(|field| Some((field, wanted.text(field)?)))
        .collect();
    let as_typed = [
        (PoolField::Prepare, command.as_str()),
        (PoolField::IdleAfter, "1s"),
        (PoolField::Prefix, &prefix),
    ];
    // Whether there may be no command to reset is for whoever has the file to say.
    assert_eq!(texts, as_typed);
}

/// `value` as it travels, once what is read of that is `value` again.
fn on_the_wire<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T) -> Value {
    let told = serde_json::to_value(value).unwrap();
    assert_eq!(serde_json::from_value::<T>(told.clone()).unwrap(), *value);
    told
}

fn key(run: &str) -> RunKey {
    run.parse().unwrap()
}

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn an_ask_for_a_change_names_every_field() {
    let change = PoolWant::Change {
        key: "change-1".parse().unwrap(),
        seen: DIGEST.parse().unwrap(),
        wanted: Box::new(typed(PoolField::Root, "../pool")),
        despite: BTreeSet::from([key("r-1")]),
    };
    let told = json!({
        "want": "change",
        "key": "change-1",
        "seen": DIGEST,
        "wanted": {
            "count": 3,
            "prepare": "./scripts/prepare",
            "reset": "./scripts/reset",
            "idle": null,
            "idle_after": null,
            "root": "../pool",
            "prefix": null,
            "base": null,
        },
        "despite": ["r-1"],
    });
    assert_eq!(on_the_wire(&change), told);
    // A key of the file goes where nothing is typed, so a field that is only forgotten is not that.
    for field in PoolField::ALL {
        let mut less = told.clone();
        let fields = less["wanted"].as_object_mut().unwrap();
        assert!(fields.remove(field.as_str()).is_some(), "{field:?}");
        assert!(serde_json::from_value::<PoolWant>(less).is_err());
    }
}

fn standing(says: PoolSays) -> StandingPool {
    StandingPool {
        says,
        defaults: PoolDefaults::with_root(Some("/home/alice/widgets-worktrees".to_owned())),
        digest: DIGEST.parse().unwrap(),
        made: vec!["change-1".parse().unwrap()],
        worktrees: None,
        left_in: None,
    }
}

#[test]
fn an_answer_says_the_fields_of_the_pool_or_that_there_is_none_with_what_holds_by_default() {
    let shown = |field, text: &str| StandingField::of(field, text.to_owned());
    let fields = PoolFields {
        count: 3,
        prepare: shown(PoolField::Prepare, "./scripts/prepare"),
        reset: shown(PoolField::Reset, &"a".repeat(1001)),
        idle: None,
        idle_after: Some(shown(PoolField::IdleAfter, "1h")),
        root: Some(shown(PoolField::Root, "../pool")),
        // The page would take it for a field in which nothing is typed.
        prefix: Some(shown(PoolField::Prefix, "")),
        base: None,
    };
    let says = json!({ "fields": {
        "count": 3,
        "prepare": { "is": "./scripts/prepare" },
        "reset": "in_file",
        "idle": null,
        "idle_after": { "is": "1h" },
        "root": { "is": "../pool" },
        "prefix": "in_file",
        "base": null,
    } });
    let told = |says, worktrees| {
        json!({
            "says": says,
            "defaults": {
                "root": "/home/alice/widgets-worktrees",
                "prefix": "worktree",
                "base": "origin/main",
                "idle_after": "30m",
            },
            "digest": DIGEST,
            "made": ["change-1"],
            "worktrees": worktrees,
        })
    };
    let mut pool = standing(PoolSays::Fields(fields));
    pool.worktrees = Some(PoolWorktrees {
        ready: 2,
        preparing: true,
    });
    let mut told_pool = told(says, json!({ "ready": 2, "preparing": true }));
    let stands = |pool: &StandingPool| on_the_wire(&PoolAnswer::Stands(Box::new(pool.clone())));
    assert_eq!(stands(&pool), json!({ "stands": told_pool }));
    pool.left_in = Some("/home/alice/pool".to_owned());
    told_pool["left_in"] = json!("/home/alice/pool");
    assert_eq!(stands(&pool), json!({ "stands": told_pool }));
    let changed = PoolRefusal::Changed(Box::new(standing(PoolSays::None)));
    let refused = PoolAnswer::Refused(changed);
    let none = told(json!("none"), Value::Null);
    assert_eq!(
        on_the_wire(&refused),
        json!({ "refused": { "changed": none } })
    );
}

#[test]
fn an_answer_that_shows_no_pool_says_why() {
    let closed = PoolAnswer::Closed(PoolClosed::Unusable);
    assert_eq!(on_the_wire(&closed), json!({ "closed": "unusable" }));
    let refused = typed(PoolField::Base, "-").parse().unwrap_err();
    let runs = change(None, three()).made_despite(&BTreeSet::from([key("r-1")]), &BTreeSet::new());
    for (refusal, told) in [
        (PoolRefusal::Linked, json!("linked")),
        (PoolRefusal::NotWritten, json!("not_written")),
        (
            PoolRefusal::Field(refused),
            json!({ "field": { "field": "base", "why": "no_ref" } }),
        ),
        (
            PoolRefusal::RunsAtWork(runs.unwrap_err()),
            json!({ "runs_at_work": { "runs": [{ "run": "r-1", "why": "own_tree" }] } }),
        ),
    ] {
        assert_eq!(on_the_wire(&refusal), told);
    }
}

/// A page has words for each of them.
#[test]
fn every_rule_has_a_name_of_its_own() {
    for (why, name) in [
        (PoolFault::Empty, "empty"),
        (PoolFault::Long, "long"),
        (PoolFault::Character, "character"),
        (PoolFault::Range, "range"),
        (PoolFault::NoNames, "no_names"),
        (PoolFault::NoDuration, "no_duration"),
        (PoolFault::NoRef, "no_ref"),
        (PoolFault::InsideCheckout, "inside_checkout"),
        (PoolFault::AroundCheckout, "around_checkout"),
        (PoolFault::NoParent, "no_parent"),
        (PoolFault::NotWritable, "not_writable"),
        (PoolFault::InFile, "in_file"),
    ] {
        assert_eq!(on_the_wire(&why), json!(name));
    }
}

/// `worktree1` to `worktree3` in one directory.
fn three() -> PoolPlace {
    PoolPlace {
        pool: PoolId::parse("a1").unwrap(),
        prefix: "worktree".to_owned(),
        count: 3,
    }
}

fn change(before: Option<PoolPlace>, after: PoolPlace) -> PoolChange {
    PoolChange { before, after }
}

/// The worktrees that a change of a pool of three takes from who holds the first and the third of it,
/// and one that was left behind when the pool was made smaller, each with the field that does.
fn taken(after: PoolPlace) -> Vec<(String, PoolField)> {
    let holders = ["worktree1", "worktree3", "worktree7"].map(|name| {
        let holder = "a session of bob\nsince noon".to_owned();
        (WorktreeName::parse(name).unwrap(), holder)
    });
    let change = change(Some(three()), after);
    let taken = change.held_by(&BTreeMap::from(holders));
    assert_eq!(change.concerns_holders(), taken.is_err());
    let Err(held) = taken else {
        return Vec::new();
    };
    let told = on_the_wire(&PoolRefusal::Held(held));
    let worktrees = told["held"]["worktrees"].as_array().unwrap();
    worktrees
        .iter()
        .map(|held| {
            assert_eq!(held["holder"], "a session of bob since noon");
            let name = held["name"].as_str().unwrap().to_owned();
            (name, serde_json::from_value(held["field"].clone()).unwrap())
        })
        .collect()
}

#[test]
fn a_held_worktree_keeps_the_pool_from_a_change_that_takes_it_away() {
    use PoolField::{Count, Prefix, Root};
    let all = |field| {
        ["worktree1", "worktree3", "worktree7"]
            .map(|name| (name.to_owned(), field))
            .to_vec()
    };
    let elsewhere = PoolPlace {
        pool: PoolId::parse("b2").unwrap(),
        ..three()
    };
    let renamed = PoolPlace {
        prefix: "tree".to_owned(),
        ..three()
    };
    assert_eq!(taken(elsewhere), all(Root));
    assert_eq!(taken(renamed), all(Prefix));
    let of = |count| PoolPlace { count, ..three() };
    assert_eq!(taken(of(2)), [("worktree3".to_owned(), Count)]);
    assert_eq!(taken(of(4)), []);
    assert_eq!(taken(three()), []);
    // Nobody holds the worktree that goes.
    let first = WorktreeName::parse("worktree1").unwrap();
    let first = BTreeMap::from([(first, "a session of bob".to_owned())]);
    assert_eq!(change(Some(three()), of(2)).held_by(&first), Ok(()));
}

#[test]
fn a_change_that_gives_the_pool_other_worktrees_has_them_prepared_and_leaves_those_it_had() {
    let elsewhere = PoolPlace {
        pool: PoolId::parse("b2").unwrap(),
        count: 1,
        ..three()
    };
    let renamed = PoolPlace {
        prefix: "tree".to_owned(),
        ..three()
    };
    let of = |count| PoolPlace { count, ..three() };
    // What was, what is to be, whether it adds worktrees and whether it leaves those there were.
    for (before, after, adds, leaves) in [
        (None, three(), true, false),
        (Some(three()), elsewhere, true, true),
        (Some(three()), renamed, true, true),
        (Some(three()), of(4), true, false),
        (Some(three()), three(), false, false),
        (Some(three()), of(2), false, false),
    ] {
        let change = change(before, after);
        let told = (change.adds_worktrees(), change.leaves_worktrees());
        assert_eq!(told, (adds, leaves), "{change:?}");
    }
}

#[test]
fn a_new_pool_stands_in_the_way_of_every_run_with_a_tree_of_its_own() {
    let runs = |runs: &[&str]| runs.iter().map(|run| key(run)).collect::<BTreeSet<_>>();
    let own = runs(&["r-1", "r-2"]);
    let new = change(None, three());
    assert!(new.made_despite(&own, &runs(&["r-1"])).is_err());
    assert_eq!(new.made_despite(&own, &own), Ok(own.clone()));
    let elsewhere = PoolPlace {
        prefix: "tree".to_owned(),
        ..three()
    };
    let moved = change(Some(three()), elsewhere);
    assert_eq!(moved.made_despite(&own, &BTreeSet::new()), Ok(runs(&[])));
}
