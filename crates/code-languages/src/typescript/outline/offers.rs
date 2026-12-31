//! What a file passes on through `exports` and `module.exports`.
//!
//! A name may be given several values there, and which one another file gets depends on when it
//! asks. What is given last does not decide it, for that may stand under a condition or in a
//! function. The order of the text decides only what is done at the top of the file in any case.

use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use super::names::Learning;
use crate::parts::source::Source;
use crate::typescript::passing::{
    Gift, MARK, Passed, Through, gifts, passed, same_object, says_new, says_nothing, through,
};
use crate::typescript::written::{
    DEFAULT, has_token, inner, member_name, module_taken, named_children,
};

/// Where something stands that a function does: nobody knows when it runs.
const LATER: usize = usize::MAX;

/// What tells one value from another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Given<'t> {
    /// Something of the file, by its name.
    Name(&'t str),
    /// Anything else, by its node.
    Node(usize),
}

/// The values of one name.
#[derive(Debug, Default)]
struct Offer<'t> {
    values: HashSet<Given<'t>>,
    /// Where the first of them is given.
    first: usize,
    /// Where one is given last that nothing keeps from being given.
    sure: Option<usize>,
    /// Whether one is what the whole module is.
    is_whole: bool,
    /// Whether one is put into `exports`.
    is_put: bool,
    /// Whether one may have been put into an object that is not the module.
    is_astray: bool,
}

/// What `exports` is at a place of the file.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// The object that the file passes on.
    #[default]
    Module,
    /// Another one, which nobody gets.
    Other,
    Unknown,
}

/// The names that a file passes on through `exports` and `module.exports`.
#[derive(Debug, Default)]
pub(super) struct Offers<'t> {
    names: HashMap<&'t str, Offer<'t>>,
    /// The values that stand for the whole module, each with the place where it takes the place of
    /// what was passed on before.
    wholes: HashMap<Given<'t>, usize>,
    /// Where something was put there last under names that only a run can tell.
    unnamed: Option<usize>,
    standing: Standing,
    /// Whether a function parts `exports` from the module.
    is_parted_later: bool,
    /// The assignments and calls that put something into an object which nobody gets.
    lost: HashSet<usize>,
    /// What each assignment gives in the end, where it gives the value of another one.
    ends: HashMap<usize, Node<'t>>,
    /// The assignments that give `exports` and `module.exports` one value.
    joined: HashSet<usize>,
    /// The assignment that declares each value which is written out, by the node of the value: the
    /// innermost one of a chain whose name others can ask for.
    declaring: HashMap<usize, Node<'t>>,
}

impl<'t> Offers<'t> {
    /// Whether the name is given anything that is there to be used.
    pub(super) fn is_given(&self, name: &str) -> bool {
        self.names.contains_key(name)
    }

    /// Whether the name may stand for something else than its only value.
    pub(super) fn is_open(&self, name: &str) -> bool {
        let own = self.names.get(name);
        own.is_some_and(|own| own.values.len() > 1) || self.is_unsure(name)
    }

    /// Whether the name may stand for something that no value of it tells.
    pub(super) fn is_unsure(&self, name: &str) -> bool {
        let Some(own) = self.names.get(name) else {
            return false;
        };
        // What stands for the whole module is a value of this name itself.
        let is_behind = |at: &usize| name != DEFAULT && *at > own.first;
        let is_replaced = self.wholes.len() > 1 || self.wholes.values().any(is_behind);
        let is_covered = !own.is_whole && self.unnamed.is_some_and(|at| Some(at) > own.sure);
        is_replaced || is_covered || own.is_astray || (own.is_put && self.is_parted_later)
    }

    /// Whether an assignment or a call puts something where nobody finds it.
    pub(super) fn is_lost(&self, node: Node<'t>) -> bool {
        self.lost.contains(&node.id())
    }

