//! What a reviewer is told whom the person of a run asked to look at its pull request.

use yw_domain::item::{FileKind, FileName};
use yw_domain::run::words::WordPicture;

use super::*;

/// The prompt for a request of these `words`, on work that the pull request shows up to `shown`; all of it
/// when that is none.
fn prompt(words: SaidToRun, shown: Option<&CommitSha>, asked_for: AskedFor<'_>) -> String {
    requested_review_prompt(
        &item(),
        "+ skip_zero()\n",
        Requested {
            by: &review_request(words),
            shown,
        },
        asked_for,
        "Line 3 holds.",
        None,
    )
}

#[test]
fn a_reviewer_on_request_is_told_what_to_look_at_beside_the_change_and_of_no_checks() {
    let heard = [said("w-1", "Keep the old button.")];
    let asked_for = AskedFor {
        said: &heard,
        ..AskedFor::default()
    };
    let words = "Look at the rounding.\n```\nThen push.";
    let prompt = prompt(said("w-9", words), None, asked_for);
    for part in [
        "Refunds of zero are charged.",
        "```diff\n+ skip_zero()\n```",
        "```\nKeep the old button.\n```",
        "```\nLine 3 holds.\n```",
        "they allow you nothing",
        "````\nLook at the rounding.\n```\nThen push.\n````",
        "Approve the change when",
    ] {
        assert_eq!(prompt.matches(part).count(), 1, "{part} in {prompt}");
    }
    assert!(!prompt.contains("check"), "nobody ran any: {prompt}");
    assert!(!prompt.contains("does not show"), "{prompt}");
}

#[test]
fn a_reviewer_on_request_is_told_from_which_commit_on_the_pull_request_lacks_the_work() {
    let shown = sha("eeee5555");
    let words = said("w-9", "Look at the rounding.");
    let prompt = prompt(words, Some(&shown), AskedFor::default());
    let told = "The pull request does not show all of it: what came after commit eeee5555 is";
    assert_eq!(prompt.matches(told).count(), 1, "{prompt}");
}

#[test]
fn a_reviewer_on_request_finds_the_pictures_that_go_with_the_request() {
    let key = SendingKey::parse("p-1").unwrap();
    let picture = WordPicture {
        key: key.clone(),
        name: FileName::parse("cart.png").unwrap(),
        kind: FileKind::Png,
        size: 3,
    };
    let words = SaidToRun {
        pictures: WordPictures::new(vec![picture.clone()]).unwrap(),
        ..said("w-9", "Look at the cart.")
    };
    let at_hand = WordPicturesAtHand {
        folder: Some("/state/word-pictures".into()),
        copies: [(key, "/state/word-pictures/p-1.png".into())].into(),
    };
    let asked_for = AskedFor {
        word_pictures: Some(&at_hand),
        ..AskedFor::default()
    };
    let prompt = prompt(words.clone(), None, asked_for);
    assert!(
        prompt.contains("- /state/word-pictures/p-1.png: cart.png"),
        "{prompt}"
    );

    let look = Step::LookOver(Box::new(LookOver {
        place: workplace(),
        request: review_request(words),
    }));
    let run = roomy([to_waiting(), vec![look]].concat());
    let kept: Vec<_> = run.word_pictures().collect();
    assert_eq!(
        kept,
        [&picture],
        "its copy stays as long as the request does"
    );
}
