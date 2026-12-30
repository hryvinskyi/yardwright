//! Where the module gives a name something else, and what of that whoever takes the name from the
//! module may get in the place of what the module takes in under it.

use tree_sitter::Node;
use yw_code_model::facts::Condition;

use super::super::standing::head;
use super::names::{Given, Kind};
use super::{Outline, Reading};
use crate::parts::limits::condition;

/// A place at which a name of the module is given a value or loses the one that it has.
#[derive(Debug)]
pub(in crate::python) struct Anew<'t> {
    pub(in crate::python) name: &'t str,
    pub(in crate::python) at: usize,
    /// Under what it runs, where a star import may have given the name before.
    pub(in crate::python) conditions: Vec<Condition>,
    /// Whether it stands in a function, which may run at any time or not at all.
    pub(in crate::python) is_called: bool,
    given: Given,
    /// Whether it runs whenever the module does.
    is_sure: bool,
}

impl<'t> Outline<'t> {
    /// The places at which the module, whose node this is, gives something else to a name that it
    /// takes in from elsewhere. A function or a class of the name says by itself that it is given
    /// another value.
    pub(in crate::python) fn given_instead(&self, module: usize) -> Vec<&Anew<'t>> {
        let Some(module) = self.blocks.get(&module) else {
            return Vec::new();
        };
        let counts = |one: &&Anew<'t>| {
            let Some(own) = module.bindings.get(one.name) else {
                return false;
            };
            let star = self.globs.first();
            let is_taken_in = !own.imports.is_empty()
                || star.is_some_and(|star| one.is_called || star.at < one.at);
            let is_behind = |other: Option<usize>| other.is_some_and(|other| other > one.at);
            let is_gone = !one.is_called && is_behind(own.always);
            // `None` in the place of what could not be imported says that there is nothing to use.
            let is_in_place_of_nothing = one.given == Given::Null
                && !one.is_called
                && (!one.is_sure || is_behind(own.last_import));
            is_taken_in && !own.is_defined && !is_gone && !is_in_place_of_nothing
        };
        self.anew.iter().filter(counts).collect()
    }
}

impl<'t> Reading<'_, 't> {
    /// Notes that a statement gives a name of a block a value or takes it away, when the block is the
    /// module.
    pub(super) fn gives_anew(
        &mut self,
        block: usize,
        (name, at): (&'t str, usize),
        given: Given,
        statement: Node<'t>,
    ) {
        // The list of what a module offers is its own and comes from nowhere else.
        let is_list = name == "__all__";
        if self.open.first() != Some(&block) || given == Given::Nothing || is_list {
            return;
        }
        let is_called = self.open.iter().skip(1).any(|block| {
            let own = self.outline.blocks.get(block);
            own.is_some_and(|own| matches!(own.kind, Kind::Function | Kind::Lambda))
        });
        let always = matches!(
            statement.kind(),
            "assignment" | "augmented_assignment" | "delete_statement"
        );
        let is_run_here = self.is_at_module() && always;
        let is_sure = is_run_here && self.standing.innermost().is_none();
        let mut conditions = Vec::new();
        if !self.outline.globs.is_empty() {
            conditions = self.standing.conditions();
            if !is_run_here {
                conditions.push(condition(&self.occasion(statement)));
            }
        }
        if is_sure
            && let Some(own) = self.outline.blocks.get_mut(&block)
            && let Some(own) = own.bindings.get_mut(name)
        {
            own.always = own.always.max(Some(at));
        }
        self.outline.anew.push(Anew {
            name,
            at,
            conditions,
            is_called,
            given,
            is_sure,
        });
    }

    /// What has to happen for a statement to give its name something.
    fn occasion(&self, statement: Node<'t>) -> String {
        if let Some(own) = self.current()
            && own.kind == Kind::Function
        {
            return format!("def {}", own.name);
        }
        match statement.kind() {
            "as_pattern_target" => format!("as {}", self.text(statement)),
            "case_pattern" => format!("case {}", self.text(statement)),
            _ => head(statement, self.source).to_owned(),
        }
    }
}
