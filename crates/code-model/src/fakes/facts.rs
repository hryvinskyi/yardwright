//! Facts of a file by pointing at pieces of its text.

use thiserror::Error;

use crate::digest::Digest;
use crate::facts::{
    Candidate, ChildModule, Condition, Declaration, DeclarationKind, FactsError, FileFacts,
    FileModule, GrammarVersion, Import, Local, LocalId, ModuleRef, NameGround, NamePath, Reference,
    ReferenceRole, Target, Visibility,
};
use crate::gaps::{Gap, GapReason};
use crate::names::Language;
use crate::place::{LineStarts, Lines, Place, Site, Span};
use crate::terms::Term;

/// Why the pieces do not make facts.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BuildError {
    /// The text does not hold a piece that was pointed at.
    #[error("the text does not hold {0:?}")]
    NotInText(String),
    /// The facts do not hold together.
    #[error(transparent)]
    Broken(#[from] FactsError),
}

/// Builds the facts of a file from its text.
///
/// A place is given by a piece of the text, of which the first occurrence counts, and by a name, of
/// which the first occurrence in that piece counts. A piece that the text does not hold is told by
/// [`FactsBuilder::build`]. What a method returns can be changed further before that.
#[derive(Debug, Clone)]
pub struct FactsBuilder {
    text: String,
    facts: FileFacts,
    missing: Option<String>,
}

