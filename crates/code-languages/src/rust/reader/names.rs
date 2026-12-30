//! What a path of names means: a local variable, an item, or a member of a type.

use tree_sitter::Node;
use yw_code_model::facts::{Local, NameGround, NamePath, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::{Site, Span};
use yw_code_model::terms::{Origin, Term, TermKind};

use super::generics::Parameter;
use super::{Gives, Reader, terms};
use crate::parts::walk::Open;
use crate::rust::library::{ambient, is_pointer, name_in};
use crate::rust::lookup::Leads;
use crate::rust::outline::{ItemKind, Shape, Space};
use crate::rust::written::{Segment, Written, is_type_name, written};

/// A path as far as it was read, with the arguments of its types.
#[derive(Debug)]
pub(in crate::rust) struct PathSoFar<'t> {
    /// The type in brackets that it begins with.
    pub(super) start: Option<Start>,
    pub(super) path: Written<'t>,
    /// The arguments behind each segment.
    pub(super) arguments: Vec<Vec<Term>>,
}

/// A type in brackets, as in `<Client as Port>::send`.
#[derive(Debug)]
pub(super) struct Start {
    pub(super) own: Term,
    /// The trait whose member is meant.
    pub(super) of_trait: Option<Term>,
}

/// What a name is used for as a value.
#[derive(Debug)]
pub(super) enum Use {
    Read,
    /// It is called with a first argument of this type.
    Call(Option<Term>),
}

impl<'t> PathSoFar<'t> {
    pub(super) fn of(segment: Segment<'t>) -> Self {
        Self {
            start: None,
            path: Written::single(segment),
            arguments: vec![Vec::new()],
        }
    }

    pub(super) const fn starting(start: Option<Start>, absolute: bool) -> Self {
        Self {
            start,
            path: Written {
                absolute,
                segments: Vec::new(),
            },
            arguments: Vec::new(),
        }
    }

    pub(super) fn push(&mut self, segment: Segment<'t>) {
        self.path.segments.push(segment);
        self.arguments.push(Vec::new());
    }

    /// The name alone when the path is nothing but a name.
    fn single(&self) -> Option<Segment<'t>> {
        match (self.path.segments.as_slice(), &self.start) {
            ([segment], None) if !self.path.absolute => Some(*segment),
            _ => None,
        }
    }

    /// The first segments of it.
    fn first(&self, count: usize) -> Written<'t> {
        Written {
            absolute: self.path.absolute,
            segments: self.path.segments.iter().take(count).copied().collect(),
        }
    }
}

/// Whether the node above a path decides what it is used for.
pub(super) fn is_kept(above: Option<&Open<'_, Gives<'_>>>, field: Option<&str>) -> bool {
    let Some(above) = above else { return false };
    match above.node.kind() {
        "scoped_identifier" | "scoped_type_identifier" => field == Some("path"),
        "generic_type" | "generic_type_with_turbofish" => field == Some("type"),
        "generic_function" | "call_expression" => field == Some("function"),
        "struct_expression" => field == Some("name"),
        _ => false,
    }
}

impl<'t, 'r> Reader<'t, 'r> {
    /// The type that a path names. `sees_through` says whether a pointer of the library stands for
    /// what it points to.
    pub(super) fn type_named(
        &mut self,
        path: &PathSoFar<'t>,
        role: ReferenceRole,
        sees_through: bool,
    ) -> Term {
        let count = path.path.segments.len();
        let Some(last) = path.path.segments.last().copied() else {
            return match &path.start {
                Some(start) => start.own.clone(),
                None => Term::unknown(GapReason::GrammarError, None),
            };
        };
        match self.qualifier(path) {
            Some(owner) => {
                let receiver = terms::class(owner);
                let term = terms::member(receiver.clone(), last.name, self.source.span(last.node));
                self.refer_to_member(role, last, receiver);
                term
            }
            None => self.plain_type(path, count, role, sees_through),
        }
    }

