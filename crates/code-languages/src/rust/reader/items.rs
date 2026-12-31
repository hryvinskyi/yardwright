//! What a file declares.

use tree_sitter::Node;
use yw_code_model::digest::Digest;
use yw_code_model::facts::{
    Attribute, ChildModule, Declaration, DeclarationKind, Import, LocalId, NameGround, NamePath,
    Parameter, ReferenceRole, Supertype, SupertypeRole, Target, Visibility,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Term, TermKind};

use super::{Gives, Held, HeldKind, Reader, Undo, terms};
use crate::parts::limits::is_name;
use crate::parts::paths::NamePathBuilder;
use crate::parts::scopes::Reach;
use crate::parts::walk::{Open, Way};
use crate::rust::library::future_of;
use crate::rust::lookup::within;
use crate::rust::standing::Own;
use crate::rust::written::{Segment, Written, is_type_name};

/// The kind of the list of fields that have a position in place of a name.
pub(super) const NAMELESS_FIELDS: &str = "ordered_field_declaration_list";

/// Whether a node of this kind declares something, and gives nothing to the node above it.
pub(super) fn is_item(kind: &str) -> bool {
    matches!(
        kind,
        "mod_item"
            | "foreign_mod_item"
            | "struct_item"
            | "union_item"
            | "enum_item"
            | "enum_variant"
            | "field_declaration"
            | "trait_item"
            | "impl_item"
            | "type_item"
            | "associated_type"
            | "const_item"
            | "static_item"
            | "function_item"
            | "function_signature_item"
            | "use_declaration"
            | "extern_crate_declaration"
            | "macro_definition"
    )
}

/// Who may use what is written behind this.
pub(super) fn visibility(written: &str) -> Visibility {
    match written {
        "pub" => Visibility::Public,
        "pub(self)" => Visibility::Private,
        _ => Visibility::Package,
    }
}

/// A declaration before it is told.
struct New<'t> {
    name: &'t str,
    /// Where its name stands.
    site: Node<'t>,
    kind: DeclarationKind,
    visibility: Visibility,
    result: Term,
    target: Option<NamePath>,
    contract: Option<NamePath>,
}

