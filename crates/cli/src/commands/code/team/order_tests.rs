//! Which commit may take the place of a published one.

use yw_code_graph::Order;
use yw_code_model::snapshot::Revision;

use super::{Line, Replace, Ruling, rule};

const IN_ORDER: Ruling = Ruling::Publish {
    out_of_order: false,
};
const OUT_OF_ORDER: Ruling = Ruling::Publish { out_of_order: true };

fn revision(digit: &str) -> Revision {
    Revision::parse(&digit.repeat(40)).unwrap()
}

#[test]
fn only_a_later_commit_takes_the_place_of_a_published_one_unasked() {
    let published = revision("a");
    let cases = [
        (Order::Same, [IN_ORDER; 4]),
        (Order::After, [IN_ORDER; 4]),
        (Order::Before, [Ruling::Older; 4]),
        // A branch that was rebased stands at the new commit.
        (
            Order::Apart,
            [Ruling::Apart, Ruling::Apart, OUT_OF_ORDER, OUT_OF_ORDER],
        ),
        // The clone may be an old one, so only the remote can say that the branch stands there.
        (
            Order::Unknown,
            [
                Ruling::Unknown,
                Ruling::Unknown,
                Ruling::Unknown,
                OUT_OF_ORDER,
            ],
        ),
    ];
    for (order, rulings) in cases {
        for (line, ruling) in [Line::Default, Line::Passed, Line::Tip, Line::Confirmed]
            .into_iter()
            .zip(rulings)
        {
            let ruled = rule(Some((&published, order)), line, &Replace::No);
            assert_eq!(ruled, ruling, "{order:?} {line:?}");
        }
    }
}

#[test]
fn what_is_to_be_replaced_is_asked_or_named_and_a_later_commit_needs_neither() {
    let published = revision("a");
    let named = Replace::Named(published.clone());
    let other = Replace::Named(revision("b"));
    for order in [Order::Before, Order::Apart, Order::Unknown] {
        let ruled = |replace| rule(Some((&published, order)), Line::Default, replace);
        assert_eq!(ruled(&Replace::Ask), Ruling::Ask, "{order:?}");
        assert_eq!(ruled(&named), OUT_OF_ORDER, "{order:?}");
        // Somebody published meanwhile, and nobody agreed to replace that.
        assert_eq!(ruled(&other), Ruling::Other, "{order:?}");
    }
    for replace in [&Replace::Ask, &other] {
        let ruled = rule(Some((&published, Order::After)), Line::Default, replace);
        assert_eq!(ruled, IN_ORDER, "{replace:?}");
        assert_eq!(rule(None, Line::Default, replace), IN_ORDER, "{replace:?}");
    }
}