    /// What an assignment gives. In `a = b = c` it is `c` for both.
    pub(super) fn value(&self, assignment: Node<'t>, source: &Source<'t>) -> Option<Node<'t>> {
        let right = inner(assignment.child_by_field_name("right")?, source);
        let end = self.ends.get(&assignment.id()).copied();
        Some(end.unwrap_or(right))
    }

    /// The assignment that declares a value; none when it has a name already or is nothing yet.
    pub(super) fn declaring(&self, value: Node<'t>) -> Option<Node<'t>> {
        self.declaring.get(&value.id()).copied()
    }

    fn follow(&mut self, assignment: Node<'t>, source: &Source<'t>) {
        if self.ends.contains_key(&assignment.id()) {
            return;
        }
        let (mut chain, mut replaced) = (Vec::new(), Vec::new());
        let (mut has_exports, mut has_module) = (false, false);
        let mut node = assignment;
        while node.kind() == "assignment_expression"
            && let Some(left) = node.child_by_field_name("left")
            && let Some(right) = node.child_by_field_name("right")
        {
            let own = through(left, source);
            // The module is given its value last, and with it another object.
            if has_module && passed(left, source).is_some() {
                replaced.push(node.id());
            }
            has_exports |= own == Some(Through::Exports);
            has_module |= own == Some(Through::Module);
            chain.push(node.id());
            node = inner(right, source);
        }
        if same_object(node, source).is_none() {
            self.lost.extend(replaced);
        }
        if chain.len() > 1 {
            if has_exports && has_module {
                self.joined.extend(&chain);
            }
            self.ends.extend(chain.into_iter().map(|own| (own, node)));
        }
    }
}

