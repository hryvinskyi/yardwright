//! What stands for the processes of programs outside where they cannot be ended with everything that they
//! started: none is ever started.

use std::process::{Child, Command};
use std::sync::Arc;

use yw_code_graph::ports::AdapterFault;

use super::host::NOT_HERE;

/// The programs that run now, of which there is none.
#[derive(Default)]
pub(super) struct Groups;

/// A program with what it started, of which there is none.
pub(super) enum Group {}

impl Group {
    pub(super) fn start(
        _command: &mut Command,
        _groups: &Arc<Groups>,
    ) -> Result<Self, AdapterFault> {
        Err(AdapterFault::missing(NOT_HERE))
    }

    pub(super) const fn child(&mut self) -> &mut Child {
        match *self {}
    }

    pub(super) const fn look(&mut self) {
        match *self {}
    }
}
