//! Where the names of a piece of code lead, by what its file says of them.
//!
//! An import decides what a name means that stands far from it, so that code can mean something else
//! while its text is as it was. The places in the text do not count here, and neither does the order of
//! the names. Of a file that moved the names of what moved with it count as they were.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::Hash;
use std::sync::Arc;

use yw_code_model::facts::{
    Candidate, Condition, FileFacts, FileModule, LocalId, ModuleRef, NameGround, NamePath,
    Reference, ReferenceRole, Target,
};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;
use yw_code_model::reader::{DeclarationRow, FileRow, GraphReader, SourceFile};
use yw_code_model::terms::{Call, Callee, Term, TermKind};

use crate::error::EngineError;
use crate::evaluation::Evaluation;

/// What the files of one state say of their names.
#[derive(Default)]
pub(super) struct Texts {
    files: BTreeMap<RelativePath, Text>,
}

struct Text {
    facts: Arc<FileFacts>,
    /// The positions of the references by the declaration that they stand in.
    uses: HashMap<Option<LocalId>, Vec<usize>>,
}

/// Where the names of one piece of code lead.
pub(super) struct Names<'f> {
    pub file: &'f Arc<SourceFile>,
    /// The module inside the file that the code stands in; none for code outside every definition.
    pub inside: Option<&'f [String]>,
    own: Own<'f>,
    all: Vec<Named<'f>>,
}

/// The module that a piece of code stands in.
struct Own<'f> {
    is_namespace: bool,
    path: Vec<&'f str>,
}

/// A name with the paths that say what it means.
pub(super) struct Named<'f> {
    name: &'f str,
    /// What the name is used for. A type that a definition states is no use.
    pub reference: Option<&'f Reference>,
    form: Form<'f>,
    pub site: Site,
    pub paths: Vec<Path<'f>>,
}

/// A path with what it is there for.
#[derive(Clone, Copy)]
pub(super) struct Path<'f> {
    pub path: &'f NamePath,
    pub purpose: Purpose,
}

/// What a path in a piece of code is there for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Purpose {
    /// To be what the use is of.
    Use,
    Type,
    Value,
    /// To be called for what that gives.
    Result,
}

/// What a name is of, apart from where the paths in it lead.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Form<'f> {
    Path,
    /// A member, with the parts of the type that it is taken of, each before those that it is made of.
    Member(Vec<Part<'f>>),
    Dynamic,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Part<'f> {
    kind: std::mem::Discriminant<TermKind>,
    says: Says<'f>,
    parts: usize,
}