    /// The type that the last name of a path is a member of; none when that name is an item.
    fn qualifier(&mut self, path: &PathSoFar<'t>) -> Option<Term> {
        let before = path.path.segments.len().checked_sub(1)?;
        let (mut owner, read) = if let Some(start) = &path.start {
            let member = path.path.segments.first()?.name;
            (self.started(start, member), 0)
        } else {
            let own = (0..before).find(|at| self.is_type(path, *at))?;
            let owner = self.plain_type(path, own + 1, ReferenceRole::Type, false);
            (owner, own + 1)
        };
        for segment in path.path.segments.iter().take(before).skip(read) {
            let receiver = terms::class(owner);
            let at = self.source.span(segment.node);
            owner = terms::member(receiver.clone(), segment.name, at);
            self.refer_to_member(ReferenceRole::Type, *segment, receiver);
        }
        Some(owner)
    }

    /// The type whose member is meant by `<Client as Port>::send`.
    fn started(&self, start: &Start, member: &str) -> Term {
        let Some(of_trait) = &start.of_trait else {
            return start.own.clone();
        };
        let TermKind::Named { path, .. } = &start.own.kind else {
            return of_trait.clone();
        };
        let is_here = path
            .candidates
            .first()
            .is_some_and(|own| own.ground == NameGround::SameFile);
        if !is_here {
            // A member of the type itself would be found first, and only its file tells of one.
            return terms::assumed(start.own.clone());
        }
        let members = &self.lookup.outline().inherent;
        if members.contains(&(path.name(), member)) {
            return Term::unknown(GapReason::SeveralTargets, start.own.at);
        }
        start.own.clone()
    }

    /// Whether a segment of a path is a type and not a module.
    fn is_type(&self, path: &PathSoFar<'t>, at: usize) -> bool {
        let Some(segment) = path.path.segments.get(at) else {
            return false;
        };
        if at > 0 || path.path.absolute {
            return is_type_name(segment.name);
        }
        match segment.name {
            "Self" => return true,
            "crate" | "self" | "super" => return false,
            _ => {}
        }
        if self.parameter(segment.name).is_some() {
            return true;
        }
        let leads = self.leads(&path.first(1), Space::Type);
        match self.kind_of(&leads) {
            Some(kind) => kind.is_type(),
            None if is_primitive(segment.name, &leads) => true,
            None => is_type_name(leads.imported_name().unwrap_or(segment.name)),
        }
    }

    /// The type that the first `count` names of a path name together.
    fn plain_type(
        &mut self,
        path: &PathSoFar<'t>,
        count: usize,
        role: ReferenceRole,
        sees_through: bool,
    ) -> Term {
        let named = path.first(count);
        let (Some(last), Some(at)) = (named.segments.last().copied(), count.checked_sub(1)) else {
            return Term::unknown(GapReason::GrammarError, None);
        };
        let span = self.source.span(last.node);
        if at == 0 && !named.absolute {
            match last.name {
                "Self" => return terms::stated(TermKind::This, span),
                // The compiler finds this type, and the text does not say it.
                "_" => return terms::unknown(span),
                _ => {}
            }
            if let Some(parameter) = self.parameter(last.name) {
                return match parameter.clone() {
                    Parameter::Type(bounds) => {
                        let name = last.name.to_owned();
                        terms::stated(TermKind::Parameter { name, bounds }, span)
                    }
                    Parameter::Constant => terms::unknown(span),
                };
            }
        }
        let leads = self.leads(&named, Space::Type);
        if at == 0 && !named.absolute && is_primitive(last.name, &leads) {
            return terms::builtin(last.name, span);
        }
        if let Some((owner, name)) = self.lookup.member(&leads) {
            let owner = terms::stated(of_path(owner, Vec::new()), span);
            let receiver = terms::class(owner);
            let term = terms::member(receiver.clone(), name, span);
            self.refer_to_member(role, last, receiver);
            return term;
        }
        let own = self.lead(&named, &leads, last);
        self.refer(role, last, Target::Path(own.clone()));
        let arguments = path.arguments.get(at).cloned().unwrap_or_default();
        if sees_through
            && name_in(&own).is_some_and(is_pointer)
            && let Some(inner) = arguments.first()
        {
            return terms::assumed(inner.clone());
        }
        terms::stated(of_path(own, arguments), span)
    }

