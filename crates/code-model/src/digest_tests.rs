use crate::digest::{Digest, Digester, digest_of_rows};

fn of_parts(parts: &[&str]) -> Digest {
    let mut digester = Digester::new();
    for part in parts {
        digester.part(part.as_bytes());
    }
    digester.finish()
}

#[test]
fn what_stands_in_which_part_changes_the_digest() {
    assert_eq!(of_parts(&["ab", "c"]), of_parts(&["ab", "c"]));
    for other in [&["a", "bc"][..], &["abc"], &["ab", "c", ""], &["c", "ab"]] {
        assert_ne!(of_parts(&["ab", "c"]), of_parts(other), "{other:?}");
    }
}

#[test]
fn a_digest_is_told_as_sha_256_tells_it_and_read_back_from_that_spelling_only() {
    let known = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(Digest::of(b"abc").to_string(), known);
    assert_eq!(Digest::parse(known), Ok(Digest::of(b"abc")));
    for text in [&known.to_uppercase(), "ba78", &"é".repeat(32), ""] {
        assert!(Digest::parse(text).is_err(), "{text:?}");
    }
}

#[test]
fn the_digest_of_a_list_does_not_depend_on_the_order_it_was_gathered_in() {
    let digest = |rows: &[&str]| digest_of_rows(rows).unwrap();
    assert_eq!(digest(&["a", "b"]), digest(&["b", "a"]));
    assert_ne!(digest(&["a", "b"]), digest(&["a"]));
    assert_ne!(digest(&["a", "a"]), digest(&["a"]));
}
