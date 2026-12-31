//! Whether anybody is at the runs that this computer keeps.

use std::path::Path;

use yw_client::private_file::Principal;

use super::journal::Journal;
use crate::context::Context;

/// The first of the runs in `runs` that a process is at work on, or whose agent a person has open.
pub(in crate::commands) fn at_work(runs: &Path, ctx: &Context) -> Option<String> {
    let principal = Principal::from_env(&|name| ctx.var(name));
    let journals = Journal::all(runs, &principal);
    journals.into_iter().find_map(|journal| {
        let key = journal.key();
        match journal.driver() {
            Some(process) => Some(format!("the run {key} works here (process {process})")),
            None if journal.is_opened_held() => {
                Some(format!("the agent of the run {key} is open here"))
            }
            None => None,
        }
    })
}