impl<'t> Reader<'t, '_> {
    /// Enters what declares something; none when the node does not.
    pub(super) fn enter_item(
        &mut self,
        node: Node<'t>,
        above: Option<&Open<'t, Gives<'t>>>,
        own: Own<'t>,
    ) -> Option<Way<'t>> {
        let around = above.map_or("", |above| above.node.kind());
        if around == NAMELESS_FIELDS {
            let position = above.map_or(0, |above| above.parts.len());
            self.enter_nameless_field(node, position);
            return None;
        }
        match node.kind() {
            "mod_item" => return Some(self.enter_module(node, &own)),
            "use_declaration" | "extern_crate_declaration" => {
                self.import(node);
                return Some(Way::Past);
            }
            "macro_definition" => {
                let visibility = if own.exported {
                    Visibility::Public
                } else {
                    Visibility::Private
                };
                let hidden = Term::unknown(GapReason::MacroCall, None);
                self.declare_named(node, DeclarationKind::Function, visibility, hidden);
                self.words(node);
                return Some(Way::Past);
            }
            "impl_item" => return Some(self.enter_implementation(node, &own)),
            "struct_item" | "union_item" | "enum_item" | "trait_item" => {
                self.enter_type(node, &own);
            }
            "type_item" | "associated_type" => {
                self.read_generics(node, self.is_in_type());
                self.enter_member(node, DeclarationKind::Alias);
            }
            "const_item" | "static_item" => {
                self.enter_member(node, DeclarationKind::Constant);
                self.open(Reach::Function);
            }
            "function_item" | "function_signature_item" => self.enter_function(node, &own),
            "enum_variant" => self.enter_variant(node),
            "field_declaration" => self.enter_member(node, DeclarationKind::Field),
            "foreign_mod_item" => {}
            _ => return None,
        }
        Some(Way::Into)
    }

    /// Completes a declaration by what stands in it.
    pub(super) fn leave_item(&mut self, left: &Open<'t, Gives<'t>>) {
        let node = left.node;
        let gave = |field| match left.gave(field) {
            Some(Gives::Term(term)) => Some(term.clone()),
            _ => None,
        };
        match node.kind() {
            "field_declaration" | "type_item" | "associated_type" | "const_item"
            | "static_item" | "impl_item" => {
                if let Some(term) = gave("type") {
                    self.state_result(term);
                }
            }
            "function_item" | "function_signature_item" => {
                if let Some(term) = gave("return_type").filter(|_| !self.is_in_macro()) {
                    self.state_result(self.returned(node, term));
                }
            }
            _ => {}
        }
    }

    /// The type that using the present declaration gives.
    pub(super) fn state_result(&mut self, result: Term) {
        if self.is_quiet {
            return;
        }
        let own = self.held.last().map(|held| held.id);
        if let Some(own) = own.and_then(|id| self.facts.declaration(id)) {
            own.result = result;
        }
    }

    /// Whether the present declaration is a macro, of which nobody knows what it gives.
    fn is_in_macro(&mut self) -> bool {
        let own = self.held.last().map(|held| held.id);
        let own = own.and_then(|id| self.facts.declaration(id));
        own.is_some_and(|own| own.result == Term::unknown(GapReason::MacroCall, None))
    }

    /// Adds a parameter to the function that the walk is in.
    pub(super) fn state_parameter(&mut self, name: String, term: Term) {
        let own = self.held.last().map(|held| held.id);
        if let Some(own) = own.and_then(|id| self.facts.declaration(id)) {
            own.parameters.push(Parameter { name, term });
        }
    }

    /// The type that a function gives whose text says that it gives this one.
    fn returned(&self, node: Node<'t>, term: Term) -> Term {
        let mut cursor = node.walk();
        let is_async = node
            .children(&mut cursor)
            .find(|child| child.kind() == "function_modifiers")
            .is_some_and(|marks| {
                let mut words = self.source.text(marks).split_whitespace();
                words.any(|word| word == "async")
            });
        if !is_async {
            return term;
        }
        let at = term.at.unwrap_or_else(|| self.source.span(node));
        terms::stated(future_of(term), at)
    }

    fn enter_module(&mut self, node: Node<'t>, own: &Own<'t>) -> Way<'t> {
        let Some(name) = self.name_in(node) else {
            return Way::Past;
        };
        if node.child_by_field_name("body").is_none() {
            self.child(name, own);
            return Way::Past;
        }
        let Some(scope) = self.lookup.outline().opened.get(&node.id()).copied() else {
            self.gap(
                GapReason::GrammarError,
                name.node,
                Some("modules lie deeper in each other than is read"),
            );
            self.words(node);
            return Way::Past;
        };
        let visibility = self.visibility_of(node);
        let nothing = Term::unknown(GapReason::Other, None);
        let id = self.declare_named(node, DeclarationKind::Module, visibility, nothing);
        self.hold(id, HeldKind::Module, None);
        self.places.push(scope);
        self.later(Undo::Place);
        self.open(Reach::Function);
        self.read_generics(node, false);
        Way::Into
    }

    /// States a module that another file holds.
    fn child(&mut self, name: Segment<'t>, own: &Own<'t>) {
        let scope = self.place();
        let is_moved = self
            .lookup
            .outline()
            .scopes
            .get(scope)
            .is_some_and(|scope| scope.moved);
        if own.moved.is_some() || is_moved {
            let detail = own.moved.unwrap_or("the module around it is moved");
            self.gap(GapReason::UnresolvedName, name.node, Some(detail));
            return;
        }
        let Some(site) = self.source.site(self.source.span(name.node)) else {
            return;
        };
        for above in self.lookup.above_children(scope) {
            let child = ChildModule {
                module: within(&above, name.name),
                conditions: self.standing.conditions().to_vec(),
            };
            self.facts.child(child, site);
        }
    }

    fn enter_implementation(&mut self, node: Node<'t>, own: &Own<'t>) -> Way<'t> {
        let (Some(of), Some(body)) = (
            node.child_by_field_name("type"),
            node.child_by_field_name("body"),
        ) else {
            return Way::Past;
        };
        let mut cursor = node.walk();
        let mut header = node
            .children(&mut cursor)
            .take_while(|child| *child != body);
        let mut is_negative = false;
        if header.any(|child| {
            is_negative |= child.kind() == "!";
            child.has_error()
        }) {
            // Whose members these are is not known.
            self.broken(node);
            return Way::Past;
        }
        if is_negative {
            return Way::Past;
        }
        self.read_generics(node, false);
        let (target, name) = self.target(of);
        let of_trait = node.child_by_field_name("trait");
        let contract = of_trait
            .and_then(|own| Written::of(own, self.source))
            .map(|path| self.path_of_type(&path));
        let members = contract.is_some().then_some(Visibility::Public);
        let id = self.declare(
            node,
            &New {
                name: target.name(),
                site: name,
                kind: DeclarationKind::Implementation,
                visibility: Visibility::Private,
                result: Term::unknown(GapReason::Other, None),
                target: Some(target.clone()),
                contract,
            },
        );
        self.state_macros(id, own);
        self.hold(id, HeldKind::Methods, members);
        Way::Into
    }

    /// The type whose members an implementation holds, and where its name stands.
    fn target(&self, node: Node<'t>) -> (NamePath, Node<'t>) {
        let mut of = node;
        while of.kind() == "reference_type"
            && let Some(inner) = of.child_by_field_name("type")
        {
            of = inner;
        }
        if of.kind() == "dynamic_type"
            && let Some(inner) = of.child_by_field_name("trait")
        {
            of = inner;
        }
        let nowhere = |written: &str| NamePathBuilder::new(written).build();
        if let Some(path) = Written::of(of, self.source)
            && let Some(last) = path.segments.last()
        {
            let is_parameter = path.segments.len() == 1 && self.parameter(last.name).is_some();
            let target = if is_parameter {
                nowhere(last.name)
            } else {
                self.path_of_type(&path)
            };
            return (target, last.node);
        }
        let written = match of.kind() {
            "primitive_type" => self.source.name(of).unwrap_or("_"),
            "array_type" => "[_]",
            "tuple_type" => "(_)",
            "unit_type" => "()",
            "pointer_type" => "*_",
            _ => "_",
        };
        (nowhere(written), of)
    }

    fn enter_type(&mut self, node: Node<'t>, own: &Own<'t>) {
        self.read_generics(node, false);
        let (kind, held) = match node.kind() {
            "enum_item" => (DeclarationKind::Enum, HeldKind::Other),
            "trait_item" => (DeclarationKind::Trait, HeldKind::Methods),
            _ => (DeclarationKind::Type, HeldKind::Other),
        };
        let visibility = self.visibility_of(node);
        let nothing = Term::unknown(GapReason::Other, None);
        let id = self.declare_named(node, kind, visibility, nothing);
        self.state_macros(id, own);
        // The fields of a structure say for themselves who may use them.
        let members = (kind != DeclarationKind::Type).then_some(visibility);
        self.hold(id, held, members);
        let Some(bounds) = node.child_by_field_name("bounds") else {
            return;
        };
        self.supertraits.insert(bounds.id());
        let supertypes = self.supertypes(bounds);
        if let Some(own) = id.and_then(|id| self.facts.declaration(id)) {
            own.supertypes = supertypes;
        }
    }

    /// States the macros at a type or at a block of it. One whose name no fact can hold counts all the same.
    fn state_macros(&mut self, id: Option<LocalId>, own: &Own<'t>) {
        let scope = self.place();
        let macros = own.macros.iter().map(|one| {
            let name: String = one.path.split_whitespace().collect();
            Attribute {
                name: if is_name(&name) { name } else { "_".to_owned() },
                only_fulfils: one.is_derived && self.lookup.only_fulfils(one.path, scope),
            }
        });
        let macros = macros.collect();
        if let Some(own) = id.and_then(|id| self.facts.declaration(id)) {
            own.attributes = macros;
        }
    }

    fn supertypes(&self, bounds: Node<'t>) -> Vec<Supertype> {
        let mut cursor = bounds.walk();
        bounds
            .named_children(&mut cursor)
            .filter_map(|bound| Written::of(bound, self.source))
            .filter_map(|path| {
                let last = path.segments.last()?;
                Some(Supertype {
                    role: SupertypeRole::Extends,
                    path: self.path_of_type(&path),
                    site: self.source.site(self.source.span(last.node))?,
                })
            })
            .collect()
    }

    /// Enters something that a type, a module or a function holds.
    fn enter_member(&mut self, node: Node<'t>, kind: DeclarationKind) {
        let result = Term::unknown(GapReason::TooManyFacts, None);
        let visibility = self.visibility_of(node);
        let id = self.declare_named(node, kind, visibility, result);
        self.hold(id, HeldKind::Other, None);
    }

    fn enter_function(&mut self, node: Node<'t>, own: &Own<'t>) {
        let is_method = self.is_in_type();
        self.read_generics(node, is_method);
        let kind = if is_method {
            DeclarationKind::Method
        } else {
            DeclarationKind::Function
        };
        let at = self.source.span(node);
        let result = if own.is_macro {
            Term::unknown(GapReason::MacroCall, None)
        } else if node.child_by_field_name("return_type").is_some() {
            Term::unknown(GapReason::TooManyFacts, None)
        } else {
            self.returned(node, unit(at))
        };
        let visibility = self.visibility_of(node);
        let id = self.declare_named(node, kind, visibility, result);
        self.hold(id, HeldKind::Other, None);
        self.open(Reach::Function);
        if let Some(parameters) = node.child_by_field_name("parameters") {
            self.parameters.insert(parameters.id());
        }
    }

    fn enter_variant(&mut self, node: Node<'t>) {
        let visibility = self.inherited();
        let own = self
            .held
            .last()
            .and_then(|held| self.facts.declaration(held.id))
            .map(|own| (own.name.clone(), own.site.span));
        let scope = self.place();
        let result = match own {
            Some((name, at)) => {
                let module = self.lookup.module(scope);
                let path = NamePathBuilder::new(&name);
                let path = path.candidate(NameGround::SameFile, 0, module, &name, &[]);
                let arguments = Vec::new();
                let path = path.build();
                terms::stated(TermKind::Named { path, arguments }, at)
            }
            None => Term::unknown(GapReason::Other, None),
        };
        let id = self.declare_named(node, DeclarationKind::Variant, visibility, result);
        self.hold(id, HeldKind::Other, Some(visibility));
    }

    /// Enters the type of a field that has a position in place of a name.
    fn enter_nameless_field(&mut self, node: Node<'t>, position: usize) {
        let written = self.visibility.take();
        let visibility = written.unwrap_or_else(|| self.inherited());
        let id = self.declare(
            node,
            &New {
                name: &position.to_string(),
                site: node,
                kind: DeclarationKind::Field,
                visibility,
                result: Term::unknown(GapReason::TooManyFacts, None),
                target: None,
                contract: None,
            },
        );
        self.hold(id, HeldKind::Other, None);
    }

    fn import(&mut self, node: Node<'t>) {
        let outline = self.lookup.outline();
        let Some(own) = outline.imported_by.get(&node.id()) else {
            return;
        };
        for at in own.clone() {
            let Some(import) = outline.imports.get(at) else {
                continue;
            };
            let leaf = &import.leaf;
            let leads = self.lookup.find_import(at);
            let under = self.standing.conditions().to_vec();
            let written = leaf.path.as_deref().unwrap_or_default().join("::");
            let path = self.lookup.path(&leads, &written, &under);
            for qualifier in leaf.path.iter().flatten() {
                if is_type_name(qualifier) && leaf.last.is_none_or(|last| last.name != *qualifier) {
                    self.facts.word(qualifier);
                }
            }
            let is_child = self.lookup.is_child(&leads);
            if let Some(last) = leaf.last.filter(|_| !is_child) {
                let target = match self.lookup.member(&leads) {
                    Some((owner, name)) => Target::Member {
                        receiver: terms::class(terms::stated(
                            super::names::of_path(owner, Vec::new()),
                            self.source.span(last.node),
                        )),
                        name: name.to_owned(),
                    },
                    None => Target::Path(path.clone()),
                };
                self.refer(ReferenceRole::Import, last, target);
            }
            if let Some(site) = self.source.site(self.source.span(leaf.node)) {
                self.facts.import(Import {
                    name: leaf.name.map(str::to_owned),
                    exported: import.exported,
                    path,
                    everything: leaf.everything,
                    conditions: under,
                    site,
                });
            }
        }
    }

    fn name_in(&self, node: Node<'t>) -> Option<Segment<'t>> {
        Segment::of(node.child_by_field_name("name")?, self.source)
    }

    /// Declares what a node names; nothing when it has no name that can be told.
    fn declare_named(
        &mut self,
        node: Node<'t>,
        kind: DeclarationKind,
        visibility: Visibility,
        result: Term,
    ) -> Option<LocalId> {
        let name = self.name_in(node).filter(|name| name.name != "_")?;
        self.declare(
            node,
            &New {
                name: name.name,
                site: name.node,
                kind,
                visibility,
                result,
                target: None,
                contract: None,
            },
        )
    }

    fn declare(&mut self, node: Node<'t>, new: &New<'_>) -> Option<LocalId> {
        let site = self.source.site(self.source.span(new.site))?;
        if self.is_quiet {
            return None;
        }
        let container = self
            .held
            .last()
            .filter(|held| held.kind != HeldKind::Module);
        let holder = container.map(|held| held.id);
        let is_promised = holder
            .and_then(|id| self.facts.declaration(id))
            .is_some_and(|holder| holder.kind == DeclarationKind::Trait);
        let module = self.lookup.outline().scopes.get(self.place());
        let id = self.facts.declare(Declaration {
            id: LocalId(0),
            container: holder,
            module: module
                .map(|scope| scope.path.iter().map(|&part| part.to_owned()).collect())
                .unwrap_or_default(),
            name: new.name.to_owned(),
            generics: self.own_generics(node),
            kind: new.kind,
            visibility: new.visibility,
            test: self.standing.is_test(),
            replaceable: is_promised,
            rebound: false,
            on_type: false,
            conditions: self.standing.conditions().to_vec(),
            site,
            extent: self.source.span(node),
            // Taken of the whole tree at the end.
            signature: Digest::of(&[]),
            body: Digest::of(&[]),
            tokens: 0,
            result: new.result.clone(),
            parameters: Vec::new(),
            supertypes: Vec::new(),
            target: new.target.clone(),
            contract: new.contract.clone(),
            attributes: Vec::new(),
        })?;
        self.nodes.push(node.id());
        Some(id)
    }

    /// What follows stands in a declaration, until the present node is left. What could not be
    /// declared holds nothing, and what is in it belongs to the one around it.
    fn hold(&mut self, id: Option<LocalId>, kind: HeldKind, members: Option<Visibility>) {
        if let Some(id) = id {
            self.held.push(Held { id, kind, members });
            self.later(Undo::Held);
        }
    }

    fn is_in_type(&self) -> bool {
        self.held
            .last()
            .is_some_and(|held| held.kind == HeldKind::Methods)
    }

    /// The visibility that a member has by what holds it.
    fn inherited(&self) -> Visibility {
        let own = self.held.last().and_then(|held| held.members);
        own.unwrap_or(Visibility::Private)
    }

    fn visibility_of(&self, node: Node<'t>) -> Visibility {
        let written = node
            .child(0)
            .filter(|child| child.kind() == "visibility_modifier");
        written.map_or_else(|| self.inherited(), |own| visibility(self.source.text(own)))
    }
}

fn unit(at: Span) -> Term {
    terms::builtin("()", at)
}
