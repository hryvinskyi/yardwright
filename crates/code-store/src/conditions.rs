//! Under which conditions of compilation a file belongs to the program.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_model::facts::{ChildModule, Condition, FileModule, ModuleRef};

/// Which modules are declared by the files of others, and under which conditions.
#[derive(Default)]
pub(crate) struct Parents(BTreeMap<Vec<String>, Vec<(FileModule, Vec<Condition>)>>);

impl Parents {
    /// Adds the modules that a file declares and other files hold.
    pub(crate) fn add(&mut self, module: &FileModule, children: Vec<ChildModule>) {
        for child in children {
            if let ModuleRef::Tree(segments) = child.module {
                self.0
                    .entry(segments)
                    .or_default()
                    .push((module.clone(), child.conditions));
            }
        }
    }

    /// Every condition on the way up from a module. A module that two files declare stands under the
    /// conditions of both.
    pub(crate) fn conditions(&self, module: &FileModule) -> Vec<Condition> {
        let mut found = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut waiting = vec![module];
        while let Some(module) = waiting.pop() {
            let FileModule::Tree(segments) = module else {
                continue;
            };
            for (parent, conditions) in self.0.get(segments).into_iter().flatten() {
                found.extend(conditions.iter().cloned());
                if seen.insert(parent) {
                    waiting.push(parent);
                }
            }
        }
        found.into_iter().collect()
    }
}