impl<'t> Learning<'t, '_> {
    /// Notes what an assignment to `module.exports` or `exports` passes on.
    pub(super) fn learn_passed(&mut self, node: Node<'t>) {
        let Some(left) = node.child_by_field_name("left") else {
            return;
        };
        let own = passed(left, self.source);
        let is_exports = through(left, self.source) == Some(Through::Exports);
        if (own.is_none() && !is_exports) || self.has_own_exports() {
            return;
        }
        self.offers.follow(node, self.source);
        let Some(value) = self.offers.value(node, self.source) else {
            return;
        };
        let Some((through, own)) = own else {
            self.part(node, Through::Exports, value);
            return;
        };
        let at = node.start_byte();
        if self.is_lost(node, through) {
            return;
        }
        let has_name = value.kind() == "identifier"
            || says_nothing(value, self.source)
            || module_taken(value, self.source).is_some();
        if !has_name && !matches!(own, Passed::Any(_)) {
            // The walk comes to the innermost one last.
            self.offers.declaring.insert(value.id(), node);
        }
        match own {
            Passed::One(name) => self.learn_value(name, Some(value), at, through),
            Passed::Any(_) => self.cover(at),
            Passed::All => self.learn_whole(node, value, at),
        }
    }

    /// Notes what a call puts there.
    pub(super) fn learn_gifts(&mut self, call: Node<'t>) {
        let Some((through, gifts)) = gifts(call, self.source) else {
            return;
        };
        if self.has_own_exports() || self.is_lost(call, through) {
            return;
        }
        let at = call.start_byte();
        for gift in gifts {
            match gift {
                Gift::One(name, value) => self.learn_value(name, value, at, through),
                Gift::Members(object) => self.learn_members(object, through),
                Gift::Module(_) | Gift::Any(_) => self.cover(at),
            }
        }
    }

    fn has_own_exports(&self) -> bool {
        ["exports", "module"]
            .iter()
            .any(|name| self.is_declared(name))
    }

    /// Whether the order of the text says that nobody gets what is put there.
    fn is_lost(&mut self, node: Node<'t>, through: Through) -> bool {
        let is_parted = self.is_at_top()
            && through == Through::Exports
            && self.offers.standing == Standing::Other;
        let is_lost = is_parted || self.offers.lost.contains(&node.id());
        if is_lost {
            self.offers.lost.insert(node.id());
        }
        is_lost
    }

    /// Notes that one of the two names is given an object.
    fn part(&mut self, node: Node<'t>, own: Through, value: Node<'t>) {
        let known = same_object(value, self.source);
        if known == Some(own) {
            return;
        }
        let is_one = known.is_some() || self.offers.joined.contains(&node.id());
        let next = if is_one {
            Standing::Module
        } else {
            Standing::Other
        };
        if !self.is_at_top() {
            self.offers.is_parted_later |= !is_one;
        } else if self.is_certain() {
            self.offers.standing = next;
        } else if self.offers.standing != next {
            self.offers.standing = Standing::Unknown;
        }
    }

    fn learn_whole(&mut self, node: Node<'t>, value: Node<'t>, at: usize) {
        self.part(node, Through::Module, value);
        if same_object(value, self.source).is_some() {
            return;
        }
        let is_top = self.is_at_top();
        let given = self.given(value);
        let last = self.offers.wholes.entry(given).or_default();
        *last = (*last).max(if is_top { at } else { LATER });
        if is_top && value.kind() == "object" {
            self.learn_members(value, Through::Module);
        } else if says_new(DEFAULT, value, self.source) {
            self.offer(DEFAULT, given, at, Through::Module);
            if let Some(own) = self.offers.names.get_mut(DEFAULT) {
                own.is_whole = true;
            }
        }
    }

    /// Notes the members of an object that a file passes on.
    fn learn_members(&mut self, object: Node<'t>, through: Through) {
        for own in named_children(object) {
            let at = own.start_byte();
            let (key, value) = match own.kind() {
                "shorthand_property_identifier" => (own, own),
                "pair" => {
                    let key = own.child_by_field_name("key").unwrap_or(own);
                    let value = own.child_by_field_name("value").unwrap_or(own);
                    (key, inner(value, self.source))
                }
                "method_definition" => (own.child_by_field_name("name").unwrap_or(own), own),
                _ => {
                    self.cover(at);
                    continue;
                }
            };
            // What sets a member is no other value of it than what gets it.
            if !has_token(own, "set") {
                self.learn_value(key, Some(value), at, through);
            }
        }
    }

    fn learn_value(
        &mut self,
        name: Node<'t>,
        value: Option<Node<'t>>,
        at: usize,
        through: Through,
    ) {
        let Some(own) = member_name(name, self.source) else {
            self.cover(at);
            return;
        };
        let given = value.map_or(Given::Node(name.id()), |value| self.given(value));
        let is_new = value.is_none_or(|value| says_new(own.text, value, self.source));
        if is_new && own.text != MARK {
            self.offer(own.text, given, at, through);
        }
    }

    /// Notes that any name may be given a value.
    fn cover(&mut self, at: usize) {
        let at = if self.is_at_top() { at } else { LATER };
        self.offers.unnamed = self.offers.unnamed.max(Some(at));
    }

    fn offer(&mut self, name: &'t str, given: Given<'t>, at: usize, through: Through) {
        if given == Given::Name(name) {
            self.passed.insert(name);
        }
        let is_sure = self.is_at_top() && self.is_certain();
        let is_exports = through == Through::Exports;
        let standing = self.offers.standing;
        let own = self.offers.names.entry(name).or_insert_with(|| Offer {
            first: at,
            ..Offer::default()
        });
        own.values.insert(given);
        own.sure = own.sure.max(is_sure.then_some(at));
        own.is_put |= is_exports;
        own.is_astray |= is_exports && standing == Standing::Unknown;
    }

    /// Inside a function a name may be one of its own.
    fn given(&self, value: Node<'t>) -> Given<'t> {
        match value.kind() {
            "identifier" | "shorthand_property_identifier" if self.is_at_top() => {
                Given::Name(self.source.text(value))
            }
            _ => Given::Node(value.id()),
        }
    }
}
