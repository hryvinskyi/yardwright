use super::PublicationState::{self, Abandoned, Checking, Published, Receiving, Refused};
use super::{Refusal, Requirements};
use crate::names::Language;
use crate::reader::{Coverage, CoverageLevel, LanguageCoverage};

#[test]
fn a_publication_moves_only_forward_and_an_ended_one_not_at_all() {
    let published = Published { generation: 7 };
    let refused = Refused {
        reason: Refusal::Incomplete,
    };
    // What each step makes of a state; `None` where it is refused.
    type Row = (PublicationState, [Option<PublicationState>; 5]);
    let table: [Row; 6] = [
        (
            Receiving,
            [
                Some(Receiving),
                Some(Checking),
                None,
                Some(refused),
                Some(Abandoned),
            ],
        ),
        (
            Checking,
            [
                None,
                // A check that a restart broke off is taken up again.
                Some(Checking),
                Some(published),
                Some(refused),
                Some(Abandoned),
            ],
        ),
        (published, [None; 5]),
        (refused, [None; 5]),
        (Abandoned, [None; 5]),
        (PublicationState::Other, [None; 5]),
    ];
    for (state, [received, checked, done, turned_down, given_up]) in table {
        assert_eq!(state.receive().ok(), received, "receive in {state:?}");
        assert_eq!(state.check().ok(), checked, "check in {state:?}");
        assert_eq!(state.publish(7).ok(), done, "publish in {state:?}");
        assert_eq!(
            state.refuse(Refusal::Incomplete).ok(),
            turned_down,
            "refuse in {state:?}"
        );
        assert_eq!(state.abandon().ok(), given_up, "abandon in {state:?}");
    }
}

#[test]
fn a_required_level_is_met_when_no_file_of_the_language_stays_below_it() {
    let coverage = Coverage {
        languages: [(
            Language::rust(),
            LanguageCoverage {
                syntax: 1,
                declared: 2,
                semantic: 4,
            },
        )]
        .into(),
        unread: 0,
    };
    for (language, level, short) in [
        (Language::rust(), CoverageLevel::Syntax, None),
        (Language::rust(), CoverageLevel::Declared, Some(1)),
        (Language::rust(), CoverageLevel::Semantic, Some(3)),
        (Language::php(), CoverageLevel::Semantic, None),
    ] {
        let required = Requirements {
            languages: [(language.clone(), level)].into(),
        };
        let unmet = required.unmet(&coverage);
        assert_eq!(unmet.get(&language).copied(), short, "{language} {level:?}");
    }
}
