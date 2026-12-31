use super::remotes::Wanted;

#[test]
fn a_branch_is_in_the_way_of_its_own_name_and_of_those_on_its_path() {
    let beneath = Wanted::AllBeneath("alice/42");
    let itself = Wanted::Itself("alice/42");
    for (branch, of_itself, of_those_beneath) in [
        ("alice/42", true, true),
        ("Alice/42", true, true),
        ("alice", true, true),
        ("ALICE", true, true),
        ("alice/42/zero", true, false),
        ("alice/42-zero", false, false),
        ("alice/4", false, false),
        ("ali", false, false),
    ] {
        assert_eq!(itself.is_kept_from_by(branch), of_itself, "{branch}");
        assert_eq!(
            beneath.is_kept_from_by(branch),
            of_those_beneath,
            "{branch}"
        );
    }
    assert!(Wanted::Itself("bob/I\u{308}").is_kept_from_by("bob/\u{ef}"));
}
