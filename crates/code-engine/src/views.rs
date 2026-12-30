//! One state of the code over all repositories that a question goes through.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::answer::{Node, ViewSide};
use yw_code_model::gaps::Gap;
use yw_code_model::reader::{Budget, DeclarationRow, GraphReader};

use crate::error::EngineError;
use crate::view::{Met, Then, View, led_nowhere};
use crate::wires::{Wire, wires_between};

/// The repository that a question is asked of, among all that it goes through.
pub(crate) const HOME: usize = 0;

/// The repositories that a question goes through, each with a number: ids of two of them say nothing
/// of each other, and are never compared without it.
pub(crate) struct Views<'v, R: GraphReader + ?Sized> {
    home: View<'v, R>,
    others: Vec<View<'v, R>>,
    /// Which of them is built from a package of which.
    needs: BTreeSet<(usize, usize)>,
    wires: Vec<Wire>,
}

/// One of the repositories, and the way from it to the others.
pub(crate) struct Sight<'s, R: GraphReader + ?Sized> {
    views: &'s Views<'s, R>,
    pub view: &'s View<'s, R>,
}

impl<R: GraphReader + ?Sized> Clone for Sight<'_, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<R: GraphReader + ?Sized> Copy for Sight<'_, R> {}

impl<'v, R: GraphReader + ?Sized> Views<'v, R> {
    pub fn new(
        home: &'v R,
        others: &[&'v R],
        budget: &'v dyn Budget,
        side: ViewSide,
    ) -> Result<Self, EngineError> {
        let several = !others.is_empty();
        let mut views = Self {
            home: View::new(home, budget, side, (HOME, several))?,
            others: (HOME + 1..)
                .zip(others)
                .map(|(member, other)| View::new(*other, budget, side, (member, several)))
                .collect::<Result<_, _>>()?,
            needs: BTreeSet::new(),
            wires: Vec::new(),
        };
        if several {
            views.needs = views.needs_of_each_other();
            views.wires = wires_between(&views.all().collect::<Vec<_>>())?;
        }
        Ok(views)
    }

    pub const fn home(&self) -> &View<'v, R> {
        &self.home
    }

    pub fn all(&self) -> impl Iterator<Item = &View<'v, R>> {
        [&self.home].into_iter().chain(&self.others)
    }

    /// The repository of a number. Every number comes from a view of these.
    pub fn member(&self, number: usize) -> &View<'v, R> {
        let other = number.checked_sub(HOME + 1);
        let other = other.and_then(|place| self.others.get(place));
        other.unwrap_or(&self.home)
    }

    fn needs_of_each_other(&self) -> BTreeSet<(usize, usize)> {
        let mut needs = BTreeSet::new();
        for user in self.all() {
            for package in user.packages.iter() {
                for needed in package
                    .dependencies
                    .iter()
                    .filter(|one| one.local.is_none())
                {
                    let is_it = |view: &&View<'v, R>| {
                        view.member != user.member
                            && view.packages.iter().any(|one| {
                                one.name == needed.name && one.ecosystem == package.ecosystem
                            })
                    };
                    let holders = self.all().filter(is_it);
                    needs.extend(holders.map(|holder| (user.member, holder.member)));
                }
            }
        }
        needs
    }
}

impl<'s, R: GraphReader + ?Sized> Sight<'s, R> {
    /// The repository that the question is asked of.
    pub fn home(views: &'s Views<'s, R>) -> Self {
        Self {
            views,
            view: views.home(),
        }
    }

    /// Another of the repositories.
    pub fn of(self, member: usize) -> Self {
        Self {
            view: self.views.member(member),
            ..self
        }
    }

    /// All repositories that the question goes through.
    pub const fn views(self) -> &'s Views<'s, R> {
        self.views
    }

    pub const fn side(self) -> ViewSide {
        self.view.side
    }

    pub fn node(self, row: &DeclarationRow) -> Node {
        self.view.node(row)
    }

