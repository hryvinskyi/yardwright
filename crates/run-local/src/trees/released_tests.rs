use std::cmp::Ordering;

use super::{highest, in_order, parts, tags_of};

/// Orders two tags as far as their names tell. The other way round it is the same.
fn told(one: &str, other: &str) -> Option<Ordering> {
    let (first, second) = (parts(one), parts(other));
    let order = in_order(&first, &second);
    assert_eq!(in_order(&second, &first), order.map(Ordering::reverse));
    order
}

/// Orders two tags whose names tell it.
fn by_version(one: &str, other: &str) -> Ordering {
    told(one, other).unwrap()
}

#[test]
fn the_last_release_is_the_one_with_the_highest_version() {
    let in_order = [
        "release-2026-12-9",
        "release-2026-12-31",
        "release-2026-12-31-2",
        "v0.9.1",
        "v0.10.0-rc.2",
        "v0.10.0-rc.10",
        "v0.10.0",
        "v0.10.0-hotfix1",
        "v0.10.0.1",
        "v0.010.1",
        "v2026.12.9",
        "v2026.12.33",
    ];
    for pair in in_order.windows(2) {
        assert!(by_version(pair[0], pair[1]).is_lt(), "{pair:?}");
        assert!(by_version(pair[1], pair[0]).is_gt(), "{pair:?}");
    }
}

#[test]
fn a_word_puts_a_tag_before_the_version_unless_it_is_one_for_what_comes_after() {
    for before in [
        "2.0-dev",
        "2.0-nightly.7",
        "2.0-snapshot",
        "2.0-canary.1",
        "2.0a1",
        "2.0-alpha",
        "2.0b2",
        "2.0-beta3",
        "2.0-pre",
        "2.0.preview1",
        "2.0rc1",
        "2.0-RC1",
        "2.0.CR1",
        "2.0-M1",
        "2.0-b.1",
        "2.0.a.2",
        "2.0-b-1",
        "2.0_b_1",
        "2.0-milestone2",
        "2.0-ea",
        "2.0-next.3",
    ] {
        assert!(by_version(before, "2.0").is_lt(), "{before}");
        assert!(by_version("1.9-p3", before).is_lt(), "{before}");
    }
    for after in [
        "2.0-p1",
        "2.0-patch2",
        "2.0-1",
        "2.0a",
        "2.0b",
        "2.0-b+1",
        "2.0_fix",
        "2.0.Final",
        "2.0+tryout.5",
    ] {
        assert!(by_version(after, "2.0").is_gt(), "{after}");
        assert!(by_version(after, "2.0.1").is_lt(), "{after}");
    }
    let stages = ["2.0.dev4", "2.0a2", "2.0-beta1", "2.0-pre1", "2.0-rc1"];
    let letters = ["2.0", "2.0a", "2.0a.1", "2.0b", "2.0z", "2.0.1"];
    let patches = ["2.0", "2.0-p", "2.0-p1", "2.0-p.2", "2.0-p3"];
    let betas = ["2.0-b.1", "2.0-b-2", "2.0b3", "2.0_b_4", "2.0-b5"];
    let candidates = ["2.0-rc1", "2.0-rc-2", "2.0rc-3", "2.0-rc.4", "2.0"];
    for pair in [&stages[..], &letters, &patches, &betas, &candidates]
        .iter()
        .flat_map(|all| all.windows(2))
    {
        assert!(by_version(pair[0], pair[1]).is_lt(), "{pair:?}");
    }
}

#[test]
fn the_names_leave_open_how_a_word_that_is_not_known_or_another_one_stands_to_the_rest() {
    for tag in ["2.0-tryout", "2.0-hf1", "2.0hf.2"] {
        for beside in ["2.0", "2.0-rc1", "2.0-1", "2.0-sp2", "2.0-acme3"] {
            assert_eq!(told(tag, beside), None, "{tag} {beside}");
        }
        assert!(by_version(tag, "2.0.1").is_lt(), "{tag}");
        assert!(by_version(tag, "1.9-hf7").is_gt(), "{tag}");
    }
    assert!(by_version("2.0-hf1", "2.0-hf2").is_lt());
    assert_eq!(told("2.0-p1", "2.0-hotfix2"), None);
    assert_eq!(told("2.0-p1", "2.0-2"), None);
    assert_eq!(told("2.0a", "2.0-p1"), None);
    assert_eq!(told("2.0a", "2.0-2"), None);
    // A number behind a word counts it, and another word there says nothing beside that. So does one in front.
    for (numbered, named) in [
        ("2.0-hotfix-3", "2.0-hotfix-login"),
        ("2.0-hotfix3", "2.0-hotfix-login"),
        ("2.0-rc-1", "2.0-rc-final"),
        ("2.0-rc-1", "2.0-rc-a"),
        ("k8s-app-1.9", "k8s-app-v2.0"),
        ("app-1.9", "app-v2.0"),
        ("1.9", "v2.0"),
    ] {
        assert_eq!(told(numbered, named), None, "{numbered} {named}");
    }
}

#[test]
fn the_highest_tags_are_those_that_no_other_one_is_known_to_come_after() {
    let highest_of = |tags: &[&str]| -> Vec<String> {
        let tags: Vec<String> = tags.iter().map(ToString::to_string).collect();
        highest(tags.iter()).into_iter().cloned().collect()
    };
    let open = ["2.0", "2.0-hf2", "2.0-acme1"];
    assert_eq!(
        highest_of(&["1.9", "2.0", "2.0-hf1", "2.0-hf2", "2.0-acme1", "2.0-rc1"]),
        open
    );
    assert_eq!(
        highest_of(&["2.0-hf1", "2.0", "2.0.1", "2.0-p3"]),
        ["2.0.1"]
    );
}

#[test]
fn a_tag_with_a_message_stands_for_the_commit_behind_it() {
    let listed = "aa\trefs/tags/v1\n\trefs/tags/v1^{}\nbb\trefs/tags/v2\ncc\trefs/tags/v2^{}";
    let tags = tags_of(listed);
    assert_eq!((tags["v1"].as_str(), tags["v2"].as_str()), ("aa", "cc"));
}
