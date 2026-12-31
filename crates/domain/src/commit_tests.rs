//! A commit's name: what one value accepts, wherever a commit is named — a hold, a footprint's merge
//! base, a deployment, a pull request's head.

use crate::commit::CommitSha;

#[test]
fn a_commit_is_named_by_four_to_sixty_four_hexadecimal_digits_kept_in_lowercase() {
    let accepted = [
        ("abcd", "abcd"),
        (" ABC1234 ", "abc1234"),
        (&"f".repeat(64) as &str, &"f".repeat(64) as &str),
    ];
    for (named, kept) in accepted {
        assert_eq!(CommitSha::parse(named).unwrap().as_str(), kept, "{named:?}");
    }
    let sixty_five = "f".repeat(65);
    for refused in ["abc", "", "abcg", "ab cd", sixty_five.as_str()] {
        assert!(CommitSha::parse(refused).is_err(), "{refused:?}");
    }
}

#[test]
fn a_full_name_of_a_commit_has_all_the_digits_of_a_sha_1_or_a_sha_256() {
    let digits = "0123456789ABCDEF".repeat(4);
    let of = |length: usize| digits.get(..length).unwrap();
    for length in [40, 64] {
        let full = CommitSha::parse_full(of(length)).unwrap();
        assert_eq!(full.as_str(), of(length).to_ascii_lowercase());
    }
    for refused in [of(39), of(41), &"g".repeat(40)] {
        assert!(CommitSha::parse_full(refused).is_err(), "{refused:?}");
    }
}
