//! The longer sentences a refusal is told in.

use time::OffsetDateTime;

use yw_domain::handle::Handle;

use crate::public_url::PublicUrl;
use crate::utc_text::utc_minute;

/// The sentence of a change refused because the project moved, to this address when one is known.
pub(super) fn moved_sentence(to: Option<&PublicUrl>) -> String {
    match to {
        Some(to) => {
            format!("this project moved to {to}; here it can only be read, so work on it there")
        }
        None => "this project moved to another server; here it can only be read, so ask its admin for the new address".to_owned(),
    }
}

/// The sentence of a change refused because the project is to be deleted `at` a time, as `by` asked.
pub(super) fn ending_sentence(at: OffsetDateTime, by: Option<&Handle>) -> String {
    let who = by.map_or("the operator of this server", Handle::as_str);
    format!(
        "this project is to be deleted: {who} asked for it, and it is erased on {}; until then it can only be read, and an admin can still keep it",
        utc_minute(at)
    )
}

/// The sentence of a creation refused until `count` similar open items are answered.
pub(super) fn similar_sentence(count: usize) -> String {
    let items = if count == 1 {
        "1 open item looks like this one".to_owned()
    } else {
        format!("{count} open items look like this one")
    };
    format!(
        "{items}; say how the new work relates to each (same, follow_up, sibling, twin or differs) and send it again"
    )
}
