use super::remade_merges::is_able;

#[test]
fn git_makes_merges_without_a_tree_from_version_2_41_on() {
    for (said, able) in [
        ("git version 2.40.9", false),
        ("git version 2.41.0", true),
        ("git version 2.54.0 (Apple Git-157)", true),
        ("git version 3.0.1", true),
        ("git version unknown", false),
    ] {
        assert_eq!(is_able(said), able, "{said}");
    }
}
