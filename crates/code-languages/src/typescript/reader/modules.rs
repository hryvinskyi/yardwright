//! What a file takes in from others, and what it passes on.

use tree_sitter::Node;
use yw_code_model::facts::{
    DeclarationKind, Import, ModuleRef, NamePath, ReferenceRole, Target, Visibility,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;

use super::flow::Opened;
use super::items::New;
use super::names::{Within, imported_from, nowhere, path_of_import, whole_module};
use super::values::Value;
use super::{Given, Left, Reader};
use crate::parts::digests::Portion;
use crate::parts::limits::is_name;
use crate::parts::walk::Way;
use crate::typescript::comments::Comment;
use crate::typescript::modules::module_named;
use crate::typescript::outline::{Kind, What, imported, taken_names};
use crate::typescript::passing::{Gift, MARK, Passed, gifts_to_any, passed, says_new, through};
use crate::typescript::written::{
    DEFAULT, Holds, child_of, holds, inner, literal, member_name, module_taken, named_children,
    plain, token,
};

/// A name that a file passes on, with its place and its node.
type Outer<'t> = (&'t str, Span, Option<Node<'t>>);

impl<'t> Reader<'t, '_> {
    fn module(&self, text: Node<'t>) -> Option<ModuleRef> {
        let own = literal(text, self.source)?;
        module_named(self.file.directory, own.text)
    }

    /// States one name of an import or an export.
    fn import(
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
        self.import(Some(self.source.text(own)), path, (false, everything), at);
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
            within: module.map(|module| Within {
                module,
                space: None,
            }),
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
        let whole = child_of(node, &["namespace_export"]).and_then(|own| own.named_child(0));
        let Some(name) = whole else {
            self.import(None, path, (true, true), self.source.span(text));
            return;
        };
        let (inner, at) = (plain(name, self.source), self.source.span(name));
        let target = Target::Path(path.clone());
        self.refer(ReferenceRole::Import, inner, target, at);
        self.import(Some(inner), path, (true, true), at);
    }

    /// Passes a name of the file on, under its own name or another one.
    pub(super) fn pass_own(&mut self, node: Node<'t>, outer: &'t str) {
        let name = self.source.text(node);
        self.facts.word(name);
        let at = self.source.span(node);
        let known = self.lookup(name, false).or_else(|| self.lookup(name, true));
        let outline = self.outline;
        let Some((id, own)) = known.and_then(|id| Some((id, outline.binding(id)?))) else {
            // It is nothing of the file. Without a word others would take what has the name here.
            if outline.is_given(outer) {
                self.offer(outer, nowhere(name), false, at);
            }
            return;
        };
        let (path, everything) = if let Kind::Import(import) = &own.kind {
            let is_whole = !matches!(import.what, What::Named(_));
            if own.is_changed {
                (nowhere(name), false)
            } else {
                (path_of_import(import, name), is_whole)
            }
        } else if name == outer && !outline.is_open(outer) {
            // It is there for others as what it is.
            return;
        } else {
            (self.path(id), false)
        };
        self.offer(outer, path, everything, at);
    }

    /// States one value of a name that is passed on. Other files find each of them.
    fn offer(&mut self, outer: &'t str, path: NamePath, everything: bool, at: Span) {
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
                Gift::Module(text) if is_top && !is_lost => self.pass_all(text),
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
        } else {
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
            return Way::Into;
        };
        let outline = self.outline;
        if outline.is_lost(node) {
            if let Passed::One(name) = own {
                self.offer_nothing(name);
            }
            self.passed.insert(left.id());
            return Way::Into;
        }
        let value = outline.value_of(node, self.source).unwrap_or(right);
        if self.functions.len() > 1 {
            self.offer_later(own, left, value);
            return Way::Into;
        }
        if !matches!(own, Passed::Any(_)) {
            self.passed.insert(left.id());
        }
        let comment = self.take_comment();
        match own {
            Passed::One(name) => {
                if let Some((text, at)) = self.member_name(name) {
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
                } else {
                    self.export_value(node, (DEFAULT, at, None), value, comment);
                }
            }
        }
        Way::Into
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

    /// `...require('./x')` in what a file passes on.
    pub(super) fn enter_spread(&mut self, node: Node<'t>, around: Option<Node<'t>>) {
        if !around.is_some_and(|around| self.passes_on.contains(&around.id())) {
            return;
        }
        let value = node.named_child(0);
        let Some(value) = value else { return };
        if let Some(text) = module_taken(value, self.source) {
            self.pass_all(text);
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
        if self.outline.is_given(name) && !says_new(name, value, self.source) {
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
