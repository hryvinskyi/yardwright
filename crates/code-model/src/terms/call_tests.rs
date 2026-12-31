use serde_json::json;

use super::{Call, Callee, Origin, Term, TermKind};
use crate::facts::NamePath;

fn path(name: &str) -> NamePath {
    NamePath {
        candidates: Vec::new(),
        written: name.to_owned(),
    }
}

fn shop() -> Term {
    let kind = TermKind::Named {
        path: path("Shop"),
        arguments: Vec::new(),
    };
    Term::new(kind, None, Origin::Declared)
}

/// Facts are found again by the digest of their text, so that a call without types is written as if
/// there were none.
#[test]
fn a_call_is_written_with_the_types_that_it_gives_and_without_a_word_of_none() {
    let callees = [
        (
            Callee::Path(path("make")),
            json!({"path": {"written": "make"}}),
        ),
        (
            Callee::Member {
                receiver: Box::new(shop()),
                name: "open".to_owned(),
            },
            json!({"member": {"receiver": shop(), "name": "open"}}),
        ),
    ];
    for (callee, mut written) in callees {
        let mut call = Call::of(callee);
        assert_eq!(serde_json::to_value(&call).unwrap(), written);
        call.arguments = vec![shop()];
        written["arguments"] = json!([shop()]);
        assert_eq!(serde_json::to_value(&call).unwrap(), written);
        assert_eq!(serde_json::from_value::<Call>(written).unwrap(), call);
    }
}

#[test]
fn a_call_of_nothing_or_of_two_things_is_none() {
    let made = json!({"written": "make"});
    let member = json!({"receiver": shop(), "name": "open"});
    for broken in [json!({}), json!({"path": made, "member": member})] {
        assert!(serde_json::from_value::<Call>(broken).is_err());
    }
}