    /// The type of what a path names as a value.
    pub(super) fn value_named(&mut self, path: &PathSoFar<'t>, used: Use, at: Span) -> Term {
        let Some(last) = path.path.segments.last().copied() else {
            return terms::unknown(at);
        };
        let role = match used {
            Use::Read => ReferenceRole::Value,
            Use::Call(_) => ReferenceRole::Call,
        };
        if let Some(name) = path.single() {
            if self.scopes.knows(name.name) {
                return self.local_used(name, used, at);
            }
            if name.name == "Self" {
                return terms::stated(TermKind::This, at);
            }
            if self.parameter(name.name).is_some() {
                return terms::unknown(at);
            }
        }
        // Behind the last name stand the types for the parameters of what is used itself.
        let given = path.arguments.last().cloned().unwrap_or_default();
        if let Some(owner) = self.qualifier(path) {
            return self.member_used(owner, last, used, given, at);
        }
        let leads = self.leads(&path.path, Space::Value);
        if let Some((owner, name)) = self.lookup.member(&leads) {
            let owner = terms::stated(of_path(owner, Vec::new()), self.source.span(last.node));
            let receiver = terms::class(owner);
            self.refer_to_member(role, last, receiver.clone());
            return match used {
                Use::Read => terms::member(receiver, name, at),
                Use::Call(_) => {
                    terms::called_with(terms::result_of_member(receiver, name, at), given)
                }
            };
        }
        let own = self.lead(&path.path, &leads, last);
        self.refer(role, last, Target::Path(own.clone()));
        let of_library = name_in(&own).map(str::to_owned);
        match (of_library.as_deref(), used) {
            (Some(name @ ("Some" | "Ok" | "Err")), Use::Call(first)) => {
                let first = first.unwrap_or_else(|| terms::unknown(at));
                let (of, arguments) = match name {
                    "Some" => ("Option", vec![first]),
                    "Ok" => ("Result", vec![first]),
                    _ => ("Result", vec![terms::unknown(at), first]),
                };
                terms::stated(of_path(ambient(of), arguments), at)
            }
            (Some("None"), Use::Read) => terms::stated(of_path(ambient("Option"), Vec::new()), at),
            (_, used) => self.item_used(own, &leads, &used, given, at),
        }
    }

    /// The type of a local variable where it stands, or of calling it.
    fn local_used(&mut self, name: Segment<'t>, used: Use, at: Span) -> Term {
        let term = self.read_local(name.name, self.source.span(name.node));
        match used {
            Use::Read => term,
            Use::Call(_) => {
                self.refer(ReferenceRole::Call, name, Target::Dynamic);
                if let TermKind::Function { result } = term.kind {
                    *result
                } else {
                    terms::unknown(at)
                }
            }
        }
    }

    fn member_used(
        &mut self,
        owner: Term,
        last: Segment<'t>,
        used: Use,
        given: Vec<Term>,
        at: Span,
    ) -> Term {
        let is_pointer = terms::name_of(&owner)
            .and_then(name_in)
            .is_some_and(is_pointer);
        let receiver = terms::class(owner);
        match used {
            Use::Read => {
                self.refer_to_member(ReferenceRole::Value, last, receiver.clone());
                terms::member(receiver, last.name, at)
            }
            Use::Call(first) => {
                self.refer_to_member(ReferenceRole::Call, last, receiver.clone());
                match first {
                    Some(first) if is_pointer && matches!(last.name, "new" | "clone") => {
                        terms::assumed(first)
                    }
                    Some(_) | None => {
                        let result = terms::result_of_member(receiver, last.name, at);
                        terms::called_with(result, given)
                    }
                }
            }
        }
    }

    /// The type of an item that is read or called.
    fn item_used(
        &mut self,
        own: NamePath,
        leads: &Leads<'t>,
        used: &Use,
        given: Vec<Term>,
        at: Span,
    ) -> Term {
        let is_called = matches!(used, Use::Call(_));
        match self.kind_of(leads) {
            Some(ItemKind::Struct(Shape::Tuple)) if !is_called => {
                let built = terms::stated(of_path(own, given), at);
                terms::function(built, at, Origin::Declared)
            }
            Some(ItemKind::Struct(_)) => terms::stated(of_path(own, given), at),
            Some(ItemKind::Function) if !is_called => {
                let result = terms::called_with(terms::result_of(own, at), given);
                terms::function(result, at, Origin::Declared)
            }
            Some(ItemKind::Constant(_)) if !is_called => match leads.item() {
                Some(item) => self.constant(item),
                None => terms::unknown(at),
            },
            _ if is_called => terms::called_with(terms::result_of(own, at), given),
            // Another file says what it is.
            None if !own.candidates.is_empty() => terms::value_of(own, at),
            _ => Term::unknown(GapReason::UnresolvedName, Some(at)),
        }
    }

