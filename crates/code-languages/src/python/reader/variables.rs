//! The variables of a module and of a class: how they are declared and what type they are of.

use tree_sitter::Node;
use yw_code_model::facts::{DeclarationKind, LocalId};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::Term;

use super::super::outline::Kind;
use super::super::terms;
use super::super::written::{only, parts, standard};
use super::Reader;
use super::annotations::Depth;
use super::binds::is_pattern;
use super::flow::Closer;

impl<'t> Reader<'t, '_> {
    /// The statement starts: what it gives values is marked, and what it declares is declared.
    pub(super) fn enter_assignment(&mut self, node: Node<'t>) {
        let left = node.child_by_field_name("left");
        self.mark(left);
        let is_alias = node
            .child_by_field_name("type")
            .and_then(only)
            .and_then(|written| self.library(written))
            .is_some_and(|(module, name)| standard(&module) == "typing" && name == "TypeAlias");
        if is_alias {
            self.aliases.insert(node.id());
        }
        let Some(left) = left else {
            return;
        };
        self.computed_list(node, left);
        if !matches!(self.block_kind(), Kind::Module | Kind::Class) {
            return;
        }
        let names = if left.kind() == "identifier" {
            vec![left]
        } else if is_pattern(left.kind()) {
            parts(left)
        } else {
            return;
        };
        let mut source = None;
        for name in names {
            if name.kind() == "identifier" {
                let declared = self.declare_variable(node, name, is_alias);
                source = source.or(declared);
            }
        }
        if let Some(source) = source {
            self.sources.push(source);
            self.closers.push((node.id(), Closer::Source));
        }
        if is_alias && let Some(right) = node.child_by_field_name("right") {
            let term = self.annotation(right, Depth::TOLD);
            if let Some(own) = source.and_then(|id| self.facts.declaration(id)) {
                own.result = term;
            }
        }
    }

    /// The declaration that a statement of a module or of a class makes for a name; none when the
    /// name was declared before.
    pub(super) fn declare_variable(
        &mut self,
        statement: Node<'t>,
        node: Node<'t>,
        is_alias: bool,
    ) -> Option<LocalId> {
        let name = self.source.text(node);
        if self.block_kind() == Kind::Class {
            let class = self.classes.last()?;
            let own = class.fields.get(name)?;
            return (own.statement == statement.id()).then_some(own.id);
        }
        let is_replaced = self.blocks.last().is_some_and(|block| {
            let block = self.outline.block(*block);
            block.is_some_and(|block| block.is_replaced(name))
        });
        if name == "__all__" || is_replaced || self.variables.contains_key(name) {
            return None;
        }
        let kind = if is_alias {
            DeclarationKind::Alias
        } else {
            DeclarationKind::Constant
        };
        let id = self.declare(kind, node, statement, statement.id())?;
        self.variables.insert(name, id);
        self.told.marks.declarations.insert(statement.id());
        self.told.marks.names.insert(node.id());
        if let Some(right) = statement.child_by_field_name("right")
            && !is_alias
        {
            self.told.marks.bodies.insert(right.id());
        }
        Some(id)
    }

    /// A list of the names of a module that is not written out leaves a gap.
    pub(super) fn computed_list(&mut self, statement: Node<'t>, left: Node<'t>) {
        let is_list = self.block_kind() == Kind::Module && self.source.text(left) == "__all__";
        if is_list
            && self.outline.listed.is_none()
            && let Some(right) = statement.child_by_field_name("right")
        {
            self.gap(GapReason::DynamicName, self.source.span(right));
        }
    }

    /// States the type of a variable of the module.
    pub(super) fn settle_variable(
        &mut self,
        name: &'t str,
        value: Option<Term>,
        annotation: Option<Term>,
    ) {
        let Some(root) = self.blocks.first().copied() else {
            return;
        };
        let is_given_again = self
            .outline
            .block(root)
            .is_some_and(|root| root.writes(name) > 1);
        // What an annotation states holds for every value that the variable is given.
        if annotation.is_some() {
            self.annotated.insert((root, name));
        } else if self.annotated.contains(&(root, name)) {
            return;
        }
        let Some(own) = self.variables.get(name).copied() else {
            return;
        };
        let Some(own) = self.facts.declaration(own) else {
            return;
        };
        if own.kind == DeclarationKind::Alias {
            return;
        }
        let at = own.extent;
        if let Some(annotation) = annotation {
            own.result = annotation;
        } else if is_given_again {
            own.result = terms::unknown(at);
        } else if let Some(value) = value {
            own.result = terms::inferred(value);
        }
    }
}
