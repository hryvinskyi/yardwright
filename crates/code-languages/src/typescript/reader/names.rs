//! Names: what is seen from a place, and where each leads.

use tree_sitter::Node;
use yw_code_model::facts::{
    Candidate, Condition, ModuleRef, NameGround, NamePath, ReferenceRole, Target,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::{Origin, Term};

use super::calls::Way;
use super::flow::Opened;
use super::values::Value;
use super::{Left, Reader, terms};
use crate::parts::limits::{MOST_SEGMENTS, is_name, shortened};
use crate::parts::scopes::Reach;
use crate::typescript::modules::whole;
use crate::typescript::outline::{Binding, BindingId, Imported, Kind, What};
use crate::typescript::written::{DEFAULT, Holds, named_children};

/// Something whose members are names: a module, or a namespace of the file.
#[derive(Debug, Clone)]
pub(super) struct Within {
    pub(super) module: ModuleRef,
    /// The namespace, when it is one of the file.
    pub(super) space: Option<usize>,
    /// Whether a class, a function or an enum has the same name, which has all the members that the
    /// namespace does not give to others.
    pub(super) is_beside: bool,
}

impl Within {
    /// All of another module.
    pub(super) const fn of_module(module: ModuleRef) -> Self {
        Self {
            module,
            space: None,
            is_beside: false,
        }
    }
}

/// A name that leads nowhere.
pub(super) fn nowhere(written: &str) -> NamePath {
    NamePath {
        candidates: Vec::new(),
        written: shortened(written),
    }
}

/// A name of a module; one that leads nowhere when no fact can hold the module.
fn leading(ground: NameGround, module: ModuleRef, name: &str, written: &str) -> NamePath {
    let parts = match &module {
        ModuleRef::Tree(parts)
        | ModuleRef::Root(parts)
        | ModuleRef::Absolute(parts)
        | ModuleRef::Named(parts)
        | ModuleRef::Package { path: parts, .. } => parts,
    };
    let is_held = parts.len() <= MOST_SEGMENTS && parts.iter().all(|part| is_name(part));
    if !is_held || !is_name(name) {
        return nowhere(written);
    }
    NamePath {
        candidates: vec![Candidate {
            module,
            name: name.to_owned(),
            ground,
            rank: 0,
            conditions: Vec::new(),
        }],
        written: shortened(written),
    }
}

/// A name of another module.
pub(super) fn imported_from(module: Option<&ModuleRef>, name: &str, written: &str) -> NamePath {
    module.map_or_else(
        || nowhere(written),
        |module| leading(NameGround::Import, module.clone(), name, written),
    )
}

/// All of another module.
pub(super) fn whole_module(module: Option<&ModuleRef>, written: &str) -> NamePath {
    module.and_then(whole).map_or_else(
        || nowhere(written),
        |(above, name)| leading(NameGround::Import, above, &name, written),
    )
}

/// Where the name of an import leads that stands for all of a module when it is only named.
pub(super) fn path_of_import(own: &Imported<'_>, written: &str) -> NamePath {
    match own.what {
        What::Named(name) => imported_from(own.module.as_ref(), name, written),
        What::Whole | What::Required => whole_module(own.module.as_ref(), written),
    }
}

impl<'t> Reader<'t, '_> {
    /// Opens a block with the names that it declares.
    pub(super) fn see_names(&mut self, node: Node<'t>, reach: Reach) {
        self.scopes.open(reach);
        self.later(node, Opened::Names);
        let own = self.outline.block(node);
        for id in own {
            let Some(binding) = self.outline.binding(*id) else {
                continue;
            };
            if binding.is_value() {
                self.values.entry(binding.name).or_default().push(*id);
            }
            if binding.is_type() {
                self.types.entry(binding.name).or_default().push(*id);
            }
        }
        for id in own {
            let binding = self.outline.binding(*id);
            let given = binding.filter(|own| own.node.kind() == "import_alias");
            let Some((own, target)) =
                given.and_then(|own| Some((own, named_children(own.node).last().copied()?)))
            else {
                continue;
            };
            let path = self.path_of_renamed(self.source.text(target));
            if !path.candidates.is_empty() {
                // A search for the uses of the target finds the file by this name.
                let at = self.source.span(target);
                self.import(Some(own.name), path.clone(), (false, false), at);
            }
            self.renamed.insert(*id, path);
        }
        // A type or a value may be told by names that are declared behind it.
        for id in own {
            let Some(binding) = self.outline.binding(*id) else {
                continue;
            };
            if !matches!(binding.kind, Kind::Variable) {
                continue;
            }
            let known = self.known_early(*id, binding);
            if let Some(known) = &known {
                self.whole.insert(*id, known.clone());
                if binding.annotation.is_some() {
                    self.stated.insert(*id);
                }
            }
            self.scopes.bind(binding.name, known);
        }
    }

    pub(super) fn forget_names(&mut self, node: Node<'t>) {
        for id in self.outline.block(node) {
            let Some(binding) = self.outline.binding(*id) else {
                continue;
            };
            if binding.is_value()
                && let Some(own) = self.values.get_mut(binding.name)
            {
                own.pop();
            }
            if binding.is_type()
                && let Some(own) = self.types.get_mut(binding.name)
            {
                own.pop();
            }
        }
    }

    /// The type of a variable by its declaration alone, which code above it may use already.
    fn known_early(&self, id: BindingId, own: &Binding<'t>) -> Option<Term> {
        if let Some(annotation) = own.annotation {
            let at = self.source.span(annotation);
            let term = self.type_at(annotation);
            return Some(if own.node.kind() == "optional_parameter" {
                terms::or_null(term, terms::null(at), at)
            } else {
                term
            });
        }
        if !own.is_item || own.is_changed {
            return None;
        }
        // What cannot be told yet is told by its declaration.
        let value = own.node.child_by_field_name("value")?;
        let at = self.source.span(value);
        let below = || Some(terms::value_of(self.path(id), at));
        let Some(value) = own.value else {
            return below();
        };
        match own.holds(self.source) {
            Some(Holds::Function) => {
                let result = terms::result_of(self.path(id), at);
                Some(terms::function(result, at, Origin::Declared))
            }
            Some(Holds::Class | Holds::Object) => {
                Some(terms::class(terms::named(self.path(id), Vec::new(), at)))
            }
            None => self.made_early(value, at).or_else(below),
        }
    }

    /// What `new` makes of a class that is named.
    fn made_early(&self, value: Node<'t>, at: Span) -> Option<Term> {
        let made = value.child_by_field_name("constructor")?;
        if value.kind() != "new_expression" || made.kind() != "identifier" {
            return None;
        }
        let class = self.lookup(self.source.text(made), false)?;
        let own = self.outline.binding(class)?;
        if !matches!(own.kind, Kind::Class | Kind::Import(_)) {
            return None;
        }
        let of = self.term_of(class, at)?;
        terms::instance(&of, self.type_arguments(value), at)
    }

    /// The binding that a name stands for here.
    pub(super) fn lookup(&self, name: &str, is_type: bool) -> Option<BindingId> {
        let seen = if is_type { &self.types } else { &self.values };
        let nearest = seen.get(name).and_then(|own| own.last()).copied();
        let space = self.spaces.last().copied().unwrap_or_default();
        let binding = nearest.and_then(|id| self.outline.binding(id));
        if binding.is_some_and(|own| !own.is_item || own.space == space) {
            return nearest;
        }
        // A namespace may be written in several parts, which share what they export.
        let shared = self.outline.held(space, is_type, name).filter(|id| {
            let own = self.outline.binding(*id);
            own.is_some_and(|own| own.is_exported)
        });
        shared.or(nearest)
    }

    pub(super) fn module_of_space(&self, space: usize) -> Option<ModuleRef> {
        let path = self.outline.spaces.get(space)?.path.as_ref()?;
        let own = path.iter().map(|&part| part.to_owned());
        Some(ModuleRef::Tree(
            self.file.module.iter().cloned().chain(own).collect(),
        ))
    }

    pub(super) fn within_space(&self, space: usize, is_beside: bool) -> Option<Within> {
        Some(Within {
            module: self.module_of_space(space)?,
            space: Some(space),
            is_beside,
        })
    }

    /// The namespace that a name of the file stands for, alone or beside something else.
    pub(super) fn within_named(&self, own: &Binding<'t>) -> Option<Within> {
        if let Kind::Namespace(space) = own.kind {
            return self.within_space(space, false);
        }
        self.within_space(own.beside?, true)
    }

    /// Whether a type or a value of this name is one of a module or a namespace, and not of what
    /// shares its name with it.
    pub(super) fn is_within(&self, within: &Within, is_type: bool, name: &str) -> bool {
        let shared = within.space.filter(|_| within.is_beside);
        shared.is_none_or(|space| self.outline.gives(space, is_type, name))
    }

    /// A name of the file itself.
    pub(super) fn own_path(&self, space: usize, name: &str) -> NamePath {
        self.module_of_space(space).map_or_else(
            || nowhere(name),
            |module| leading(NameGround::SameFile, module, name, name),
        )
    }

    /// Where a binding leads. What stands inside a function is found by its name in the file, so it
    /// leads nowhere when another thing has the same name.
    pub(super) fn path(&self, id: BindingId) -> NamePath {
        let Some(own) = self.outline.binding(id) else {
            return nowhere("");
        };
        match &own.kind {
            Kind::Import(import) => path_of_import(import, own.name),
            Kind::Parameter(_) => nowhere(own.name),
            Kind::Hidden => {
                let renamed = self.renamed.get(&id).map(|path| NamePath {
                    written: shortened(own.name),
                    ..path.clone()
                });
                renamed.unwrap_or_else(|| nowhere(own.name))
            }
            Kind::Variable if !own.is_item => nowhere(own.name),
            Kind::Variable
            | Kind::Function
            | Kind::Class
            | Kind::Interface
            | Kind::Alias
            | Kind::Enum
            | Kind::Namespace(_)
            | Kind::Said => {
                if own.is_item || self.outline.is_only(own.name) {
                    self.own_path(own.space, own.name)
                } else {
                    nowhere(own.name)
                }
            }
        }
    }

    /// The same for a name that stands in the text, with a gap when it cannot be told.
    pub(super) fn path_told(&mut self, id: BindingId, at: Span) -> NamePath {
        let own = self.outline.binding(id);
        if own.is_some_and(|own| {
            !own.is_item
                && !matches!(own.kind, Kind::Import(_) | Kind::Hidden)
                && !self.outline.is_only(own.name)
        }) {
            self.gap(GapReason::SeveralTargets, at);
        }
        self.path(id)
    }

    /// The type of the value that a name stands for, unless code gives another one to a name that is
    /// declared elsewhere.
    pub(super) fn term_of(&self, id: BindingId, at: Span) -> Option<Term> {
        let own = self.outline.binding(id).filter(|own| own.is_lasting())?;
        match &own.kind {
            Kind::Variable => Some(self.type_of_variable(id, at)),
            Kind::Function => {
                let result = terms::result_of(self.path(id), at);
                Some(terms::function(result, at, Origin::Declared))
            }
            // What the name stands for may be another class, which its declaration says.
            Kind::Class => Some(terms::value_of(self.path(id), at)),
            Kind::Enum => Some(terms::class(terms::named(self.path(id), Vec::new(), at))),
            Kind::Import(import) => {
                let path = match import.what {
                    What::Named(_) => path_of_import(import, own.name),
                    What::Required => imported_from(import.module.as_ref(), DEFAULT, own.name),
                    What::Whole => return None,
                };
                Some(terms::value_of(path, at))
            }
            Kind::Hidden => {
                let path = Some(self.path(id)).filter(|path| !path.candidates.is_empty());
                path.map(|path| terms::value_of(path, at))
            }
            Kind::Interface
            | Kind::Alias
            | Kind::Namespace(_)
            | Kind::Parameter(_)
            | Kind::Said => None,
        }
    }

    /// Reads a name, unless it stands where something is declared or given a value.
    pub(super) fn identifier(
        &mut self,
        left: &Left<'t>,
        above: Option<&Left<'t>>,
    ) -> Option<Value<'t>> {
        let role = self.roles.remove(&left.node.id());
        let above = above?;
        if is_target(left, above) {
            return None;
        }
        let is_object = left.field == Some("object") && above.node.kind() == "member_expression";
        let name = self.source.text(left.node);
        let role = role.unwrap_or(ReferenceRole::Value);
        Some(self.read_name(name, self.source.span(left.node), role, is_object))
    }

    /// What a name gives where it is read, with a reference unless it is a variable of a function.
    pub(super) fn read_name(
        &mut self,
        name: &'t str,
        at: Span,
        role: ReferenceRole,
        is_object: bool,
    ) -> Value<'t> {
        if let Some(around) = self.enum_with(name) {
            let of = terms::class(terms::named(around, Vec::new(), at));
            let way = Way {
                name,
                place: at,
                at,
                is_optional: false,
                role,
            };
            return self.member_of(Value::of(of, at), way);
        }
        let known = self.lookup(name, false);
        let Some((id, own)) = known.and_then(|id| Some((id, self.outline.binding(id)?))) else {
            self.refer(role, name, Target::Path(nowhere(name)), at);
            return Value {
                // What the platform brings runs none of the code that is read here.
                called: Some(terms::unknown(at)),
                foreign: Some(name),
                ..Value::unknown(at)
            };
        };
        if !own.is_lasting() {
            self.gap(GapReason::SeveralTargets, at);
            self.refer(role, name, Target::Path(nowhere(name)), at);
            return Value {
                called: Some(terms::unknown(at)),
                ..Value::unknown(at)
            };
        }
        let term = self.term_of(id, at).unwrap_or_else(|| terms::unknown(at));
        let mut value = Value::of(term, at);
        match &own.kind {
            Kind::Variable => {
                value.place = Some(name);
                if !own.is_item {
                    self.tell(name, at, &value.term);
                    value.called = self.called.get(&id).cloned();
                    value.is_local = true;
                    return value;
                }
                let path = self.path(id);
                value.is_called_by(&path);
                self.refer(role, name, Target::Path(path), at);
            }
            Kind::Function | Kind::Class | Kind::Enum => {
                let path = self.path_told(id, at);
                value.is_called_by(&path);
                value.within = self.within_named(own);
                self.refer(role, name, Target::Path(path), at);
            }
            Kind::Namespace(_) => {
                value.within = self.within_named(own);
                self.refer(role, name, Target::Path(self.path(id)), at);
            }
            Kind::Import(import) => {
                let default = imported_from(import.module.as_ref(), DEFAULT, name);
                let path = match import.what {
                    What::Required if !is_object => default.clone(),
                    What::Named(_) | What::Whole | What::Required => path_of_import(import, name),
                };
                let result = match import.what {
                    What::Named(_) => path.clone(),
                    What::Whole | What::Required => default,
                };
                value.called = Some(terms::result_of(result, at));
                value.takes_types = true;
                if !matches!(import.what, What::Named(_)) {
                    value.within = import.module.clone().map(Within::of_module);
                }
                self.refer(role, name, Target::Path(path), at);
            }
            Kind::Hidden if self.renamed.contains_key(&id) => {
                let path = self.path(id);
                value.called = Some(terms::result_of(path.clone(), at));
                value.takes_types = true;
                self.refer(role, name, Target::Path(path), at);
            }
            Kind::Interface | Kind::Alias | Kind::Parameter(_) | Kind::Said | Kind::Hidden => {
                value.called = Some(terms::unknown(at));
            }
        }
        value
    }

    /// The enum around this place whose member a name is that stands there alone.
    fn enum_with(&self, name: &str) -> Option<NamePath> {
        let own = self.classes.last()?;
        let variants = self.variants.get(&own.id?)?;
        // A function in there may have a variable of that name.
        let nearest = self.lookup(name, false);
        let nearest = nearest.and_then(|id| self.outline.binding(id));
        let is_nearer = nearest.is_some_and(|nearest| nearest.depth > variants.depth);
        let is_meant = variants.names.contains(name) && !is_nearer;
        own.path.clone().filter(|_| is_meant)
    }

    /// Something that a module or a namespace holds.
    pub(super) fn read_from(
        &mut self,
        of: &Within,
        name: &'t str,
        (at, place): (Span, Span),
        role: ReferenceRole,
        condition: Option<&str>,
    ) -> Value<'t> {
        let (mut path, mut value) = if let Some(space) = of.space {
            let known = self.outline.held(space, false, name);
            let known = known.and_then(|id| Some((id, self.outline.binding(id)?)));
            let Some((id, own)) = known else {
                // One that is written as `A.B` is declared by no name of its own.
                let inner = self.outline.space_of_name(space, name);
                let path = inner.map_or_else(|| nowhere(name), |_| self.own_path(space, name));
                self.refer(role, name, Target::Path(path), place);
                return Value {
                    within: inner.and_then(|inner| self.within_space(inner, false)),
                    ..Value::unknown(at)
                };
            };
            let term = match own.kind {
                Kind::Variable => self.whole.get(&id).cloned(),
                Kind::Function
                | Kind::Class
                | Kind::Interface
                | Kind::Alias
                | Kind::Enum
                | Kind::Namespace(_)
                | Kind::Import(_)
                | Kind::Parameter(_)
                | Kind::Said
                | Kind::Hidden => self.term_of(id, at),
            };
            let term = term.unwrap_or_else(|| terms::unknown(at));
            let mut value = Value::of(term, at);
            value.within = self.within_named(own);
            let path = self.path(id);
            value.is_called_by(&path);
            (path, value)
        } else {
            let path = imported_from(Some(&of.module), name, name);
            let value = Value {
                called: Some(terms::result_of(path.clone(), at)),
                takes_types: true,
                ..Value::of(terms::value_of(path.clone(), at), at)
            };
            (path, value)
        };
        value.at = at;
        under(&mut path, condition);
        self.refer(role, name, Target::Path(path), place);
        value
    }
}

/// Puts a condition before every place that a name may lead to.
pub(super) fn under(path: &mut NamePath, condition: Option<&str>) {
    for (own, condition) in path
        .candidates
        .iter_mut()
        .filter_map(|own| Some((own, condition?)))
    {
        own.conditions.push(Condition::of(condition));
    }
}

/// Whether a name stands where it is declared or given a value, and not where it is read.
fn is_target(left: &Left<'_>, above: &Left<'_>) -> bool {
    match above.node.kind() {
        "array_pattern" | "rest_pattern" | "enum_declaration" | "index_signature" => true,
        "pair_pattern" => left.field == Some("value"),
        "assignment_pattern"
        | "object_assignment_pattern"
        | "assignment_expression"
        | "for_in_statement" => left.field == Some("left"),
        "catch_clause" => left.field == Some("parameter"),
        "required_parameter" | "optional_parameter" => left.field == Some("pattern"),
        "class_declaration"
        | "abstract_class_declaration"
        | "class"
        | "function_declaration"
        | "generator_function_declaration"
        | "function_signature"
        | "function_expression"
        | "generator_function"
        | "variable_declarator"
        | "internal_module"
        | "module" => left.field == Some("name"),
        _ => false,
    }
}
