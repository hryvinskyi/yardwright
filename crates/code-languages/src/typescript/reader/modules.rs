//! What a file takes in from others, and what it passes on.

use tree_sitter::Node;
use yw_code_model::facts::{
    DeclarationKind, Import, ModuleRef, NamePath, ReferenceRole, Target, Visibility,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;

use super::flow::Opened;
use super::items::New;
use super::members::Shape;
use super::names::{Within, imported_from, nowhere, path_of_import, whole_module};
use super::values::Value;
use super::{Given, Left, Reader};
use crate::parts::digests::Portion;
use crate::parts::limits::is_name;
use crate::parts::walk::Way;
use crate::typescript::comments::Comment;
use crate::typescript::modules::module_named;
use crate::typescript::outline::{Imported, Kind, What, imported, taken_names};
use crate::typescript::passing::{Gift, MARK, Passed, gifts_to_any, passed, says_new, through};
use crate::typescript::written::{
    DEFAULT, Holds, child_of, first_child, has_token, holds, inner, literal, member_name,
    module_taken, named_children, plain, token,
};

/// A name that a file passes on, with its place and its node.
type Outer<'t> = (&'t str, Span, Option<Node<'t>>);

impl<'t> Reader<'t, '_> {
    pub(super) fn module(&self, text: Node<'t>) -> Option<ModuleRef> {
        let own = literal(text, self.source)?;
        module_named(self.file.directory, own.text)
    }

    /// States one name of an import or an export.
    pub(super) fn import(
        &mut self,
        name: Option<&str>,
        path: NamePath,
        (exported, everything): (bool, bool),
        at: Span,
    ) {
        let Some(site) = self.source.site(at) else {
            return;
        };
        self.facts.import(Import {
            name: name.filter(|name| is_name(name)).map(str::to_owned),
            exported,
            path,
            everything,
            conditions: Vec::new(),
            site,
        });
    }

    /// `import … from`, in all its forms.
    pub(super) fn take_in(&mut self, node: Node<'t>) {
        let clause = child_of(node, &["import_clause", "import_require_clause"]);
        let text = [Some(node), clause].into_iter().flatten();
        let mut text = text.filter_map(|own| own.child_by_field_name("source"));
        let Some(text) = text.next() else { return };
        let module = self.module(text);
        let at = self.source.span(text);
        let Some(clause) = clause else {
            let path = whole_module(module.as_ref(), self.source.text(text));
            self.import(None, path, (false, false), at);
            return;
        };
        for (name, own, what) in imported(clause, self.source) {
            self.take_one(name, own, what, module.as_ref());
        }
    }

    /// States one name that is taken in, under the name that the file gives to it.
    fn take_one(
        &mut self,
        name: Node<'t>,
        own: Node<'t>,
        what: What<'t>,
        module: Option<&ModuleRef>,
    ) {
        let at = self.source.span(name);
        let text = plain(name, self.source);
        let (path, everything) = match what {
            What::Named(outer) => (imported_from(module, outer, text), false),
            What::Whole | What::Required => (whole_module(module, text), true),
        };
        let target = Target::Path(path.clone());
        self.refer(ReferenceRole::Import, text, target, at);
        let own = self.source.text(own);
        self.import(Some(own), path, (false, everything), at);
        if what == What::Required {
            // The name stands for the one thing too that the module may consist of. A search for the
            // uses of that thing finds the file by this name.
            let path = imported_from(module, DEFAULT, text);
            self.import(Some(own), path, (false, false), at);
        }
    }

    /// `const x = require('./y')` and `const { x } = require('./y')`.
    pub(super) fn take_required(&mut self, node: Node<'t>, name: Node<'t>, text: Node<'t>) {
        let module = self.module(text);
        if name.kind() == "identifier" {
            self.take_one(name, name, What::Required, module.as_ref());
            return;
        }
        let names = taken_names(name);
        if names.is_empty() {
            let at = self.source.span(node);
            let path = whole_module(module.as_ref(), self.source.text(text));
            self.import(None, path, (false, false), at);
        }
        for (key, own) in names {
            if let Some(outer) = member_name(key, self.source) {
                self.take_one(key, own, What::Named(outer.text), module.as_ref());
            }
        }
    }

    /// `import('./x')`. Waiting for it gives the module.
    pub(super) fn import_later(&mut self, call: Node<'t>) -> Value<'t> {
        let value = self.require(call);
        Value {
            within: None,
            promised: value.within,
            ..Value::unknown(value.at)
        }
    }

    /// `require('./x')`, wherever it stands.
    pub(super) fn require(&mut self, call: Node<'t>) -> Value<'t> {
        let at = self.source.span(call);
        let arguments = call.child_by_field_name("arguments");
        let first = arguments.and_then(|own| named_children(own).first().copied());
        let Some(first) = first else {
            return Value::unknown(at);
        };
        if literal(first, self.source).is_none() {
            self.gap(GapReason::DynamicName, self.source.span(first));
            return Value::unknown(at);
        }
        let module = self.module(first);
        let path = whole_module(module.as_ref(), self.source.text(first));
        self.import(None, path, (false, false), self.source.span(first));
        Value {
            within: module.map(Within::of_module),
            ..Value::unknown(at)
        }
    }

    pub(super) fn enter_export(&mut self, node: Node<'t>) -> Way<'t> {
        if let Some(text) = node.child_by_field_name("source") {
            self.pass_on(node, text);
            return Way::Past;
        }
        if let Some(clause) = child_of(node, &["export_clause"]) {
            for own in named_children(clause) {
                if let Some(name) = own.child_by_field_name("name") {
                    let alias = own.child_by_field_name("alias").unwrap_or(name);
                    let is_type = has_token(node, "type") || has_token(own, "type");
                    self.refer_to_passed(name, is_type);
                    self.pass_own(name, plain(alias, self.source));
                }
            }
            return Way::Past;
        }
        let Some(word) = token(node, "=").or_else(|| token(node, DEFAULT)) else {
            return Way::Into;
        };
        if let Some(declared) = node.child_by_field_name("declaration") {
            if let Some(name) = declared.child_by_field_name("name") {
                let path = self.own_path(self.space(), self.source.text(name));
                // It is no part of what is declared.
                self.import(Some(DEFAULT), path, (true, false), self.source.span(word));
            }
            return Way::Into;
        }
        let value = node.child_by_field_name("value");
        let value = value.or_else(|| named_children(node).last().copied());
        if let Some(value) = value {
            let at = self
                .source
                .between(node.start_byte(), node.start_byte() + 6);
            let comment = self.take_comment();
            let value = inner(value, self.source);
            self.export_value(node, (DEFAULT, at, None), value, comment);
        }
        Way::Into
    }

    pub(super) fn leave_export(&mut self, left: &mut Left<'t>) {
        let value = left.parts.pop().map(|part| *part.gives);
        self.settle(left.node, value.as_ref());
    }

    /// `export … from './x'`.
    fn pass_on(&mut self, node: Node<'t>, text: Node<'t>) {
        let module = self.module(text);
        let written = self.source.text(text);
        if let Some(clause) = child_of(node, &["export_clause"]) {
            for own in named_children(clause) {
                let Some(name) = own.child_by_field_name("name") else {
                    continue;
                };
                let alias = own.child_by_field_name("alias").unwrap_or(name);
                let (inner, at) = (plain(name, self.source), self.source.span(name));
                let path = imported_from(module.as_ref(), inner, inner);
                let target = Target::Path(path.clone());
                self.refer(ReferenceRole::Import, inner, target, at);
                self.import(Some(plain(alias, self.source)), path, (true, false), at);
            }
            return;
        }
        let path = whole_module(module.as_ref(), written);
        let whole = child_of(node, &["namespace_export"]).and_then(first_child);
        let Some(name) = whole else {
            self.import(None, path, (true, true), self.source.span(text));
            return;
        };
        let (inner, at) = (plain(name, self.source), self.source.span(name));
        let target = Target::Path(path.clone());
        self.refer(ReferenceRole::Import, inner, target, at);
        self.import(Some(inner), path, (true, true), at);
    }

    /// States where a name leads in a list of those that are passed on. It may be one of a value or,
    /// when there is no such value or the list says so, one of a type.
    pub(super) fn refer_to_passed(&mut self, node: Node<'t>, is_type: bool) {
        let (name, at) = (self.source.text(node), self.source.span(node));
        let value = self.lookup(name, false);
        let of_type = self.lookup(name, true);
        if let Some(id) = of_type.filter(|_| is_type || value.is_none()) {
            let target = Target::Path(self.path(id));
            self.refer(ReferenceRole::Type, name, target, at);
            return;
        }
        let own = value.and_then(|id| self.outline.binding(id));
        if own.is_some_and(|own| !own.is_item && matches!(own.kind, Kind::Variable)) {
            // For a variable of a block no reference stands, which would hold the name.
            self.facts.word(name);
        }
        self.read_name(name, at, ReferenceRole::Value, false);
    }

    /// Passes a name of the file on, under its own name or another one.
    pub(super) fn pass_own(&mut self, node: Node<'t>, outer: &'t str) {
        let (name, at) = (self.source.text(node), self.source.span(node));
        let known = self.lookup(name, false).or_else(|| self.lookup(name, true));
        let outline = self.outline;
        let Some((id, own)) = known.and_then(|id| Some((id, outline.binding(id)?))) else {
            // It is nothing of the file. Without a word others would take what has the name here.
            if outline.is_given(outer) {
                self.offer(outer, nowhere(name), false, at);
            }
            return;
        };
        let path = if let Kind::Import(import) = &own.kind {
            if !own.is_changed {
                self.offer_import(outer, import, name, at);
                return;
            }
            nowhere(name)
        } else if name == outer && !outline.is_open(outer) {
            // It is there for others as what it is.
            return;
        } else {
            self.path(id)
        };
        self.offer(outer, path, false, at);
    }

    /// Passes on what an import takes in. Only the other module tells whether `require` gives its
    /// names or the one thing that it consists of, so both are passed on.
    fn offer_import(&mut self, outer: &'t str, import: &Imported<'t>, written: &str, at: Span) {
        let is_whole = !matches!(import.what, What::Named(_));
        self.offer(outer, path_of_import(import, written), is_whole, at);
        if matches!(import.what, What::Required) {
            let path = imported_from(import.module.as_ref(), DEFAULT, written);
            self.offer(outer, path, false, at);
        }
    }

    /// Passes on a module that is taken in where it is given a name for others. False when the value
    /// is something else.
    fn offer_taken(&mut self, outer: &'t str, value: Node<'t>, at: Span) -> bool {
        let Some(text) = module_taken(value, self.source) else {
            return false;
        };
        let import = Imported {
            module: self.module(text),
            what: if value.kind() == "await_expression" {
                What::Whole
            } else {
                What::Required
            },
        };
        self.offer_import(outer, &import, self.source.text(text), at);
        true
    }

    /// States one value of a name that is passed on. Other files find each of them. A name whose
    /// value cannot be told is kept, so that a search for it does not claim that it is not there.
    fn offer(&mut self, outer: &'t str, path: NamePath, everything: bool, at: Span) {
        if path.candidates.is_empty() {
            self.facts.word(outer);
        }
        let is_unsure = self.outline.is_unsure(outer);
        let unsure = is_unsure.then(|| (nowhere(outer), false));
        for (path, everything) in [Some((path, everything)), unsure].into_iter().flatten() {
            if self.offered.insert((outer, path.clone())) {
                self.import(Some(outer), path, (true, everything), at);
            }
        }
    }

    /// States that a name which is passed on stands for what is declared under it here, where it
    /// may stand for something else too.
    pub(super) fn offer_declared(&mut self, name: &'t str, at: Span) {
        if self.outline.is_open(name) {
            let path = self.own_path(self.space(), name);
            self.offer(name, path, false, at);
        }
    }

    /// Who sees what is declared by the value of a name that is passed on. Where the name may stand
    /// for something else too, others come to it by the name alone.
    pub(super) fn offered(&self, name: &str) -> Visibility {
        if self.outline.is_open(name) {
            Visibility::Private
        } else {
            Visibility::Public
        }
    }

    /// What an assignment to this passes on, unless the names are the file's own here.
    fn passed_by(&self, left: Node<'t>) -> Option<Passed<'t>> {
        let own = passed(left, self.source).filter(|_| !self.has_own_exports());
        own.map(|(_, own)| own)
    }

    fn has_own_exports(&self) -> bool {
        let mut names = ["exports", "module"].into_iter();
        names.any(|name| self.lookup(name, false).is_some())
    }

    /// States that a name which nobody finds leads nowhere. Without a word others would take what
    /// has the name here.
    fn offer_nothing(&mut self, name: Node<'t>) {
        if let Some((name, at)) = self.member_name(name)
            && !self.outline.is_given(name)
        {
            self.offer(name, nowhere(name), false, at);
        }
    }

    /// `Object.assign(exports, …)` and `Object.defineProperty(exports, …)`, and the same with a class.
    pub(super) fn enter_gifts(&mut self, call: Node<'t>) {
        let Some((object, gifts)) = gifts_to_any(call, self.source) else {
            return;
        };
        if self.has_own_exports() || through(object, self.source).is_none() {
            self.replace_by_gifts(object, &gifts);
            return;
        }
        let is_top = self.functions.len() == 1;
        let is_lost = self.outline.is_lost(call);
        for gift in gifts {
            match gift {
                Gift::One(name, _) if is_lost => self.offer_nothing(name),
                Gift::One(name, value) => self.define(name, value.filter(|_| is_top)),
                Gift::Members(object) if is_top && !is_lost => {
                    self.passes_on.insert(object.id());
                }
                Gift::Members(object) => {
                    for own in named_children(object) {
                        let key = own.child_by_field_name("key");
                        let key = key.or_else(|| own.child_by_field_name("name"));
                        let key = key.unwrap_or(own);
                        if is_lost {
                            self.offer_nothing(key);
                        } else {
                            self.define(key, None);
                        }
                    }
                }
                Gift::Module(text) if is_top && !is_lost => self.pass_copy(text),
                Gift::Module(_) => {}
                Gift::Any(place) => self.gap(GapReason::DynamicName, self.source.span(place)),
            }
        }
    }

    /// Passes on a name by its description, whose value may not be told.
    fn define(&mut self, name: Node<'t>, value: Option<Node<'t>>) {
        let Some((name, at)) = self.member_name(name).filter(|(name, _)| *name != MARK) else {
            return;
        };
        let Some(value) = value else {
            self.offer(name, nowhere(name), false, at);
            return;
        };
        if !says_new(name, value, self.source) {
            return;
        }
        if value.kind() == "identifier" {
            self.pass_own(value, name);
        } else if !self.offer_taken(name, value, at) {
            let path = self.path_of_member(value);
            self.offer(name, path, false, at);
        }
    }

    /// Where `x.name` leads when `x` is all of another module.
    fn path_of_member(&self, value: Node<'t>) -> NamePath {
        let written = self.source.text(value);
        let own = value.child_by_field_name("object");
        let own = own.filter(|own| own.kind() == "identifier");
        let own = own.and_then(|own| self.lookup(self.source.text(own), false));
        let own = own.and_then(|own| self.outline.binding(own));
        let name = value.child_by_field_name("property");
        if let Some((own, name)) = own.filter(|own| !own.is_changed).zip(name)
            && let Kind::Import(import) = &own.kind
            && matches!(import.what, What::Whole | What::Required)
        {
            return imported_from(import.module.as_ref(), self.source.text(name), written);
        }
        nowhere(written)
    }

    /// `module.exports = x` and `exports.x = y`, which pass something on at the top of a file.
    pub(super) fn enter_assignment(&mut self, node: Node<'t>) -> Way<'t> {
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return Way::Into;
        };
        let Some(own) = self.passed_by(left) else {
            self.enter_member(left, right);
            return Way::Into;
        };
        let outline = self.outline;
        if outline.is_lost(node) {
            if let Passed::One(name) = own {
                self.offer_nothing(name);
            }
            self.speak_of(right);
            self.passed.insert(left.id());
            return Way::Into;
        }
        let value = outline.value_of(node, self.source).unwrap_or(right);
        if self.functions.len() > 1 {
            self.offer_later(own, left, value);
            self.speak_of(right);
            return Way::Into;
        }
        if !matches!(own, Passed::Any(_)) {
            self.passed.insert(left.id());
        }
        match own {
            Passed::One(name) => {
                let Some((text, at)) = self.member_name(name) else {
                    return Way::Into;
                };
                let declaring = outline.declaring(value).filter(|own| *own != node);
                if let Some(declaring) = declaring {
                    if says_new(text, value, self.source) {
                        self.offer_shared((text, at), declaring, value);
                    } else {
                        self.offer_nothing(name);
                    }
                } else {
                    let comment = self.take_comment();
                    self.export_value(node, (text, at, Some(name)), value, comment);
                }
            }
            Passed::Any(name) => self.gap(GapReason::DynamicName, self.source.span(name)),
            Passed::All if value.kind() == "object" => {
                self.passes_on.insert(value.id());
            }
            Passed::All => {
                let at = self.source.span(left);
                if let Some(text) = module_taken(value, self.source) {
                    self.pass_all(text);
                    let path = self.default_of(text);
                    self.offer(DEFAULT, path, false, self.source.span(text));
                } else {
                    let comment = self.take_comment();
                    self.export_value(node, (DEFAULT, at, None), value, comment);
                }
            }
        }
        Way::Into
    }

    /// Passes on under one more name what another assignment of the same chain declares.
    fn offer_shared(&mut self, (outer, at): (&'t str, Span), declaring: Node<'t>, value: Node<'t>) {
        let left = declaring.child_by_field_name("left");
        let known = match left.and_then(|left| self.passed_by(left)) {
            Some(Passed::One(name)) => self.member_name(name).map(|(name, _)| name),
            // The members of an object are passed on one by one, and no name stands for all of it.
            Some(Passed::All) if value.kind() != "object" => Some(DEFAULT),
            Some(Passed::All | Passed::Any(_)) | None => None,
        };
        if known == Some(outer) {
            return;
        }
        // Something else of the file that has the name would be found under it too.
        let only = known
            .filter(|name| self.lookup(name, false).is_none() && !self.outline.is_declared(name));
        let path = only.map(|name| self.own_path(self.space(), name));
        self.offer(outer, path.unwrap_or_else(|| nowhere(outer)), false, at);
    }

    /// States that a name which is passed on is given another value when a function runs.
    fn offer_later(&mut self, own: Passed<'t>, left: Node<'t>, value: Node<'t>) {
        let named = match own {
            Passed::One(name) => self.member_name(name),
            Passed::All => Some((DEFAULT, self.source.span(left))),
            Passed::Any(name) => {
                self.gap(GapReason::DynamicName, self.source.span(name));
                None
            }
        };
        if let Some((name, at)) = named
            && self.outline.is_given(name)
            && says_new(name, value, self.source)
        {
            self.offer(name, nowhere(name), false, at);
        }
    }

    /// `exports.x += y`, which gives the name another value.
    pub(super) fn enter_change(&mut self, node: Node<'t>) {
        let Some(left) = node.child_by_field_name("left") else {
            return;
        };
        if let Some(own) = self.passed_by(left) {
            self.offer_later(own, left, node);
        }
    }

    /// Passes on whatever another module does.
    fn pass_all(&mut self, text: Node<'t>) {
        let module = self.module(text);
        let path = whole_module(module.as_ref(), self.source.text(text));
        self.import(None, path, (true, true), self.source.span(text));
    }

    /// The one thing that another module consists of, or what it passes on as its default.
    fn default_of(&self, text: Node<'t>) -> NamePath {
        let module = self.module(text);
        imported_from(module.as_ref(), DEFAULT, self.source.text(text))
    }

    /// Passes on a copy of what another module does. A copy has a default only when that is one of
    /// the names there: what the module consists of is nothing that is copied.
    fn pass_copy(&mut self, text: Node<'t>) {
        self.pass_all(text);
        if self.outline.is_given(DEFAULT) && !self.outline.is_open(DEFAULT) {
            return;
        }
        let at = self.source.span(text);
        for path in [self.default_of(text), nowhere(DEFAULT)] {
            self.offer(DEFAULT, path, false, at);
        }
    }

    /// `...x` in an object: what a file passes on, or one that a constant holds.
    pub(super) fn enter_spread(&mut self, node: Node<'t>, around: Option<Node<'t>>) {
        if !around.is_some_and(|around| self.passes_on.contains(&around.id())) {
            if let Some((id, Shape::Object)) = self.holder(around) {
                self.take_in_members(id, node);
            }
            return;
        }
        let value = first_child(node);
        let Some(value) = value else { return };
        if let Some(text) = module_taken(value, self.source) {
            self.pass_copy(text);
        } else {
            self.gap(GapReason::DynamicName, self.source.span(value));
        }
    }

    /// Passes a value on under a name. One that has no name yet is declared by it.
    pub(super) fn export_value(
        &mut self,
        node: Node<'t>,
        (name, at, named): Outer<'t>,
        value: Node<'t>,
        comment: Comment<'t>,
    ) {
        if value.kind() == "identifier" {
            // It is read here, unlike a name in a list of those that are passed on.
            self.pass_own(value, name);
            return;
        }
        if self.outline.is_given(name) && !says_new(name, value, self.source)
            || self.offer_taken(name, value, at)
        {
            return;
        }
        let held = holds(value);
        let kind = match held {
            Some(Holds::Function) => DeclarationKind::Function,
            Some(Holds::Class | Holds::Object) => DeclarationKind::Type,
            None => DeclarationKind::Constant,
        };
        let id = self.declare(New {
            named,
            generics: self.generics(value),
            visibility: self.offered(name),
            space: self.space(),
            ..New::of(node, name, at, kind)
        });
        let Some(id) = id else { return };
        self.offer_declared(name, at);
        self.held.push(id);
        self.later(node, Opened::Held);
        if held.is_some() {
            let given = Given {
                id: Some(id),
                comment,
                ..Given::default()
            };
            self.given.insert(value.id(), given);
        } else {
            self.mark(value, Portion::Body);
            self.results.insert(node.id(), id);
        }
    }
}
