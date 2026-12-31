//! What the server draws, in Ukrainian. The words for the things of yw are those that `web/src/texts-uk.js`
//! names, so that a page says the same as its scripts.

mod areas;
mod candidates;
mod claims;
mod code;
mod counted;
mod frame;
mod inbox;
mod item;
mod now;
mod questions;
mod queue;
mod refusals;
mod refused;
mod rules;
mod search;
mod signing_in;

use crate::ui::language::Table;

pub use refusals::{refusal, too_large};
pub use rules::rule;

pub const TABLE: Table = Table {
    texts: &[
        frame::TEXTS,
        signing_in::TEXTS,
        now::TEXTS,
        claims::TEXTS,
        queue::TEXTS,
        areas::TEXTS,
        candidates::TEXTS,
        inbox::TEXTS,
        questions::TEXTS,
        search::TEXTS,
        item::TEXTS,
        code::TEXTS,
        refused::TEXTS,
    ],
    counted: counted::TEXTS,
};