/// What a type says itself, apart from the types that it is made of.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Says<'f> {
    Nothing,
    Name(&'f str),
    Reason(&'f GapReason),
    Place(u32),
}

/// One fact about a name. Code means what it did when it has the same ones.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Fact<'f> {
    name: &'f str,
    role: Option<ReferenceRole>,
    says: Said<'f>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Said<'f> {
    Is(Form<'f>),
    LeadsTo(Module<'f>, &'f str, &'f [Condition]),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Module<'f> {
    There(&'f ModuleRef),
    /// So many modules up from the own one, and then this way down.
    Beside(usize, &'f [String]),
}

impl Texts {
    pub fn of<'r, R: GraphReader + ?Sized>(
        state: &Evaluation<'_, R>,
        rows: impl Iterator<Item = &'r FileRow>,
    ) -> Result<Self, EngineError> {
        let mut texts = Self::default();
        for row in rows {
            let Some(facts) = state.lookups.facts(&row.file)? else {
                continue;
            };
            let mut uses: HashMap<Option<LocalId>, Vec<usize>> = HashMap::new();
            for (position, one) in facts.references.iter().enumerate() {
                uses.entry(one.source).or_default().push(position);
            }
            let text = Text { facts, uses };
            texts.files.insert(row.file.path.clone(), text);
        }
        Ok(texts)
    }

    /// The names of the types that a definition states.
    pub fn stated<'f>(&'f self, row: &'f DeclarationRow) -> Names<'f> {
        let own = &row.declaration;
        let mut all = Vec::new();
        let of_a_type = |path| Path {
            path,
            purpose: Purpose::Type,
        };
        let terms = own.parameters.iter().map(|one| &one.term);
        for term in std::iter::once(&own.result).chain(terms) {
            paths_of(term, &mut all);
        }
        all.extend(own.supertypes.iter().map(|one| of_a_type(&one.path)));
        all.extend(own.target.iter().chain(&own.contract).map(of_a_type));
        let named = |path: Path<'f>| Named {
            name: &path.path.written,
            reference: None,
            form: Form::Path,
            site: own.site,
            paths: vec![path],
        };
        Names {
            file: &row.file,
            inside: Some(&own.module),
            own: Own::of(&row.file.module, &own.module),
            all: all.into_iter().map(named).collect(),
        }
    }

    /// The names that a definition uses, but for those that the definitions in it use.
    pub fn used<'f>(&'f self, row: &'f DeclarationRow) -> Names<'f> {
        Names {
            file: &row.file,
            inside: Some(&row.declaration.module),
            own: Own::of(&row.file.module, &row.declaration.module),
            all: self.standing_in(&row.file.path, Some(row.declaration.id)),
        }
    }

    /// The names that a file uses outside every definition.
    pub fn outside<'f>(&'f self, row: &'f FileRow) -> Names<'f> {
        Names {
            file: &row.file,
            inside: None,
            own: Own::of(&row.file.module, &[]),
            all: self.standing_in(&row.file.path, None),
        }
    }

    fn standing_in<'f>(&'f self, file: &RelativePath, source: Option<LocalId>) -> Vec<Named<'f>> {
        let Some(text) = self.files.get(file) else {
            return Vec::new();
        };
        let positions = text.uses.get(&source).into_iter().flatten();
        let used = positions.filter_map(|position| text.facts.references.get(*position));
        // An import is no use by itself.
        let used = used.filter(|one| one.role != ReferenceRole::Import);
        used.map(named_by).collect()
    }
}

impl<'f> Own<'f> {
    fn of(file: &'f FileModule, inside: &'f [String]) -> Self {
        let (is_namespace, path) = match file {
            FileModule::Tree(path) => (false, path),
            FileModule::Named(path) => (true, path),
        };
        Self {
            is_namespace,
            path: path.iter().chain(inside).map(String::as_str).collect(),
        }
    }

    /// The way from here to a module that is counted as this one is; none to any other.
    fn way_to(&self, module: &'f ModuleRef) -> Option<Module<'f>> {
        let path = match module {
            ModuleRef::Tree(path) if !self.is_namespace => path,
            ModuleRef::Named(path) if self.is_namespace => path,
            ModuleRef::Tree(_)
            | ModuleRef::Named(_)
            | ModuleRef::Root(_)
            | ModuleRef::Absolute(_)
            | ModuleRef::Package { .. } => return None,
        };
        let shared = self.path.iter().zip(path);
        let shared = shared.take_while(|(one, other)| **one == *other).count();
        let down = path.get(shared..).unwrap_or_default();
        Some(Module::Beside(self.path.len() - shared, down))
    }
}

impl<'f> Names<'f> {
    /// The names that lead elsewhere in the other state, or have another form there.
    pub fn others(&self, new: &Self) -> BTreeSet<&'f str> {
        let ambient: BTreeSet<&str> = self
            .ambient()
            .intersection(&new.ambient())
            .copied()
            .collect();
        let (old_facts, new_facts) = (self.facts(&ambient), new.facts(&ambient));
        let (old_facts, new_facts) = without_common(old_facts, new_facts);
        let old_facts = old_facts.into_iter().map(|one| one.beside(&self.own));
        let new_facts = new_facts.into_iter().map(|one| one.beside(&new.own));
        let (old_facts, new_facts) = (old_facts.collect(), new_facts.collect());
        let (old_facts, new_facts) = without_common(old_facts, new_facts);
        names_of(&old_facts, &new_facts)
    }

    /// Each place at which the code has a name, in the order of the text.
    pub fn places<'n>(&'n self, name: &'n str) -> impl Iterator<Item = &'n Named<'f>> {
        self.all.iter().filter(move |one| one.name == name)
    }

    /// The names that the language itself brings into the file.
    fn ambient(&self) -> BTreeSet<&'f str> {
        let paths = self.all.iter().flat_map(|one| &one.paths);
        let paths = paths.map(|one| one.path);
        let brought = paths.filter(|path| {
            let mut candidates = path.candidates.iter();
            candidates.any(|one| one.ground == NameGround::Ambient)
        });
        brought.map(|path| path.written.as_str()).collect()
    }

    fn facts(&self, ambient: &BTreeSet<&str>) -> Vec<Fact<'f>> {
        let mut facts = Vec::new();
        for one in &self.all {
            let mut state = |says| {
                facts.push(Fact {
                    name: one.name,
                    role: one.role(),
                    says,
                });
            };
            state(Said::Is(one.form.clone()));
            for path in one.paths.iter().map(|one| one.path) {
                // Any module that is taken in as a whole may have a name of the language too, and few do.
                let is_ambient = ambient.contains(path.written.as_str());
                let is_meant =
                    |candidate: &&Candidate| !is_ambient || candidate.ground != NameGround::Glob;
                for candidate in path.candidates.iter().filter(is_meant) {
                    let module = Module::There(&candidate.module);
                    let conditions = candidate.conditions.as_slice();
                    state(Said::LeadsTo(module, &candidate.name, conditions));
                }
            }
        }
        facts
    }
}

impl Named<'_> {
    fn role(&self) -> Option<ReferenceRole> {
        self.reference.map(|one| one.role)
    }

    /// Whether another place differs from this one by nothing but its paths.
    pub fn is_like(&self, other: &Named<'_>) -> bool {
        self.role() == other.role()
            && self.form == other.form
            && self.paths.len() == other.paths.len()
    }
}

