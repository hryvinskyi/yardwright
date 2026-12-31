//! Whether facts hold together. Facts that were kept or sent are not trusted before they were
//! checked.

use std::collections::BTreeSet;

use thiserror::Error;

use super::{
    Candidate, Condition, Declaration, DeclarationKind, FileFacts, FileModule, Import, LocalId,
    ModuleRef, NamePath, Reference, Target,
};
use crate::gaps::GapReason;
use crate::names::Language;
use crate::place::{Place, Site, Span};
use crate::terms::{Call, Callee, Term, TermKind};

/// The most facts of one file: declarations, imports, references, locals and child modules.
pub const MOST_FACTS: usize = 60_000;

/// The longest name, in bytes.
pub const MOST_NAME_BYTES: usize = 256;

/// The longest text that is no name, in bytes: a name as written with its qualifiers, a condition, a
/// detail of a gap.
pub const MOST_TEXT_BYTES: usize = 1024;

/// The first thing that was found not to hold in the facts of a file.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FactsError {
    /// There are more facts than are kept of one file.
    #[error("a file has at most {MOST_FACTS} facts and this one has {0}")]
    TooMany(usize),
    /// The id of a declaration is not its position.
    #[error("the declaration at position {0} has the id of another")]
    DeclarationId(usize),
    /// The id of a reference is not its position.
    #[error("the reference at position {0} has the id of another")]
    ReferenceId(usize),
    /// What holds a declaration does not stand before it, or can hold nothing.
    #[error("the declaration at position {0} is held by nothing that could hold it")]
    Container(usize),
    /// An implementation has no type, or something else has one.
    #[error("the declaration at position {0} is an implementation without a type, or is none")]
    Implementation(usize),
    /// The name of a declaration stands outside it.
    #[error("the name of the declaration at position {0} stands outside it")]
    Extent(usize),
    /// A reference stands in a declaration that is not there.
    #[error("the reference at position {0} stands in a declaration that is not there")]
    Source(usize),
    /// The text has no such bytes.
    #[error("the text has no bytes from {} to {}", .0.start, .0.end)]
    Span(Span),
    /// A place is not where its bytes start.
    #[error("line {}, column {} is not where its bytes start", .0.line, .0.column)]
    Place(Place),
    /// A term has too many parts or lies too deep.
    #[error("a type has more parts than a type may have")]
    Term,
    /// A name is empty or longer than [`MOST_NAME_BYTES`].
    #[error("a name is empty or longer than {MOST_NAME_BYTES} bytes")]
    Name,
    /// A text is longer than [`MOST_TEXT_BYTES`].
    #[error("a text is longer than {MOST_TEXT_BYTES} bytes")]
    Text,
    /// A gap names a file or a repository, which the facts of a file cannot know.
    #[error("a gap in the facts of a file names a file or a repository")]
    Elsewhere,
    /// A word is listed twice.
    #[error("the word at position {0} is listed twice")]
    Word(usize),
    /// A file that was not read as code has words, and nothing says which text they are of, so they would
    /// be told to others.
    #[error("the words of a file that was not read as code stand without the digest of its text")]
    WordsOfText,
}

type Checked = Result<(), FactsError>;

impl FileFacts {
    /// Checks that the facts hold together: ids and what they refer to, the bytes and the places they
    /// name, the size of the terms, the length of the names, the number of all, and that nothing is
    /// said of another file.
    ///
    /// # Errors
    /// [`FactsError`] for the first thing that does not hold.
    pub fn check(&self) -> Checked {
        let facts = self.declarations.len()
            + self.imports.len()
            + self.references.len()
            + self.locals.len()
            + self.children.len();
        if facts > MOST_FACTS {
            return Err(FactsError::TooMany(facts));
        }
        text(&self.grammar.0)?;
        match &self.module {
            FileModule::Tree(segments) | FileModule::Named(segments) => names(segments)?,
        }
        for child in &self.children {
            module(&child.module)?;
            conditions(&child.conditions)?;
        }
        for (position, declaration) in self.declarations.iter().enumerate() {
            self.check_declaration(position, declaration)?;
        }
        for import in &self.imports {
            self.check_import(import)?;
        }
        for (position, reference) in self.references.iter().enumerate() {
            self.check_reference(position, reference)?;
        }
        for local in &self.locals {
            name(&local.name)?;
            self.site(&local.site)?;
            self.term(&local.term)?;
        }
        for gap in &self.gaps {
            if gap.repository.is_some() || gap.path.is_some() {
                return Err(FactsError::Elsewhere);
            }
            gap.site.iter().try_for_each(|site| self.site(site))?;
            gap.detail.iter().try_for_each(|detail| text(detail))?;
        }
        if self.is_not_read_as_code() && self.unread.is_none() && !self.words.is_empty() {
            return Err(FactsError::WordsOfText);
        }
        let mut words = BTreeSet::new();
        for (position, word) in self.words.iter().enumerate() {
            name(word)?;
            if !words.insert(word) {
                return Err(FactsError::Word(position));
            }
        }
        Ok(())
    }

    /// Whether the facts say of themselves that only the names in the text are known.
    fn is_not_read_as_code(&self) -> bool {
        let mut gaps = self.gaps.iter();
        self.language == Language::text() || gaps.any(|gap| gap.reason == GapReason::AdapterFailed)
    }

