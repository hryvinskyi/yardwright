use super::{by_version, tags_of};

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
fn only_a_word_for_a_version_that_is_tried_out_puts_a_tag_before_the_version() {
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
    ] {
        assert!(by_version(before, "2.0").is_lt(), "{before}");
        assert!(by_version("1.9-p3", before).is_lt(), "{before}");
    }
    for after in ["2.0-p1", "2.0-1", "2.0a", "2.0b", "2.0_fix", "2.0+build5"] {
        assert!(by_version(after, "2.0").is_gt(), "{after}");
        assert!(by_version(after, "2.0.1").is_lt(), "{after}");
    }
    let stages = [
        "2.0.dev4",
        "2.0a2",
        "2.0-beta1",
        "2.0-pre1",
        "2.0-rc1",
        "2.0rc2",
    ];
    for pair in stages.windows(2) {
        assert!(by_version(pair[0], pair[1]).is_lt(), "{pair:?}");
    }
}

#[test]
fn a_tag_with_a_message_stands_for_the_commit_behind_it() {
    let listed = "aa\trefs/tags/v1\n\trefs/tags/v1^{}\nbb\trefs/tags/v2\ncc\trefs/tags/v2^{}";
    let tags = tags_of(listed);
    assert_eq!((tags["v1"].as_str(), tags["v2"].as_str()), ("aa", "cc"));
}
