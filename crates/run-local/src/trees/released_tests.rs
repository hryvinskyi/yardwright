use super::{by_version, tags_of};

#[test]
fn the_last_release_is_the_one_with_the_highest_version() {
    let in_order = [
        "release-2026-12-9",
        "release-2026-12-31",
        "v0.9.1",
        "v0.10.0-rc.2",
        "v0.10.0-rc.10",
        "v0.10.0",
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
fn a_tag_with_a_message_stands_for_the_commit_behind_it() {
    let listed = "aa\trefs/tags/v1\n\trefs/tags/v1^{}\nbb\trefs/tags/v2\ncc\trefs/tags/v2^{}";
    let tags = tags_of(listed);
    assert_eq!((tags["v1"].as_str(), tags["v2"].as_str()), ("aa", "cc"));
}
