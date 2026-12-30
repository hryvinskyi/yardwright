//! What a file takes in from others, and what it passes on.

use tree_sitter::Node;
use yw_code_model::facts::{
    DeclarationKind, Import, ModuleRef, NamePath, ReferenceRole, Target, Visibility,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;

use super::flow::Opened;
use super::items::New;
use super::names::{DEFAULT, Within, imported_from, path_of_import, whole_module};
use super::values::Value;
use super::{Given, Left, Reader};
use crate::parts::digests::Portion;
use crate::parts::limits::is_name;
use crate::parts::walk::Way;
use crate::typescript::comments::Comment;
use crate::typescript::modules::module_named;
use crate::typescript::outline::{Kind, What, imported, taken_names};
use crate::typescript::written::{
    Holds, Passed, child_of, holds, inner, literal, member_name, module_taken, named_children,
    passed, plain, token,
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
        let known = self.lookup(name, false).or_else(|| self.lookup(name, true));
        let outline = self.outline;
        let Some((id, own)) = known.and_then(|id| Some((id, outline.binding(id)?))) else {
            return;
        };
        let (path, everything) = if let Kind::Import(import) = &own.kind {
            let is_whole = !matches!(import.what, What::Named(_));
            (path_of_import(import, name), is_whole)
        } else if name == outer {
            // It is there for others as what it is.
            return;
        } else {
            (self.path(id), false)
        };
        let at = self.source.span(node);
        self.import(Some(outer), path, (true, everything), at);
    }

    /// `module.exports = x` and `exports.x = y`, which pass something on at the top of a file.
    pub(super) fn enter_assignment(&mut self, node: Node<'t>) -> Way<'t> {
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return Way::Into;
        };
        let is_top = self.functions.len() == 1 && self.lookup("exports", false).is_none();
        let Some(own) = passed(left, self.source).filter(|_| is_top) else {
            return Way::Into;
        };
        self.passed.insert(left.id());
        let comment = self.take_comment();
        let value = inner(right, self.source);
        match own {
            Passed::One(name) => {
                if let Some((text, at)) = self.member_name(name) {
                    self.export_value(node, (text, at, Some(name)), value, comment);
                }
            }
            Passed::All if value.kind() == "object" => self.passes_on = Some(value.id()),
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

    /// Passes on whatever another module does.
    fn pass_all(&mut self, text: Node<'t>) {
        let module = self.module(text);
        let path = whole_module(module.as_ref(), self.source.text(text));
        self.import(None, path, (true, true), self.source.span(text));
    }

    /// `...require('./x')` in what a file passes on.
    pub(super) fn enter_spread(&mut self, node: Node<'t>, around: Option<Node<'t>>) {
        if !around.is_some_and(|around| self.passes_on == Some(around.id())) {
            return;
        }
        let value = node.named_child(0);
        if let Some(text) = value.and_then(|value| module_taken(value, self.source)) {
            self.pass_all(text);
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
            self.passed.insert(value.id());
            self.pass_own(value, name);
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
            visibility: Visibility::Public,
            space: self.space(),
            ..New::of(node, name, at, kind)
        });
        let Some(id) = id else { return };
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