impl<'f> Fact<'f> {
    /// The same with the way from the own module to the one that the name leads to.
    fn beside(self, own: &Own<'f>) -> Self {
        let says = match self.says {
            Said::LeadsTo(Module::There(module), name, conditions) => {
                let way = own.way_to(module).unwrap_or(Module::There(module));
                Said::LeadsTo(way, name, conditions)
            }
            Said::LeadsTo(Module::Beside(..), ..) | Said::Is(_) => self.says,
        };
        Self { says, ..self }
    }
}

/// How the detail of a change names what leads elsewhere; none for no name.
pub(super) fn detail(names: &BTreeSet<&str>) -> Option<String> {
    let first = names.first()?;
    Some(match names.len() {
        1 => format!("{first} leads elsewhere now"),
        all => format!("{first} and {} more lead elsewhere now", all - 1),
    })
}

fn named_by(reference: &Reference) -> Named<'_> {
    let mut paths = Vec::new();
    let form = match &reference.target {
        Target::Path(path) => {
            paths.push(Path {
                path,
                purpose: Purpose::Use,
            });
            Form::Path
        }
        Target::Member { receiver, name: _ } => {
            paths_of(receiver, &mut paths);
            Form::Member(parts_of(receiver))
        }
        Target::Dynamic => Form::Dynamic,
    };
    Named {
        name: &reference.name,
        reference: Some(reference),
        form,
        site: reference.site,
        paths,
    }
}

/// The paths of a file that stand in a type.
fn paths_of<'f>(term: &'f Term, paths: &mut Vec<Path<'f>>) {
    let mut waiting = vec![term];
    while let Some(term) = waiting.pop() {
        match &term.kind {
            TermKind::Named { path, .. } => paths.push(Path {
                path,
                purpose: Purpose::Type,
            }),
            TermKind::ValueOf(path) => paths.push(Path {
                path,
                purpose: Purpose::Value,
            }),
            TermKind::ResultOf(Call {
                callee: Callee::Path(path),
                ..
            }) => paths.push(Path {
                path,
                purpose: Purpose::Result,
            }),
            TermKind::Parameter { bounds, .. } => paths.extend(bounds.iter().map(|path| Path {
                path,
                purpose: Purpose::Type,
            })),
            TermKind::ResultOf(Call {
                callee: Callee::Member { .. },
                ..
            })
            | TermKind::Unknown(_)
            | TermKind::Null
            | TermKind::Builtin(_)
            | TermKind::This
            | TermKind::Parent
            | TermKind::Class(_)
            | TermKind::Function { .. }
            | TermKind::Member { .. }
            | TermKind::Element(_)
            | TermKind::Place { .. }
            | TermKind::Awaited(_)
            | TermKind::Union(_)
            | TermKind::Without { .. }
            | TermKind::Only { .. }
            | TermKind::AsContract { .. } => {}
        }
        waiting.extend(term.parts());
    }
}

fn parts_of(term: &Term) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut waiting = vec![term];
    while let Some(term) = waiting.pop() {
        let says = match &term.kind {
            TermKind::Unknown(reason) => Says::Reason(reason),
            TermKind::Builtin(name)
            | TermKind::Parameter { name, .. }
            | TermKind::Member { name, .. }
            | TermKind::ResultOf(Call {
                callee: Callee::Member { name, .. },
                ..
            }) => Says::Name(name),
            TermKind::Named { path, .. }
            | TermKind::ValueOf(path)
            | TermKind::ResultOf(Call {
                callee: Callee::Path(path),
                ..
            }) => Says::Name(&path.written),
            TermKind::Place { at, .. } => Says::Place(*at),
            TermKind::Null
            | TermKind::This
            | TermKind::Parent
            | TermKind::Class(_)
            | TermKind::Function { .. }
            | TermKind::Element(_)
            | TermKind::Awaited(_)
            | TermKind::Union(_)
            | TermKind::Without { .. }
            | TermKind::Only { .. }
            | TermKind::AsContract { .. } => Says::Nothing,
        };
        let below = term.parts();
        parts.push(Part {
            kind: std::mem::discriminant(&term.kind),
            says,
            parts: below.len(),
        });
        waiting.extend(below);
    }
    parts
}

/// What only one of two lists has, where a thing that stands in both several times counts each time.
fn without_common<T: Clone + Eq + Hash>(old: Vec<T>, new: Vec<T>) -> (Vec<T>, Vec<T>) {
    let mut left: HashMap<T, usize> = HashMap::new();
    for one in &old {
        *left.entry(one.clone()).or_default() += 1;
    }
    let mut take = |one: &T| match left.get_mut(one) {
        Some(count) if *count > 0 => {
            *count -= 1;
            true
        }
        Some(_) | None => false,
    };
    let new = new.into_iter().filter(|one| !take(one)).collect();
    let old = old.into_iter().filter(|one| take(one)).collect();
    (old, new)
}

fn names_of<'f>(old: &[Fact<'f>], new: &[Fact<'f>]) -> BTreeSet<&'f str> {
    old.iter().chain(new).map(|one| one.name).collect()
}
