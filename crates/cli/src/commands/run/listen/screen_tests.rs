use super::*;
use crate::failure::Kind;

/// Where a listener writes, which a person sees or not.
struct Writes {
    to_a_person: bool,
}

impl Screen for Writes {
    fn is_terminal(&self) -> bool {
        self.to_a_person
    }
}

#[test]
fn a_code_is_shown_to_a_person_alone_and_whoever_wants_it_elsewhere_is_told_what_to_do() {
    let to = |to_a_person| for_a_person(&Writes { to_a_person });
    assert_eq!(to(true), Ok(()));
    let refused = to(false).unwrap_err();
    assert_eq!(refused.kind, Kind::Config);
    assert_eq!(refused.code, "no_terminal");
    for way_on in ["in a terminal", "without --commands-from-browser"] {
        assert!(refused.message.contains(way_on), "{}", refused.message);
    }
}