    fn check_declaration(&self, position: usize, declaration: &Declaration) -> Checked {
        if !is_at(declaration.id, position) {
            return Err(FactsError::DeclarationId(position));
        }
        if let Some(container) = declaration.container {
            let held = self
                .declaration(container)
                .filter(|_| container < declaration.id)
                .is_some_and(|above| above.kind != DeclarationKind::Module);
            if !held {
                return Err(FactsError::Container(position));
            }
        }
        let implements = declaration.kind == DeclarationKind::Implementation;
        if implements != declaration.target.is_some()
            || (declaration.contract.is_some() && !implements)
        {
            return Err(FactsError::Implementation(position));
        }
        name(&declaration.name)?;
        names(&declaration.module)?;
        names(&declaration.generics)?;
        conditions(&declaration.conditions)?;
        self.site(&declaration.site)?;
        self.span(declaration.extent)?;
        if !declaration.extent.holds(declaration.site.span) {
            return Err(FactsError::Extent(position));
        }
        self.term(&declaration.result)?;
        for parameter in &declaration.parameters {
            name(&parameter.name)?;
            self.term(&parameter.term)?;
        }
        for supertype in &declaration.supertypes {
            path(&supertype.path)?;
            self.site(&supertype.site)?;
        }
        for attribute in &declaration.attributes {
            name(&attribute.name)?;
        }
        declaration
            .target
            .iter()
            .chain(&declaration.contract)
            .try_for_each(path)
    }

    fn check_import(&self, import: &Import) -> Checked {
        import.name.iter().try_for_each(|own| name(own))?;
        path(&import.path)?;
        conditions(&import.conditions)?;
        self.site(&import.site)
    }

    fn check_reference(&self, position: usize, reference: &Reference) -> Checked {
        if !is_at(reference.id, position) {
            return Err(FactsError::ReferenceId(position));
        }
        if reference
            .source
            .is_some_and(|source| self.declaration(source).is_none())
        {
            return Err(FactsError::Source(position));
        }
        name(&reference.name)?;
        conditions(&reference.conditions)?;
        self.site(&reference.site)?;
        match &reference.target {
            Target::Path(target) => path(target),
            Target::Member {
                receiver,
                name: member,
            } => {
                name(member)?;
                self.term(receiver)
            }
            Target::Dynamic => Ok(()),
        }
    }

    fn span(&self, span: Span) -> Checked {
        if span.start > span.end || span.end > self.lines.length() {
            return Err(FactsError::Span(span));
        }
        Ok(())
    }

    fn site(&self, site: &Site) -> Checked {
        self.span(site.span)?;
        if self.lines.place(site.span.start) != Some(site.place) {
            return Err(FactsError::Place(site.place));
        }
        Ok(())
    }

    fn term(&self, term: &Term) -> Checked {
        if !term.is_within_limits() {
            return Err(FactsError::Term);
        }
        let mut waiting = vec![term];
        while let Some(term) = waiting.pop() {
            term.at.iter().try_for_each(|at| self.span(*at))?;
            match &term.kind {
                TermKind::Unknown(_)
                | TermKind::Null
                | TermKind::This
                | TermKind::Parent
                | TermKind::Class(_)
                | TermKind::Function { .. }
                | TermKind::Element(_)
                | TermKind::Place { .. }
                | TermKind::Awaited(_)
                | TermKind::Union(_)
                | TermKind::Without { .. }
                | TermKind::Only { .. }
                | TermKind::AsContract { .. } => {}
                TermKind::Builtin(own)
                | TermKind::Member { name: own, .. }
                | TermKind::ResultOf(Call {
                    callee: Callee::Member { name: own, .. },
                    ..
                }) => name(own)?,
                TermKind::Named { path: named, .. }
                | TermKind::ResultOf(Call {
                    callee: Callee::Path(named),
                    ..
                })
                | TermKind::ValueOf(named) => {
                    path(named)?;
                }
                TermKind::Parameter { name: own, bounds } => {
                    name(own)?;
                    bounds.iter().try_for_each(path)?;
                }
            }
            waiting.extend(term.parts());
        }
        Ok(())
    }
}

fn is_at(id: LocalId, position: usize) -> bool {
    usize::try_from(id.0).is_ok_and(|id| id == position)
}

fn name(name: &str) -> Checked {
    if name.is_empty() || name.len() > MOST_NAME_BYTES {
        return Err(FactsError::Name);
    }
    Ok(())
}

fn names(segments: &[String]) -> Checked {
    segments.iter().try_for_each(|segment| name(segment))
}

fn text(text: &str) -> Checked {
    if text.len() > MOST_TEXT_BYTES {
        return Err(FactsError::Text);
    }
    Ok(())
}

fn conditions(conditions: &[Condition]) -> Checked {
    conditions
        .iter()
        .try_for_each(|condition| text(condition.as_str()))
}

fn module(module: &ModuleRef) -> Checked {
    match module {
        ModuleRef::Tree(segments)
        | ModuleRef::Root(segments)
        | ModuleRef::Absolute(segments)
        | ModuleRef::Named(segments) => names(segments),
        ModuleRef::Package {
            name: package,
            path: segments,
        } => {
            name(package)?;
            names(segments)
        }
    }
}

fn path(path: &NamePath) -> Checked {
    text(&path.written)?;
    path.candidates.iter().try_for_each(
        |Candidate {
             module: place,
             name: own,
             ground: _,
             rank: _,
             conditions: under,
         }| {
            module(place)?;
            name(own)?;
            conditions(under)
        },
    )
}
