//! One state of the code over all repositories that a question goes through.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::answer::{Address, Node, ViewSide};
use yw_code_model::evidence::Relation;
use yw_code_model::facts::Condition;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{Budget, DeclarationRow, GraphReader, SymbolId};

use crate::contracts::types_above;
use crate::engine::Implementation;
use crate::error::EngineError;
use crate::evaluation::Spot;
use crate::implementations::{Below, Choices};
use crate::view::{Joint, Met, Then, View, led_nowhere};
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
    /// What stands under the types that were asked for, in the repositories built from theirs.
    under: RefCell<BTreeMap<(usize, SymbolId), Arc<Under>>>,
}

/// The types that stand under one of another repository.
#[derive(Default)]
struct Under {
    /// Each with the repository that it is of.
    types: Vec<(usize, Below)>,
    /// Why there may be more of them.
    open: Vec<Gap>,
}

/// What may run in the place of a definition in the repositories that are built from its own.
pub(crate) struct Elsewhere {
    pub found: Vec<Fulfilled>,
    /// Why there may be more.
    pub open: Vec<Gap>,
}

/// The definitions of other repositories in whose place one may stand.
#[derive(Default)]
struct Contracts {
    /// Each with the repository that it is of.
    found: Vec<(usize, Arc<DeclarationRow>)>,
    /// Why there may be more of them.
    open: Vec<Gap>,
}

/// A definition of another repository that may run in the place of one.
pub(crate) struct Fulfilled {
    pub member: usize,
    pub by: Implementation,
    /// Everything that leaves a doubt about it.
    pub gaps: Vec<Gap>,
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
            under: RefCell::new(BTreeMap::new()),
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

