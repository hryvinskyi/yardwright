//! How attempts and what they took are put into words.

use std::time::Duration;

use yw_comparison::{Attempt, By, End, Ended, Money, Price, WhyOpen};
use yw_domain::run::story::plain_line;

use crate::output::took;

/// How many millionths make a cent.
const CENT: u64 = 10_000;

/// An amount of dollars: in cents, or as exactly as it is known where that would say nothing.
pub(super) fn dollars(money: Money) -> String {
    let micros = money.micros();
    let (whole, rest) = (micros / 1_000_000, micros % 1_000_000);
    if rest % CENT == 0 {
        return format!("${whole}.{:02}", rest / CENT);
    }
    format!("${whole}.{rest:06}")
        .trim_end_matches('0')
        .to_owned()
}

/// A length of time in milliseconds.
pub(super) fn time(millis: u64) -> String {
    took(Duration::from_millis(millis))
}

/// How an attempt ended, after its number.
pub(super) fn ended_in_short(ended: &Ended) -> String {
    let (time, price) = (took(ended.took), price(ended.price));
    format!("{} ({time}, {price})", end(&ended.end))
}

/// The same for one that can have no end, because it `is_under_way` or was cut off.
pub(super) fn attempt_in_short(attempt: &Attempt, is_under_way: bool) -> String {
    let limit = dollars(attempt.limit);
    match &attempt.ended {
        Some(ended) => ended_in_short(ended),
        None if is_under_way => format!("is under way, and counts as {limit} until it ends"),
        None => format!("has no end on record, and counts as {limit}"),
    }
}

fn price(price: Price) -> String {
    match price {
        Price::Known(money) => dollars(money),
        Price::AtLeast(money) if money == Money::default() => "its price is not known".to_owned(),
        Price::AtLeast(money) => format!("{} or more", dollars(money)),
    }
}

fn end(end: &End) -> String {
    match end {
        End::Accepted => "was accepted".to_owned(),
        End::NotAccepted { by, why } => {
            let by = match by {
                By::Checks | By::Itself => "",
                By::Limit => ", ended by a limit",
                By::Person => ", a person was needed",
            };
            format!("was not accepted{by}: {}", plain_line(why))
        }
        End::Environment { why } => {
            let why = plain_line(why);
            format!("has no verdict, its environment failed: {why}")
        }
        End::Undetermined { why } => {
            format!("has no verdict, undetermined: {}", plain_line(why))
        }
        End::Stopped => "does not count, and is made again".to_owned(),
    }
}

/// Why an attempt has no verdict. One without an end `is_under_way`, or it was cut off.
pub(super) fn why_open(why: &WhyOpen, is_under_way: bool) -> String {
    match why {
        WhyOpen::Environment(why) => format!("its environment failed: {}", plain_line(why)),
        WhyOpen::Undetermined(why) => format!("undetermined: {}", plain_line(why)),
        WhyOpen::NoMoney => "not made: the budget does not reach for it".to_owned(),
        WhyOpen::NoEnd if is_under_way => "it is under way".to_owned(),
        WhyOpen::NoEnd => "it was cut off".to_owned(),
        WhyOpen::Stopped => "the one that was made does not count".to_owned(),
        WhyOpen::Waiting => "not made yet".to_owned(),
    }
}

/// `count` and what is counted.
pub(super) fn counted(count: usize, one: &str, more: &str) -> String {
    let what = if count == 1 { one } else { more };
    format!("{count} {what}")
}

/// `names` in one line.
pub(super) fn listed<T: ToString>(names: impl IntoIterator<Item = T>) -> String {
    let names: Vec<String> = names.into_iter().map(|name| name.to_string()).collect();
    names.join(", ")
}
