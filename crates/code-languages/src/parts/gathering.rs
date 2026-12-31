//! The facts of a file while they are gathered.

use std::collections::BTreeSet;

use yw_code_model::facts::{
    ChildModule, Declaration, FileFacts, FileModule, GrammarVersion, Import, Local, LocalId,
    MOST_FACTS, Reference,
};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::Language;
use yw_code_model::place::{LineStarts, Site};

use super::limits::{is_name, shortened};
use super::source::Unread;

/// Facts in the order in which they were found, up to as many as are kept of one file. The first one
/// that finds no room leaves a gap where it stands, and none is taken after it.
#[derive(Debug, Default)]
pub struct Gathering {
    children: Vec<ChildModule>,
    declarations: Vec<Declaration>,
    imports: Vec<Import>,
    references: Vec<Reference>,
    locals: Vec<Local>,
    gaps: Vec<Gap>,
    words: BTreeSet<String>,
    /// Where the first fact stands that found no room.
    full: Option<Site>,
}

impl Gathering {
    /// Nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Only that the file could not be read.
    pub fn unread(why: Unread) -> Self {
        let gap = Gap {
            detail: Some(why.detail.to_owned()),
            ..Gap::new(why.reason)
        };
        Self {
            gaps: vec![gap],
            ..Self::default()
        }
    }

    /// Whether a fact found no room.
    pub const fn is_full(&self) -> bool {
        self.full.is_some()
    }

    /// Adds a declaration and gives it its id; none when there is no room.
    pub fn declare(&mut self, mut declaration: Declaration) -> Option<LocalId> {
        if !self.has_room(declaration.site) {
            return None;
        }
        let id = LocalId(u32::try_from(self.declarations.len()).ok()?);
        declaration.id = id;
        self.declarations.push(declaration);
        Some(id)
    }

    /// A declaration that was added, to complete it by what stands behind its name.
    pub fn declaration(&mut self, id: LocalId) -> Option<&mut Declaration> {
        self.declarations.get_mut(usize::try_from(id.0).ok()?)
    }

    /// Adds a reference. Its id is given when the facts are handed out.
    pub fn refer(&mut self, reference: Reference) {
        if self.has_room(reference.site) {
            self.references.push(reference);
        }
    }

    /// Adds an import.
    pub fn import(&mut self, import: Import) {
        if self.has_room(import.site) {
            self.imports.push(import);
        }
    }

    /// Adds a local variable at a place.
    pub fn local(&mut self, local: Local) {
        if self.has_room(local.site) {
            self.locals.push(local);
        }
    }

    /// Adds a module that another file holds. `site` is where the file names it.
    pub fn child(&mut self, child: ChildModule, site: Site) {
        if self.has_room(site) {
            self.children.push(child);
        }
    }

    /// Adds what could not be read at a place.
    pub fn gap(&mut self, reason: GapReason, site: Site, detail: Option<&str>) {
        if self.has_room(site) {
            self.gaps.push(Gap {
                site: Some(site),
                detail: detail.map(shortened),
                ..Gap::new(reason)
            });
        }
    }

    /// Adds an identifier that no reference covers. One that is no name for facts is left out.
    pub fn word(&mut self, word: &str) {
        if is_name(word) && !self.words.contains(word) {
            self.words.insert(word.to_owned());
        }
    }

    /// The facts, each kind but the declarations in the order of the text.
    pub fn finish(
        mut self,
        language: Language,
        grammar: GrammarVersion,
        module: FileModule,
        lines: LineStarts,
    ) -> FileFacts {
        self.imports.sort_by_key(|import| import.site.span);
        self.references
            .sort_by_key(|reference| (reference.site.span, reference.role));
        for (id, reference) in (0..).zip(&mut self.references) {
            reference.id = LocalId(id);
        }
        self.locals.sort_by_key(|local| local.site.span);
        self.gaps.sort_by_key(|gap| gap.site.map(|site| site.span));
        if let Some(site) = self.full {
            self.gaps.push(Gap {
                site: Some(site),
                ..Gap::new(GapReason::TooManyFacts)
            });
        }
        FileFacts {
            language,
            grammar,
            module,
            children: self.children,
            declarations: self.declarations,
            imports: self.imports,
            references: self.references,
            locals: self.locals,
            gaps: self.gaps,
            words: self.words.into_iter().collect(),
            unread: None,
            lines,
        }
    }

    fn has_room(&mut self, site: Site) -> bool {
        if self.full.is_some() {
            return false;
        }
        let taken = self.children.len()
            + self.declarations.len()
            + self.imports.len()
            + self.references.len()
            + self.locals.len()
            + self.gaps.len();
        if taken >= MOST_FACTS {
            self.full = Some(site);
        }
        self.full.is_none()
    }
}
