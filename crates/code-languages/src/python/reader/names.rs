//! Where the names of a file lead.

use yw_code_model::facts::{
    Condition, Local, LocalId, ModuleRef, NameGround, NamePath, Reference, ReferenceRole, Target,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::place::Span;
use yw_code_model::terms::Term;

use super::super::outline::{Block, Bound, Imported, Kind};
use super::super::terms;
use super::super::written::is_builtin;
use super::Reader;
use super::values::Value;
use crate::parts::limits::{MOST_CANDIDATES, is_name};
use crate::parts::paths::NamePathBuilder;

/// What a name stands for where it is read.
pub(super) enum Meaning {
    /// A variable of the block at this place among the blocks.
    Variable(usize),
    /// A name of the class whose body this is.
    Member,
    /// A name that the language brings.
    Builtin,
    /// A name that is told by where it leads.
    Path {
        path: NamePath,
        /// The module that it is, when the text says that it is one.
        module: Option<ModuleRef>,
    },
    /// A name that several functions of the file have.
    Several(NamePath),
}

/// A name that no place is known for.
pub(super) fn nowhere(written: &str) -> NamePath {
    NamePathBuilder::new(written).build()
}

/// Adds the places that imports take a name from, and tells the module that it is.
fn imported(
    mut builder: NamePathBuilder,
    imports: &[Imported<'_>],
    rank: u8,
) -> (NamePathBuilder, Option<ModuleRef>) {
    let mut module = None;
    for import in imports {
        if let Some(from) = &import.from {
            builder = builder.candidate(NameGround::Import, rank, from.clone(), import.name, &[]);
            module = module.or_else(|| import.module.clone());
        }
    }
    (builder, module)
}

impl<'t> Reader<'t, '_> {
    fn block(&self, position: usize) -> Option<&Block<'t>> {
        self.outline.block(*self.blocks.get(position)?)
    }

    /// Whether a function or a lambda, which runs at another time, stands behind this place among
    /// the blocks.
    fn is_called_later(&self, position: usize) -> bool {
        (position + 1..self.blocks.len()).any(|at| {
            self.block(at)
                .is_some_and(|block| matches!(block.kind, Kind::Function | Kind::Lambda))
        })
    }

    /// The block that binds a name where it is read, by its place among the blocks, and what it
    /// does with the name.
    pub(super) fn binding(&self, name: &str) -> Option<(usize, &Bound<'t>)> {
        self.binding_below(name, self.blocks.len())
    }

    /// The same among so many of the blocks, the outer ones first.
    fn binding_below(&self, name: &str, blocks: usize) -> Option<(usize, &Bound<'t>)> {
        let innermost = self.blocks.len().saturating_sub(1);
        for position in (1..blocks).rev() {
            let Some(block) = self.block(position) else {
                continue;
            };
            if block.kind == Kind::Class && position != innermost {
                continue;
            }
            if block.globals.contains(name) {
                break;
            }
            if block.nonlocals.contains(name) {
                continue;
            }
            if let Some(own) = block.bindings.get(name) {
                return Some((position, own));
            }
        }
        self.block(0)?.bindings.get(name).map(|own| (0, own))
    }

    /// What a name stands for where it is read, at an offset of the text.
    pub(super) fn meaning(&self, name: &str, at: usize) -> Meaning {
        self.meaning_of(name, self.binding(name), at)
    }

    /// The same where a type is named. What the body of a class only gives a value, as a field that
    /// has the name of its type, is no type, so the name means what it means around the class.
    pub(super) fn meaning_as_type(&self, name: &str, at: usize) -> Meaning {
        let binding = self.binding(name);
        let is_type = binding.is_none_or(|(_, own)| own.may_be_type());
        match self.meaning_of(name, binding, at) {
            Meaning::Member if !is_type => {
                let around = self.blocks.len().saturating_sub(1);
                self.meaning_of(name, self.binding_below(name, around), at)
            }
            meaning @ (Meaning::Member
            | Meaning::Variable(_)
            | Meaning::Builtin
            | Meaning::Path { .. }
            | Meaning::Several(_)) => meaning,
        }
    }

    fn meaning_of(&self, name: &str, binding: Option<(usize, &Bound<'t>)>, at: usize) -> Meaning {
        match binding {
            Some((position @ 1.., own)) => match self.block(position) {
                Some(block) if block.kind == Kind::Class => Meaning::Member,
                _ => self.local_meaning(name, position, own),
            },
            _ => self.module_meaning(name, at),
        }
    }

    /// Whether a name is that of a function, a class or something imported that is given a value
    /// too.
    pub(super) fn is_given_anew(&self, name: &str) -> bool {
        self.binding(name).is_some_and(|(_, own)| own.is_replaced())
    }

    /// What a name stands for that a function binds.
    fn local_meaning(&self, name: &str, position: usize, own: &Bound<'t>) -> Meaning {
        // What is imported and given a value too has no declaration that could be told of it.
        if own.is_replaced() && !own.imports.is_empty() {
            return Meaning::Path {
                path: nowhere(name),
                module: None,
            };
        }
        if own.values == 0 && !own.is_defined {
            let builder = NamePathBuilder::new(name);
            let (builder, module) = imported(builder, &own.imports, 0);
            return Meaning::Path {
                path: builder.build(),
                module,
            };
        }
        let is_declared = own.imports.is_empty() && (own.is_defined || own.values == 0);
        if !is_declared {
            return Meaning::Variable(position);
        }
        if !self.outline.is_only(name) {
            return Meaning::Several(nowhere(name));
        }
        Meaning::Path {
            path: self.same_file(name),
            module: None,
        }
    }

    fn same_file(&self, name: &str) -> NamePath {
        let module = ModuleRef::Tree(self.file.module.clone());
        NamePathBuilder::new(name)
            .candidate(NameGround::SameFile, 0, module, name, &[])
            .build()
    }

    /// What a name of the module stands for: what star imports bring behind its last binding, and
    /// else that binding.
    fn module_meaning(&self, name: &str, at: usize) -> Meaning {
        let own = self.block(0).and_then(|root| root.bindings.get(name));
        if own.is_none() && is_builtin(name) {
            return Meaning::Builtin;
        }
        // Behind a binding that runs only sometimes, a star before it may still give the name.
        let after = own.and_then(|own| own.surely_bound(at));
        let is_later = self.is_called_later(0);
        let globs = &self.outline.globs;
        // What the module runs as it is read sees only the stars above it.
        let seen = if is_later {
            globs.len()
        } else {
            globs.partition_point(|glob| glob.at < at)
        };
        let globs = globs.get(..seen).unwrap_or_default().iter().rev();
        let globs = globs.take_while(|glob| after.is_none_or(|after| glob.at > after));
        let mut builder = NamePathBuilder::new(name);
        // What comes later stands first, and one that runs only sometimes stands beside what is next.
        let mut rank = 0_u8;
        let mut own_rank = None;
        for glob in globs.take(MOST_CANDIDATES + 1) {
            if own.is_some_and(|own| own.last > glob.at) {
                own_rank = own_rank.or(Some(rank));
            }
            let module = glob.module.clone();
            let under = glob.under.iter().filter(|under| !under.is_around(at));
            let under: Vec<Condition> = under.map(|under| under.condition.clone()).collect();
            builder = builder.candidate(NameGround::Glob, rank, module, name, &under);
            if under.is_empty() {
                rank = rank.saturating_add(1);
            }
        }
        let rank = own_rank.unwrap_or(rank);
        let mut module = None;
        if let Some(own) = own {
            if own.is_replaced() && !own.imports.is_empty() {
                return Meaning::Path {
                    path: nowhere(name),
                    module: None,
                };
            }
            (builder, module) = imported(builder, &own.imports, rank);
            if own.is_defined || own.values > 0 {
                let here = ModuleRef::Tree(self.file.module.clone());
                builder = builder.candidate(NameGround::SameFile, rank, here, name, &[]);
            }
        }
        Meaning::Path {
            path: builder.build(),
            module,
        }
    }

    /// Whether a name stands for a variable of the module and for nothing that is called by itself.
    pub(super) fn is_module_variable(&self, name: &str, at: usize) -> bool {
        let own = self.binding(name).filter(|(block, _)| *block == 0);
        own.is_some_and(|(_, own)| {
            let is_value = own.values > 0 && !own.is_defined && own.imports.is_empty();
            is_value && matches!(self.meaning(name, at), Meaning::Path { .. })
        })
    }

    /// A name that is read: the reference to it, or the variable of that name.
    pub(super) fn read_name(
        &mut self,
        name: &'t str,
        at: Span,
        offset: usize,
        role: ReferenceRole,
    ) -> Value {
        match self.meaning(name, offset) {
            Meaning::Variable(owner) => {
                let term = self.variable(name, owner, at);
                self.local(name, at, term.clone());
                Value {
                    is_annotated: self.is_annotated(name, owner),
                    ..Value::of(term)
                }
            }
            Meaning::Member => {
                self.facts.word(name);
                Value::unknown(at)
            }
            Meaning::Builtin => Value::unknown(at),
            Meaning::Path { path, module } => {
                self.refer(role, name, Target::Path(path.clone()), at);
                Value {
                    called: Some(terms::result_of(path.clone(), at)),
                    module,
                    ..Value::of(terms::value_of(path, at))
                }
            }
            Meaning::Several(path) => {
                self.gap(GapReason::SeveralTargets, at);
                self.refer(role, name, Target::Path(path), at);
                Value {
                    called: Some(terms::unknown(at)),
                    ..Value::unknown(at)
                }
            }
        }
    }

    /// What a variable of a function holds where it is read.
    fn variable(&self, name: &str, owner: usize, at: Span) -> Term {
        let block = self.block(owner);
        // What a function inside gives the name, and what the name is given behind the making of a
        // function that reads it, is not in the order of the text.
        let is_doubted = block.is_none_or(|block| {
            block.shared.contains(name) || self.is_called_later(owner) && block.writes(name) > 1
        });
        if is_doubted {
            return terms::unknown(at);
        }
        let term = self.scopes.get(name).cloned();
        term.unwrap_or_else(|| terms::unknown(at))
    }

    /// Whether the only value of a variable is one whose type an annotation states.
    fn is_annotated(&self, name: &'t str, owner: usize) -> bool {
        let Some(block) = self.blocks.get(owner) else {
            return false;
        };
        self.annotated.contains(&(*block, name))
            && self.block(owner).is_some_and(|own| own.values(name) == 1)
    }

    /// States what a variable of a function is at a place.
    pub(super) fn local(&mut self, name: &str, at: Span, term: Term) {
        if let Some(site) = self.source.site(at).filter(|_| is_name(name)) {
            self.facts.local(Local {
                name: name.to_owned(),
                site,
                term,
            });
        }
    }

    pub(super) fn refer(&mut self, role: ReferenceRole, name: &str, target: Target, at: Span) {
        let Some(site) = self.source.site(at).filter(|_| is_name(name)) else {
            return;
        };
        let conditions = self.conditions_behind_star(usize::try_from(at.start).unwrap_or(0));
        self.facts.refer(Reference {
            id: LocalId(0),
            source: self.holder(),
            name: name.to_owned(),
            role,
            target,
            conditions,
            site,
        });
    }

    /// Under what a place of the module stands, where a star import before it may have given its
    /// names. Without one nothing else could give them.
    pub(super) fn conditions_behind_star(&self, at: usize) -> Vec<Condition> {
        let first = self.outline.globs.first();
        if first.is_some_and(|glob| glob.at < at) {
            self.standing.conditions()
        } else {
            Vec::new()
        }
    }

    /// The module of the library and the name in it that an expression stands for, when an import
    /// of the module says so.
    pub(super) fn library(&self, node: tree_sitter::Node<'_>) -> Option<(String, &'t str)> {
        let root = self.block(0)?;
        let bound = |name: &str| root.bindings.get(name).and_then(|own| own.imports.first());
        match node.kind() {
            "identifier" => {
                let import = bound(self.source.text(node))?;
                let Some(ModuleRef::Absolute(module)) = &import.from else {
                    return None;
                };
                Some((module.join("."), import.name))
            }
            "attribute" => {
                let object = node.child_by_field_name("object")?;
                let attribute = node.child_by_field_name("attribute")?;
                let import = bound(self.source.text(object))?;
                let Some(ModuleRef::Absolute(module)) = &import.module else {
                    return None;
                };
                Some((module.join("."), self.source.text(attribute)))
            }
            _ => None,
        }
    }
}
