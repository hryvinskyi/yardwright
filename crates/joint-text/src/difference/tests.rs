use super::*;
use crate::{JointText, Writer};

/// `old` with the pieces replaced.
fn replaced(old: &str, puts: &[Put]) -> String {
    let mut text = old.to_owned();
    for put in puts.iter().rev() {
        text.replace_range(put.at.clone(), &put.text);
    }
    text
}

#[test]
fn the_pieces_make_the_other_text() {
    let long = "word ".repeat(MOST_WORDS);
    let cases = [
        ("", ""),
        ("", "New.\n"),
        ("Old.\n", ""),
        ("One.\nTwo.\nThree.\n", "One.\nTwo and a half.\nThree."),
        ("Ціна 10 €.\n", "Ціна — 12 €.\n"),
        ("a 😀 b", "a 😁 b"),
        (long.as_str(), "short"),
    ];
    for (old, new) in cases {
        assert_eq!(replaced(old, &between(old, new)), new, "{old:?}");
    }
    let words = ["fee", "ціна", " ", "\n", "😀", ".", "é"];
    let text = || {
        let words = (0..fastrand::usize(..40)).map(|_| words[fastrand::usize(..words.len())]);
        words.collect::<String>()
    };
    for _ in 0..2000 {
        let (old, new) = (text(), text());
        assert_eq!(replaced(&old, &between(&old, &new)), new, "{old:?}");
    }
}

/// Somebody writes into a line of which somebody else replaces one word: both are in the text then.
#[test]
fn a_word_replaced_leaves_what_is_written_beside_it() {
    let begun = JointText::begun("The fee is ten euro.\n", Writer::of(1)).unwrap();
    let state = begun.state().unwrap();
    let written = JointText::kept(&state, [], Writer::of(2)).unwrap();
    let put = Put {
        at: 7..7,
        text: " for guests".to_owned(),
    };
    let change = written.replace(&[put]).unwrap().unwrap();
    let agent = JointText::kept(&state, [], Writer::of(3)).unwrap();
    agent.turn_into("The fee is twelve euro.\n").unwrap();
    agent.put_all([change.as_slice()]).unwrap();
    assert_eq!(
        agent.text().unwrap(),
        "The fee for guests is twelve euro.\n"
    );
}
