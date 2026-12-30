//! Under which conditions the module of a file is there.

use std::collections::{BTreeMap, BTreeSet};

use yw_code_model::facts::{ChildModule, Condition, FileModule, ModuleRef};

/// Which files declare the modules of others, and under which conditions.
#[derive(Default)]
pub(super) struct Parents(BTreeMap<Vec<String>, Vec<(FileModule, Vec<Condition>)>>);

impl Parents {
    /// Takes in the modules inside one that other files hold.
    pub fn add(&mut self, module: &FileModule, children: &[ChildModule]) {
        for child in children {
            if let ModuleRef::Tree(segments) = &child.module {
                let parents = self.0.entry(segments.clone()).or_default();
                parents.push((module.clone(), child.conditions.clone()));
            }
        }
    }

    /// Every condition on the way up from a module. A module that two files declare stands under
    /// the conditions of both.
    pub fn conditions(&self, module: &FileModule) -> Vec<Condition> {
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
