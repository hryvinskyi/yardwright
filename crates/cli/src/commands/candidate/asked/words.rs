//! Why a command failed, as a page tells it.

use std::path::PathBuf;

use yw_domain::proposal::ProposalWords;

use crate::commands::said::{Elsewhere, without_paths};
use crate::failure::Failure;

/// All the lines of why something failed, without the folders in `hidden` or any other path of the machine.
/// Where the failure tells less elsewhere than here, `rest` follows, which says where the rest is.
pub(super) fn words(failure: &Failure, hidden: &[PathBuf], rest: &str) -> ProposalWords {
    let told = match Elsewhere::of(failure) {
        Elsewhere::Message(message) => without_paths(message, hidden),
        Elsewhere::All(told) => told.to_owned(),
        Elsewhere::Less(told) => format!("{told} {rest}"),
    };
    ProposalWords::of_reason(&told)
}