/// Segments of a module.
pub fn segments(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// A name that may lead to one place only.
pub fn leads_to(module: ModuleRef, name: &str, ground: NameGround) -> NamePath {
    NamePath {
        candidates: vec![Candidate {
            module,
            name: name.to_owned(),
            ground,
            rank: 0,
            conditions: Vec::new(),
        }],
        written: name.to_owned(),
    }
}

impl FactsBuilder {
    /// Facts that say nothing yet of this text.
    pub fn new(language: Language, module: FileModule, text: &str) -> Self {
        let (lines, missing) = match Lines::of(text.as_bytes()) {
            Ok(lines) => (lines.starts().clone(), None),
            Err(_) => (LineStarts::default(), Some("a text this long".to_owned())),
        };
        Self {
            text: text.to_owned(),
            facts: FileFacts {
                language,
                grammar: GrammarVersion("fake".to_owned()),
                module,
                children: Vec::new(),
                declarations: Vec::new(),
                imports: Vec::new(),
                references: Vec::new(),
                locals: Vec::new(),
                gaps: Vec::new(),
                words: Vec::new(),
                unread: None,
                lines,
            },
            missing,
        }
    }

    /// A public declaration that fills a piece of the text. The innermost declaration before it
    /// whose piece holds this one is its container. Its result is not known, and its digests are
    /// those of the piece without the name.
    pub fn declare(&mut self, kind: DeclarationKind, piece: &str, name: &str) -> &mut Declaration {
        let extent = self.span(piece);
        let site = self.name_in(extent, piece, name);
        let digest = Digest::of(piece.replacen(name, "", 1).as_bytes());
        let declaration = Declaration {
            id: position(self.facts.declarations.len()),
            container: self.innermost(extent),
            module: Vec::new(),
            name: name.to_owned(),
            generics: Vec::new(),
            kind,
            visibility: Visibility::Public,
            test: false,
            replaceable: true,
            rebound: false,
            on_type: false,
            conditions: Vec::new(),
            site,
            extent,
            signature: digest,
            body: digest,
            tokens: u32::try_from(piece.split_whitespace().count()).unwrap_or(u32::MAX),
            result: Term::unknown(GapReason::UnresolvedName, None),
            parameters: Vec::new(),
            supertypes: Vec::new(),
            target: None,
            contract: None,
            attributes: Vec::new(),
        };
        self.facts.declarations.push_mut(declaration)
    }

    /// A reference by a name in a piece of the text. Its source is the innermost declaration so far
    /// whose piece holds the name.
    pub fn refer(
        &mut self,
        role: ReferenceRole,
        piece: &str,
        name: &str,
        target: Target,
    ) -> &mut Reference {
        let site = self.site(piece, name);
        let reference = Reference {
            id: position(self.facts.references.len()),
            source: self.innermost(site.span),
            name: name.to_owned(),
            role,
            target,
            conditions: Vec::new(),
            site,
        };
        self.facts.references.push_mut(reference)
    }

    /// An import that a piece of the text makes, under the name that it has in the file.
    pub fn import(&mut self, piece: &str, name: Option<&str>, path: NamePath) -> &mut Import {
        let import = Import {
            name: name.map(str::to_owned),
            exported: false,
            path,
            everything: false,
            conditions: Vec::new(),
            site: self.site(piece, piece),
        };
        self.facts.imports.push_mut(import)
    }

    /// The type of a local variable at its name in a piece of the text.
    pub fn local(&mut self, piece: &str, name: &str, term: Term) {
        let local = Local {
            name: name.to_owned(),
            site: self.site(piece, name),
            term,
        };
        self.facts.locals.push(local);
    }

    /// A gap at a piece of the text.
    pub fn gap(&mut self, reason: GapReason, piece: &str) -> &mut Gap {
        let gap = Gap {
            site: Some(self.site(piece, piece)),
            ..Gap::new(reason)
        };
        self.facts.gaps.push_mut(gap)
    }

    /// An identifier that no reference covers. Of a plain text nothing else is read.
    pub fn word(&mut self, word: &str) {
        self.facts.words.push(word.to_owned());
        if self.facts.language == Language::text() {
            self.facts.unread = Some(Digest::of(self.text.as_bytes()));
        }
    }

    /// Only the words of the text were read, on another machine, and they are not known here.
    pub fn without_words(&mut self) {
        self.facts.words.clear();
        self.facts.unread = Some(Digest::of(self.text.as_bytes()));
    }

    /// A module that this file declares and another one holds.
    pub fn child(&mut self, module: ModuleRef, conditions: Vec<Condition>) {
        self.facts.children.push(ChildModule { module, conditions });
    }

    /// The bytes of the first occurrence of a piece in the text, for a term that is stated there.
    pub fn span(&mut self, piece: &str) -> Span {
        self.within(Span::default(), self.text.find(piece), piece)
    }

    /// The facts, after they were checked.
    ///
    /// # Errors
    /// [`BuildError`] when the text does not hold a piece, or the facts do not hold together.
    pub fn build(self) -> Result<FileFacts, BuildError> {
        if let Some(piece) = self.missing {
            return Err(BuildError::NotInText(piece));
        }
        self.facts.check()?;
        Ok(self.facts)
    }

    fn site(&mut self, piece: &str, name: &str) -> Site {
        let outer = self.span(piece);
        self.name_in(outer, piece, name)
    }

    fn name_in(&mut self, outer: Span, piece: &str, name: &str) -> Site {
        let span = self.within(outer, piece.find(name), name);
        let place = self.facts.lines.place(span.start);
        Site {
            span,
            place: place.unwrap_or(Place { line: 1, column: 1 }),
        }
    }

    /// The bytes of a piece that was found at an offset behind the start of another one.
    fn within(&mut self, outer: Span, found: Option<usize>, piece: &str) -> Span {
        let span = found.and_then(|at| {
            let start = outer.start.checked_add(u32::try_from(at).ok()?)?;
            let end = start.checked_add(u32::try_from(piece.len()).ok()?)?;
            Some(Span { start, end })
        });
        if span.is_none() {
            self.missing.get_or_insert_with(|| piece.to_owned());
        }
        span.unwrap_or_default()
    }

    fn innermost(&self, span: Span) -> Option<LocalId> {
        self.facts
            .declarations
            .iter()
            .filter(|above| above.kind != DeclarationKind::Module && above.extent.holds(span))
            .min_by_key(|above| (above.extent.len(), std::cmp::Reverse(above.id)))
            .map(|above| above.id)
    }
}

fn position(length: usize) -> LocalId {
    LocalId(u32::try_from(length).unwrap_or(u32::MAX))
}
