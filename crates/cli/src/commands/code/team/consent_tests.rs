//! Who may say that a published commit is replaced.

use std::io;

use yw_code_graph::Order;
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;

use super::{Replacing, agreed};
use crate::commands::secret_input::TokenInput;

/// Somebody at a terminal, or nobody.
struct Person(Option<&'static str>);

impl TokenInput for Person {
    fn is_terminal(&self) -> bool {
        self.0.is_some()
    }

    fn hidden_line(&mut self, _prompt: &str) -> io::Result<String> {
        panic!("nothing is secret here")
    }

    fn visible_line(&mut self, _prompt: &str) -> io::Result<String> {
        Ok(format!("{}\n", self.0.unwrap()))
    }

    fn everything(&mut self) -> io::Result<String> {
        panic!("a pipe cannot say yes")
    }

    fn warn(&mut self, _text: &str) {}
}

#[test]
fn only_the_yes_of_a_person_replaces_a_published_commit() {
    let branch = BranchName::parse("feature/\u{202e}gnihton").unwrap();
    let [published, revision] = ["a", "b"].map(|digit| Revision::parse(&digit.repeat(40)).unwrap());
    let replacing = Replacing {
        branch: &branch,
        published: &published,
        revision: &revision,
        order: Order::Before,
    };
    let cases = [
        (Some("yes"), None),
        (Some("no"), Some("not_confirmed")),
        (Some(""), Some("not_confirmed")),
        (None, Some("no_terminal")),
    ];
    for (says, refused) in cases {
        let mut told = String::new();
        let done = agreed(&replacing, &mut Person(says), &mut |line| {
            told.push_str(line)
        });
        let code = done.as_ref().err().map(|failure| failure.code.as_str());
        assert_eq!(code, refused, "{says:?}");
        // A person sees what is replaced and that it is the newer one.
        let is_told = told.contains(published.as_str()) && told.contains("older");
        assert_eq!(is_told, says.is_some(), "{told}");
        // The name of a branch cannot turn around what they are asked.
        let failed = done.err().map(|failure| failure.message);
        let all = format!("{told}{}", failed.unwrap_or_default());
        assert!(all.contains("⟨U+202E⟩gnihton"), "{all:?}");
        assert!(!all.contains('\u{202e}'), "{all:?}");
    }
}
