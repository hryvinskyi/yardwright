use yw_domain::run::view::{PictureDigest, PngSize};

use super::*;

fn commit(digit: &str) -> CommitSha {
    CommitSha::parse(&digit.repeat(40)).unwrap()
}

fn picture(of: &CommitSha) -> Picture {
    let size = PngSize {
        width: 2,
        height: 1,
    };
    let sha256 = PictureDigest::parse(&"0".repeat(64)).unwrap();
    Picture::new(sha256, size, 24, of.clone()).unwrap()
}

#[test]
fn a_view_is_told_by_the_commit_asked_for_and_never_by_the_picture_of_another() {
    let name = |name: &str| ViewName::parse(name).unwrap();
    let (cart, bill, first, second) = (name("cart"), name("bill"), commit("a"), commit("b"));
    let mut pictures = Pictures::default();
    assert!(pictures.is_empty());
    pictures.keep(&cart, Side::Before, picture(&first));
    pictures.keep(&cart, Side::After, picture(&second));
    pictures.miss(&bill, Side::After, NoPicture::Exited(3), &second);
    assert!(!pictures.is_empty());

    let missing = |why: &str| After::Missing(why.to_owned());
    let exited = "The command that takes the picture ended with exit code 3.";
    let not_of_it = "No picture was taken of this commit.";
    assert_eq!(pictures.before(&cart), Some(&picture(&first)));
    assert_eq!(pictures.before(&bill), None);
    for (view, at, after) in [
        (&cart, &second, After::Picture(picture(&second))),
        (&cart, &first, missing(not_of_it)),
        (&bill, &second, missing(exited)),
        (&bill, &first, missing(not_of_it)),
        (&name("other"), &second, missing(not_of_it)),
    ] {
        assert_eq!(pictures.after(view, at), after, "{view} at {at}");
    }

    // A reason is none of the pictures: it is looked for again.
    assert!(pictures.has(&cart, Side::After, &second));
    assert!(!pictures.has(&cart, Side::After, &first));
    assert!(!pictures.has(&bill, Side::After, &second));

    let written = serde_json::to_string(&pictures).unwrap();
    let read: Pictures = serde_json::from_str(&written).unwrap();
    assert_eq!(read, pictures);
}
