//! The look at the tasks before anything is spent on them.

use std::collections::BTreeMap;
use std::path::Path;

use yw_comparison::{Fitness, Name};
use yw_run::RunKey;

use super::making::Maker;
use super::reading::Task;
use super::surroundings::surroundings;
use crate::commands::run::attempt::clean_up_left;
use crate::commands::stop_signals::stopped;
use crate::failure::Failure;

/// The part of the work that is no attempt.
const LOOK: &str = "look";

impl Maker<'_> {
    /// Looks whether the tasks can be compared, and whether every configuration can begin with
    /// them. What the checks print goes into `folder`, and the work is known by `key` to them.
    ///
    /// # Errors
    /// A [`Failure`] when a configuration cannot begin, or a person stopped it.
    pub(super) fn look(
        &self,
        key: &RunKey,
        folder: &Path,
    ) -> Result<BTreeMap<Name, Fitness>, Failure> {
        self.clean_up_look(key, folder)?;
        let looked = self.look_at_all(key, folder);
        let cleared = self.rooms.clear();
        let looked = looked?;
        cleared.map(|()| looked)
    }

    fn look_at_all(&self, key: &RunKey, folder: &Path) -> Result<BTreeMap<Name, Fitness>, Failure> {
        let surrounded = surroundings(self.ctx, &self.prepared.checkout, folder)?;
        let mut fitness = BTreeMap::new();
        let mut fit = Vec::new();
        for (place, task) in (1..).zip(&self.prepared.tasks) {
            let name = &task.known.name;
            self.ctx.printer.note(&format!("looks at the task {name}"));
            let room = self.rooms.emptied(LOOK)?;
            let records = folder.join("outputs").join(format!("{place}"));
            let looked = self.with_judge(key, &surrounded, |judge| {
                judge.look_at(&task.known, room.for_the_judge(&records))
            });
            for left in &looked.left {
                self.ctx.printer.warn(&format!("The task {name}: {left}."));
            }
            let found = looked.fitness.ok_or_else(stopped)?;
            match found {
                Fitness::Unfit { .. } => {}
                Fitness::Proven | Fitness::Unproven => fit.push(task),
            }
            fitness.insert(name.clone(), found);
        }
        self.try_beginnings(&fit)?;
        Ok(fitness)
    }

    /// Makes every configuration begin with the tasks that are `fit`.
    fn try_beginnings(&self, fit: &[&Task]) -> Result<(), Failure> {
        for way in &self.prepared.ways {
            // The files that git does not keep can stand in the way of one task and not of the
            // next. The judge brought those of the shared settings to every task.
            let has_shared = way.settings.copy == self.prepared.shared.copy;
            let tried = if has_shared { 1 } else { fit.len() };
            for task in fit.iter().take(tried) {
                let room = self.rooms.emptied(LOOK)?;
                self.begin(way, task, &room.repository())
                    .map_err(|error| self.cannot_begin(way, task, &error))?;
            }
        }
        Ok(())
    }

    /// Cleans up after a look that was cut off, whose work was known by `key`, and which had
    /// `folder` for itself.
    ///
    /// # Errors
    /// A [`Failure`] when there is no place for what the commands need.
    pub(super) fn clean_up_look(&self, key: &RunKey, folder: &Path) -> Result<(), Failure> {
        let tree = self.rooms.room(LOOK).for_the_judge(folder).judged();
        if !tree.is_dir() {
            return Ok(());
        }
        let own = folder.join("cut-off");
        let surrounded = surroundings(self.ctx, &self.prepared.checkout, &own)?;
        for left in clean_up_left(key, &tree, &self.prepared.shared, &own, &own, &surrounded) {
            let warning = format!("The look at the tasks: {left}.");
            self.ctx.printer.warn(&warning);
        }
        Ok(())
    }
}