    /// The type of a constant of this file.
    fn constant(&mut self, item: usize) -> Term {
        if let Some(term) = self.constants.get(&item) {
            return term.clone();
        }
        let own = self.lookup.outline().items.get(item);
        let unknown = || Term::unknown(GapReason::UnresolvedName, None);
        let Some((ItemKind::Constant(Some(node)), scope)) = own.map(|own| (&own.kind, own.scope))
        else {
            return unknown();
        };
        if self.is_quiet {
            // The length of an array may name a constant, whose own type is of no use there.
            return unknown();
        }
        let term = self.type_apart(*node, scope).unwrap_or_else(unknown);
        self.constants.insert(item, term.clone());
        term
    }

    /// The type that a node names, read out of its turn in the scope where it stands.
    fn type_apart(&mut self, node: Node<'t>, scope: usize) -> Option<Term> {
        let generics = std::mem::take(&mut self.generics);
        self.places.push(scope);
        self.is_quiet = true;
        let budget = self.budget;
        crate::parts::walk::walk(node, self, budget);
        self.is_quiet = false;
        self.places.pop();
        self.generics = generics;
        self.answer.take().and_then(Gives::term)
    }

    /// The type of a local variable at a place that reads it.
    pub(super) fn read_local(&mut self, name: &str, at: Span) -> Term {
        let known = self.scopes.get(name).cloned();
        let term = known.unwrap_or_else(|| terms::unknown(at));
        self.state_local(name, at, term.clone());
        term
    }

    pub(super) fn state_local(&mut self, name: &str, at: Span, term: Term) {
        if let Some(site) = self.source.site(at)
            && !self.is_quiet
        {
            self.facts.local(Local {
                name: name.to_owned(),
                site,
                term,
            });
        }
    }

    pub(super) fn refer_to_member(
        &mut self,
        role: ReferenceRole,
        name: Segment<'t>,
        receiver: Term,
    ) {
        let target = Target::Member {
            receiver,
            name: name.name.to_owned(),
        };
        self.refer(role, name, target);
    }

    /// The same for a name that stands somewhere in a literal.
    pub(super) fn value_in_text(&mut self, name: &'t str, node: Node<'t>, site: Site) {
        if self.scopes.knows(name) {
            self.read_local(name, site.span);
            return;
        }
        let path = Written::single(Segment { name, node });
        let leads = self.leads(&path, Space::Value);
        let target = Target::Path(self.lookup.path(&leads, name, self.standing.conditions()));
        self.refer_at(ReferenceRole::Value, name, site, target);
    }

    pub(super) fn leads(&self, path: &Written<'t>, space: Space) -> Leads<'t> {
        self.lookup.find(path, space, self.place())
    }

    /// Where a name leads, with a gap when it cannot be said which of several is meant.
    fn lead(&mut self, path: &Written<'t>, leads: &Leads<'t>, last: Segment<'t>) -> NamePath {
        if self.lookup.is_hidden(leads) {
            self.gap(GapReason::SeveralTargets, last.node, None);
        }
        self.lookup
            .path(leads, &written(path), self.standing.conditions())
    }

    /// What a name is when it can only be one item of this file.
    fn kind_of(&self, leads: &Leads<'t>) -> Option<&'r ItemKind<'t>> {
        let item = leads.item()?;
        self.lookup.outline().items.get(item).map(|item| &item.kind)
    }
}

/// Whether a name is that of a type of the language itself.
fn is_primitive(name: &str, leads: &Leads<'_>) -> bool {
    let is_known = matches!(
        name,
        "bool"
            | "char"
            | "str"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "f32"
            | "f64"
    );
    is_known && leads.imported_name().is_none() && leads.item().is_none()
}

/// The type that a path leads to.
pub(super) const fn of_path(path: NamePath, arguments: Vec<Term>) -> TermKind {
    TermKind::Named { path, arguments }
}