    /// The other repositories that are built from a package of one.
    fn users_of(&self, member: usize) -> impl Iterator<Item = &View<'v, R>> {
        let needs = self.needs.iter();
        needs
            .filter(move |(_, needed)| *needed == member)
            .map(|(user, _)| self.member(*user))
    }

    /// What may run in the place of a definition, in the repositories that are built from its own.
    pub fn elsewhere(
        &self,
        view: &View<'v, R>,
        row: &Arc<DeclarationRow>,
    ) -> Result<Elsewhere, EngineError> {
        let mut elsewhere = Elsewhere {
            found: Vec::new(),
            open: Vec::new(),
        };
        if self.users_of(view.member).next().is_none() {
            return Ok(elsewhere);
        }
        let Some(replaced) = view.engine.question().replaceable(row)? else {
            return Ok(elsewhere);
        };
        let under = self.under(view, &replaced.holder)?;
        elsewhere.open.clone_from(&under.open);
        let mut choices: BTreeMap<usize, Choices> = BTreeMap::new();
        for (member, below) in &under.types {
            let choices = choices.entry(*member).or_default();
            let engine = &self.member(*member).engine;
            engine.choose(below, replaced.sought(), None, choices)?;
        }
        for (member, choices) in choices {
            let user = self.member(member);
            for (by, gaps) in user.engine.told_all(choices, &BTreeSet::new(), None)? {
                elsewhere.found.push(Fulfilled {
                    member,
                    by,
                    gaps: user.all_signed(gaps),
                });
            }
        }
        Ok(elsewhere)
    }

    /// The types of other repositories that stand under a type, whichever types of whichever
    /// repository are between them.
    fn under(
        &self,
        view: &View<'v, R>,
        holder: &Arc<DeclarationRow>,
    ) -> Result<Arc<Under>, EngineError> {
        let key = (view.member, holder.id());
        if let Some(known) = self.under.borrow().get(&key) {
            return Ok(Arc::clone(known));
        }
        let mut under = Under::default();
        let mut seen = BTreeSet::from([key]);
        let mut waiting = VecDeque::from([(view.member, Below::itself(Arc::clone(holder)))]);
        while let Some((member, above)) = waiting.pop_front() {
            let Some(row) = &above.row else {
                continue;
            };
            let own = self.member(member);
            let here = own.engine.question().directly_below(row)?;
            let here = here.into_iter().map(|below| (member, below.on(&above)));
            let mut next: Vec<(usize, Below)> = here.collect();
            for user in self.users_of(member) {
                let there = self.below_in(user, (own, &above), &mut under.open)?;
                next.extend(there.into_iter().map(|below| (user.member, below)));
            }
            for (member, below) in next {
                if let Some(row) = &below.row
                    && seen.insert((member, row.id()))
                {
                    waiting.push_back((member, below.clone()));
                }
                if member != view.member {
                    under.types.push((member, below));
                }
            }
        }
        let under = Arc::new(under);
        self.under.borrow_mut().insert(key, Arc::clone(&under));
        Ok(under)
    }

    /// The types of one repository that name a type of another one as one they stand under.
    fn below_in(
        &self,
        user: &View<'v, R>,
        (own, above): (&View<'v, R>, &Below),
        open: &mut Vec<Gap>,
    ) -> Result<Vec<Below>, EngineError> {
        let Some(row) = &above.row else {
            return Ok(Vec::new());
        };
        // The way behind this one is of another repository. What weakens it is told by gaps.
        let mut doubts: Vec<Gap> = above.way.doubts().collect();
        if !above.way.conditions.is_empty() {
            let conditions = above.way.conditions.iter().map(Condition::as_str);
            let conditions: Vec<&str> = conditions.collect();
            let at = Spot::of_declaration(row);
            doubts.push(at.gap(GapReason::Conditional, Some(conditions.join(", "))));
        }
        let doubts = own.all_signed(doubts);
        let mut all = Vec::new();
        self.each_use_from(user, (own, row), &mut |met| {
            let joint = match met {
                Met::Joint(joint) => joint,
                Met::Unknown(gaps) => {
                    open.extend(gaps);
                    return Ok(());
                }
                Met::Nothing => return Ok(()),
            };
            let (Some(stands), Some(place)) = (&joint.other, &joint.reference) else {
                return Ok(());
            };
            for mut below in user.engine.question().below_by(stands, place)? {
                below
                    .way
                    .gaps
                    .extend(doubts.iter().chain(&joint.gaps).cloned());
                let packages = above.packages.iter().chain(&joint.evidence);
                below.packages = packages.cloned().collect();
                all.push(below);
            }
            Ok(())
        })?;
        Ok(all)
    }

    /// The definitions of other repositories in whose place a definition may stand. Whether it does
    /// is for what goes down from each of them to say.
    fn contracts_elsewhere(
        &self,
        view: &View<'v, R>,
        row: &Arc<DeclarationRow>,
    ) -> Result<Contracts, EngineError> {
        if !self.needs.iter().any(|(user, _)| *user == view.member) {
            return Ok(Contracts::default());
        }
        let mut open = Vec::new();
        let begin = view.engine.standing_with(row)?.into_iter();
        let begin = begin.map(|one| (view.member, one)).collect();
        let above = types_above(row, begin, |member, stands| {
            self.directly_above(member, stands, &mut open)
        })?;
        let mut found: BTreeMap<(usize, Address), Arc<DeclarationRow>> = BTreeMap::new();
        for (member, above) in above {
            if member == view.member {
                continue;
            }
            let there = self.member(member);
            for one in there.engine.question().replaced_in(&above, row)? {
                found.insert((member, there.address(&one)), one);
            }
        }
        let found = found.into_iter();
        Ok(Contracts {
            found: found.map(|((member, _), row)| (member, row)).collect(),
            open,
        })
    }

    /// The types directly above a type or a block, in all repositories.
    fn directly_above(
        &self,
        member: usize,
        stands: &Arc<DeclarationRow>,
        open: &mut Vec<Gap>,
    ) -> Result<Vec<(usize, Arc<DeclarationRow>)>, EngineError> {
        let engine = &self.member(member).engine;
        let question = engine.question();
        let mut all = Vec::new();
        for one in question.naming_above(stands)? {
            let here = question.named_above(&one)?.into_iter();
            all.extend(here.map(|above| (member, above)));
            for place in question.places_above(&one)? {
                let resolution = engine.target_of(place.id())?;
                let abroad = self.abroad(member, &place, &resolution)?;
                let reached = abroad.reached.into_iter();
                all.extend(reached.map(|one| (one.member, one.row)));
                open.extend(abroad.lacking);
            }
        }
        Ok(all)
    }

    /// The link of what fulfils a definition of another repository to that one. It is seen from the
    /// definition, or from what fulfils it when `comes_from_other` is false.
    fn fulfils(
        &self,
        one: Fulfilled,
        (view, contract): (&View<'v, R>, &Arc<DeclarationRow>),
        comes_from_other: bool,
    ) -> Joint {
        let row = Arc::new(one.by.declaration);
        let (other, member) = if comes_from_other {
            (Arc::clone(&row), one.member)
        } else {
            (Arc::clone(contract), view.member)
        };
        Joint {
            from: self.member(one.member).node(&row),
            to: view.node(contract),
            relation: Relation::Implements,
            confidence: one.by.confidence,
            at: row.declaration.site,
            path: row.file.path.clone(),
            evidence: one.by.evidence,
            comes_from_other,
            other: Some(other),
            member,
            gaps: one.gaps,
            reference: None,
        }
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
            .each_replacement(row, &mut |met| then(self.signed(met)))?;
        let elsewhere = self.elsewhere(row)?;
        if !elsewhere.open.is_empty() {
            then(Met::Unknown(elsewhere.open))?;
        }
        for one in elsewhere.found {
            let joint = self.views.fulfils(one, (self.view, row), true);
            then(Met::Joint(Box::new(joint)))?;
        }
        Ok(())
    }

    /// What may run in place of a definition, in the repositories that are built from this one.
    pub fn elsewhere(self, row: &Arc<DeclarationRow>) -> Result<Elsewhere, EngineError> {
        self.views.elsewhere(self.view, row)
    }

    /// Everything that a definition may run in place of.
    pub fn each_contract(
        self,
        row: &Arc<DeclarationRow>,
        then: Then<'_>,
    ) -> Result<(), EngineError> {
        self.view
            .each_contract(row, &mut |met| then(self.signed(met)))?;
        let contracts = self.views.contracts_elsewhere(self.view, row)?;
        if !contracts.open.is_empty() {
            then(Met::Unknown(contracts.open))?;
        }
        for (member, contract) in contracts.found {
            let there = self.views.member(member);
            let below = self.views.elsewhere(there, &contract)?.found.into_iter();
            let is_it = |one: &Fulfilled| {
                one.member == self.view.member && one.by.declaration.id() == row.id()
            };
            for one in below.filter(is_it) {
                let joint = self.views.fulfils(one, (there, &contract), false);
                then(Met::Joint(Box::new(joint)))?;
            }
        }
        Ok(())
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
        self.views.users_of(self.view.member)
    }
}
