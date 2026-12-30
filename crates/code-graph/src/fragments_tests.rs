use std::fs;
use std::process::Command;

use yw_code_languages::Languages;
use yw_code_model::answer::TextOrigin;

use super::of;
use crate::asking::Asking;
use crate::git::Repo;
use crate::graph::Graph;
use crate::source::Files;
use crate::view::{Fixed, View};

/// So many letters that no answer shows a line of them whole.
const LONG: usize = 10_000;

#[test]
fn a_text_is_only_given_of_the_file_that_was_read_and_never_a_whole_long_line() {
    let temp = tempfile::tempdir().unwrap();
    let write = |text: &str| fs::write(temp.path().join("a.rs"), text).unwrap();
    let made = Command::new("git")
        .current_dir(temp.path())
        .args(["init", "-q"])
        .status();
    assert!(made.unwrap().success());
    write(&format!("fn a() {{ \"{}\"; }}\n", "é".repeat(LONG)));
    let graph = Graph::open(temp.path(), None, Languages::standard()).unwrap();
    let answer = graph.explore(&View::Working, "a()", &Asking::default());
    let definition = answer.unwrap().result.nodes.remove(0);
    let repo = Repo::discover(temp.path()).unwrap();
    let languages = Languages::standard();
    let texts = || {
        let files = Files::of(&repo, &languages, &Fixed::Working).unwrap();
        of([&definition], &files).remove(0)
    };

    let text = texts().text.unwrap();
    assert!(text.starts_with("fn a() { \"éé"), "{text}");
    assert!(text.len() < LONG, "{}", text.len());

    write(&format!("fn b() {{ \"{}\"; }}\n", "e".repeat(2 * LONG)));
    let gone = texts();
    assert_eq!((gone.text, gone.origin), (None, TextOrigin::None));
}