    /// What was met in this repository, with its name where there are several.
    fn signed(self, met: Met) -> Met {
        match met {
            Met::Joint(mut joint) => {
                joint.gaps = self.view.all_signed(std::mem::take(&mut joint.gaps));
                Met::Joint(joint)
            }
            Met::Unknown(gaps) => Met::Unknown(self.view.all_signed(gaps)),
            Met::Nothing => Met::Nothing,
        }
    }

    /// Everything that uses a definition: in its repository first, and then in each other one.
    pub fn each_use(self, row: &Arc<DeclarationRow>, then: Then<'_>) -> Result<(), EngineError> {
        self.view.each_use(row, &mut |met| then(self.signed(met)))?;
        for user in self.users() {
            self.views.each_use_from(user, (self.view, row), then)?;
        }
        for wire in &self.views.wires {
            if wire.is_served_by(self.view.member, row) {
                then(Met::Joint(Box::new(wire.joint(self.views, true))))?;
            }
        }
        Ok(())
    }

    /// Everything that a definition itself uses, in the order of the places, and then what documents
    /// say that it uses.
    pub fn each_used(self, row: &Arc<DeclarationRow>, then: Then<'_>) -> Result<(), EngineError> {
        let engine = &self.view.engine;
        for reference in engine.question().lookups.references_from(row.id())? {
            let resolution = engine.target_of(reference.id())?;
            let mut then = |met| then(self.signed(met));
            let leads_here = self
                .view
                .each_target(row, &reference, &resolution, &mut then)?;
            let abroad = self
                .views
                .abroad(self.view.member, &reference, &resolution)?;
            if !leads_here && abroad.reached.is_empty() {
                then(led_nowhere(&reference, &resolution))?;
                if !abroad.lacking.is_empty() {
                    then(Met::Unknown(abroad.lacking))?;
                }
            }
            for reached in abroad.reached {
                let from = (self.view.node(row), None);
                let joint = self
                    .views
                    .joint(reached, self.view, from, (&reference, false));
                then(Met::Joint(Box::new(joint)))?;
            }
        }
        for wire in &self.views.wires {
            if wire.is_used_by(self.view.member, row) {
                then(Met::Joint(Box::new(wire.joint(self.views, false))))?;
            }
        }
        Ok(())
    }

    /// Everything that may run in place of a definition.
    pub fn each_replacement(
        self,
        row: &Arc<DeclarationRow>,
        then: Then<'_>,
    ) -> Result<(), EngineError> {
        self.view
            .each_replacement(row, &mut |met| then(self.signed(met)))
    }

    /// Everything that a definition may run in place of.
    pub fn each_contract(
        self,
        row: &Arc<DeclarationRow>,
        then: Then<'_>,
    ) -> Result<(), EngineError> {
        self.view
            .each_contract(row, &mut |met| then(self.signed(met)))
    }

    /// Everything that a type holds.
    pub fn each_member(self, row: &Arc<DeclarationRow>, then: Then<'_>) -> Result<(), EngineError> {
        self.view
            .each_member(row, &mut |met| then(self.signed(met)))
    }

    /// What holds a definition, and what it holds itself.
    pub fn each_relative(
        self,
        row: &Arc<DeclarationRow>,
        then: Then<'_>,
    ) -> Result<(), EngineError> {
        self.view
            .each_relative(row, &mut |met| then(self.signed(met)))
    }

    /// The files that hold the name of a definition where no reference covers it, in every
    /// repository that may mean it by the name.
    pub fn where_it_is_hidden(self, row: &DeclarationRow) -> Result<Vec<Gap>, EngineError> {
        let mut gaps = self.view.all_signed(self.view.where_it_is_hidden(row)?);
        if self.view.offers(row) {
            for user in self.users() {
                gaps.extend(user.all_signed(user.where_it_is_hidden(row)?));
            }
        }
        Ok(gaps)
    }

    /// The other repositories that are built from a package of this one.
    fn users(self) -> impl Iterator<Item = &'s View<'s, R>> {
        let own = self.view.member;
        let needs = self.views.needs.iter();
        needs
            .filter(move |(_, needed)| *needed == own)
            .map(move |(user, _)| self.views.member(*user))
    }
}
