//! The only way from a question to the graph: whatever is asked is written down, found or not.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::facts::{Declaration, FileFacts, FileModule, Import, Local};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::RelativePath;
use yw_code_model::packages::Package;
use yw_code_model::place::{LineStarts, Site, Span};
use yw_code_model::reader::{
    Binding, Budget, DeclarationRow, FileRow, GapScope, GraphReader, ImportRow, ModuleDigest,
    Observation, Page, ReferenceId, ReferenceRow, Resolution, SourceFile, SymbolAddressDigest,
    SymbolId, Used,
};
use yw_code_model::snapshot::Version;

use crate::error::EngineError;

/// The most declarations of one name that are looked at. A name that has more is settled by none of
/// them.
pub(crate) const MOST_NAMESAKES: usize = 500;

/// The most gaps of one file or one declaration that are looked at.
const MOST_GAPS: usize = 1000;

/// The most gaps of a whole graph that are looked at.
const MOST_GAPS_OF_ALL: usize = 20_000;

/// How many files are read at once where all of them are.
const FILES_AT_ONCE: usize = 1000;

/// How many references of one declaration are read at once.
const REFERENCES_AT_ONCE: usize = 1000;

/// Reads a graph for one question, writes down everything the question rests on, and ends it when
/// its budget does.
pub(crate) struct Lookups<'a, R: ?Sized> {
    reader: &'a R,
    budget: &'a dyn Budget,
    used: RefCell<BTreeSet<Used>>,
    lines: RefCell<BTreeMap<RelativePath, LineStarts>>,
}

/// The declarations of a name that fit a question.
#[derive(Debug, Default)]
pub(crate) struct Namesakes {
    /// The ones that fit, among those that were looked at.
    pub rows: Vec<Arc<DeclarationRow>>,
    /// Whether there are more of the name than were looked at.
    pub cut: bool,
}

/// Ends a question whose budget has ended. Work that asks a graph for nothing calls this itself.
pub(crate) fn go_on(budget: &dyn Budget) -> Result<(), EngineError> {
    budget
        .stop()
        .map_or(Ok(()), |reason| Err(EngineError::Stopped(reason)))
}

impl<'a, R: GraphReader + ?Sized> Lookups<'a, R> {
    pub const fn new(reader: &'a R, budget: &'a dyn Budget) -> Self {
        Self {
            reader,
            budget,
            used: RefCell::new(BTreeSet::new()),
            lines: RefCell::new(BTreeMap::new()),
        }
    }

    /// The reader, for a question that rests on these. Nothing else here gives it.
    fn ask(&self, used: impl IntoIterator<Item = Used>) -> Result<&'a R, EngineError> {
        go_on(self.budget)?;
        self.used.borrow_mut().extend(used);
        Ok(self.reader)
    }

    /// Writes down the file that a row came from: its facts, and the module, since the files above
    /// put conditions on it.
    fn saw(&self, file: &SourceFile) {
        self.used.borrow_mut().extend([
            Used::File(file.path.clone()),
            Used::Module(ModuleDigest::of(&file.module)),
        ]);
    }

    fn saw_all(
        &self,
        rows: Vec<DeclarationRow>,
        fits: impl Fn(&DeclarationRow) -> bool,
    ) -> Vec<Arc<DeclarationRow>> {
        rows.into_iter()
            .filter(|row| fits(row))
            .map(|row| {
                self.saw(&row.file);
                Arc::new(row)
            })
            .collect()
    }

    /// What was kept of the same question, if it still holds.
    pub fn kept(&self, reference: ReferenceId) -> Result<Option<Resolution>, EngineError> {
        Ok(self.ask([])?.resolved(reference)?)
    }

    /// Ends a question: its answer gets everything it rests on and is offered to be kept.
    pub fn keep(self, mut resolution: Resolution) -> Result<Resolution, EngineError> {
        resolution.used = self.used.into_inner();
        self.reader.keep(&resolution)?;
        Ok(resolution)
    }

    pub fn version(&self) -> &'a Version {
        self.reader.version()
    }

    pub fn packages(&self) -> Result<Arc<[Package]>, EngineError> {
        Ok(self.ask([Used::Packages])?.packages()?)
    }

    pub fn file(&self, path: &RelativePath) -> Result<Option<FileRow>, EngineError> {
        let row = self.ask([Used::File(path.clone())])?.file(path)?;
        if let Some(row) = &row {
            self.saw(&row.file);
        }
        Ok(row)
    }

    /// The place of some bytes of a file; none when the file does not have them.
    pub fn site(&self, path: &RelativePath, span: Span) -> Result<Option<Site>, EngineError> {
        if !self.lines.borrow().contains_key(path) {
            let Some(row) = self.file(path)? else {
                return Ok(None);
            };
            self.lines.borrow_mut().insert(path.clone(), row.lines);
        }
        let lines = self.lines.borrow();
        let place = lines.get(path).and_then(|lines| lines.place(span.start));
        Ok(place.map(|place| Site { span, place }))
    }

    pub fn facts(&self, file: &SourceFile) -> Result<Option<Arc<FileFacts>>, EngineError> {
        let used = Used::File(file.path.clone());
        Ok(self.ask([used])?.facts(file.id)?)
    }

    pub fn files_of(&self, module: &FileModule) -> Result<Vec<FileRow>, EngineError> {
        let used = Used::Module(ModuleDigest::of(module));
        Ok(self.ask([used])?.files_of(module)?)
    }

    pub fn imports(&self, file: &SourceFile) -> Result<Arc<[Import]>, EngineError> {
        let used = Used::File(file.path.clone());
        Ok(self.ask([used])?.imports(file.id)?)
    }

    pub fn named(
        &self,
        name: &str,
        fits: impl Fn(&DeclarationRow) -> bool,
    ) -> Result<Namesakes, EngineError> {
        let page = self
            .ask([Used::Name(name.to_owned())])?
            .declarations_named(name, MOST_NAMESAKES)?;
        Ok(Namesakes {
            rows: self.saw_all(page.rows, fits),
            cut: page.more,
        })
    }

    /// Up to `most` declarations of a name, or of the names that begin so, and whether there are
    /// more.
    pub fn all_named(
        &self,
        name: &str,
        is_beginning: bool,
        most: usize,
    ) -> Result<Namesakes, EngineError> {
        let reader = self.ask([Used::Name(name.to_owned())])?;
        let page = if is_beginning {
            reader.declarations_starting(name, most)?
        } else {
            reader.declarations_named(name, most)?
        };
        Ok(Namesakes {
            rows: self.saw_all(page.rows, |_| true),
            cut: page.more,
        })
    }

    /// The declarations whose names hold some of the words, each with its weight.
    pub fn search(
        &self,
        words: &[String],
        most: usize,
    ) -> Result<Vec<(DeclarationRow, f64)>, EngineError> {
        Ok(self.ask([])?.search(words, most)?)
    }

    /// Every file, in the order of the paths.
    pub fn files(&self) -> Result<Vec<FileRow>, EngineError> {
        let mut all: Vec<FileRow> = Vec::new();
        loop {
            let after = all.last().map(|row| row.file.path.clone());
            let page = self.ask([])?.files(after.as_ref(), FILES_AT_ONCE)?;
            let is_last = !page.more || page.rows.is_empty();
            all.extend(page.rows);
            if is_last {
                return Ok(all);
            }
        }
    }

    /// Everything that a file declares.
    pub fn declared_in(
        &self,
        file: &Arc<SourceFile>,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let Some(facts) = self.facts(file)? else {
            return Ok(Vec::new());
        };
        Ok(facts
            .declarations
            .iter()
            .filter_map(|declaration| {
                Some(Arc::new(DeclarationRow {
                    file: Arc::clone(file),
                    qualified: facts.qualified(declaration.id)?,
                    declaration: declaration.clone(),
                }))
            })
            .collect())
    }

    pub fn interfaces(&self) -> Result<Arc<[InterfaceFact]>, EngineError> {
        Ok(self.ask([])?.interfaces()?)
    }

    pub fn declaration(&self, id: SymbolId) -> Result<Option<Arc<DeclarationRow>>, EngineError> {
        let row = self.ask([])?.declaration(id)?;
        Ok(row.map(|row| {
            self.saw(&row.file);
            Arc::new(row)
        }))
    }

    pub fn members(
        &self,
        container: &DeclarationRow,
        fits: impl Fn(&Declaration) -> bool,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let address = SymbolAddressDigest::of(&container.file.path, &container.qualified);
        let rows = self
            .ask([
                Used::Members(address),
                Used::File(container.file.path.clone()),
            ])?
            .members(container.id())?;
        Ok(self.saw_all(rows, |row| fits(&row.declaration)))
    }

    /// The implementations that name a type or a contract so.
    pub fn implementations(
        &self,
        name: &str,
        fits: impl Fn(&Declaration) -> bool,
    ) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let rows = self
            .ask([Used::Name(name.to_owned())])?
            .implementations_of(name)?;
        Ok(self.saw_all(rows, |row| fits(&row.declaration)))
    }

    pub fn subtypes(&self, name: &str) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let rows = self
            .ask([Used::Subtypes(name.to_owned())])?
            .subtypes_of(name)?;
        Ok(self.saw_all(rows, |_| true))
    }

    /// The imports that may give a declaration of this name another one.
    pub fn aliases(&self, name: &str) -> Result<Vec<ImportRow>, EngineError> {
        let rows = self.ask([Used::Name(name.to_owned())])?.aliases_of(name)?;
        for row in &rows {
            self.saw(&row.file);
        }
        Ok(rows)
    }

    pub fn reference(&self, id: ReferenceId) -> Result<Option<ReferenceRow>, EngineError> {
        let row = self.ask([])?.reference(id)?;
        if let Some(row) = &row {
            self.saw(&row.file);
        }
        Ok(row)
    }

    pub fn references_named(
        &self,
        name: &str,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, EngineError> {
        let used = Used::Name(name.to_owned());
        Ok(self.ask([used])?.references_named(name, after, most)?)
    }

    /// The references in a declaration, in the order of their places.
    pub fn references_from(&self, source: SymbolId) -> Result<Vec<ReferenceRow>, EngineError> {
        let mut all: Vec<ReferenceRow> = Vec::new();
        loop {
            let after = all.last().map(ReferenceRow::id);
            let page = self
                .ask([])?
                .references_from(source, after, REFERENCES_AT_ONCE)?;
            let is_last = !page.more || page.rows.is_empty();
            all.extend(page.rows);
            if is_last {
                break;
            }
        }
        all.sort_by_key(|row| (row.reference.site, row.reference.id));
        Ok(all)
    }

    /// The runs of a declaration that reports saw, at most `most` of them.
    pub fn observations(
        &self,
        target: SymbolId,
        most: usize,
    ) -> Result<Vec<Observation>, EngineError> {
        Ok(self.ask([])?.observations(target, most)?)
    }

    pub fn mentions(&self, name: &str, most: usize) -> Result<Page<RelativePath>, EngineError> {
        let used = Used::Name(name.to_owned());
        Ok(self.ask([used])?.mentions(name, most)?)
    }

    /// What builds say of one reference.
    pub fn bindings(&self, row: &ReferenceRow) -> Result<Vec<Binding>, EngineError> {
        let used = Used::Bindings(row.file.path.clone());
        Ok(self.ask([used])?.bindings_from(row.id())?)
    }

    /// The bindings to a declaration, of whatever files. Nothing says which files those are, so no
    /// resolution may rest on them.
    pub fn bindings_to(
        &self,
        target: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<Binding>, EngineError> {
        let reader = self.ask([])?;
        Ok(reader.bindings_to(target, after, most)?)
    }

    pub fn declaration_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<Arc<DeclarationRow>>, EngineError> {
        let used = Used::File(path.clone());
        let row = self.ask([used])?.declaration_at(path, offset)?;
        Ok(row.map(Arc::new))
    }

    pub fn reference_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<ReferenceRow>, EngineError> {
        let used = Used::File(path.clone());
        Ok(self.ask([used])?.reference_at(path, offset)?)
    }

    pub fn local_at(&self, path: &RelativePath, offset: u32) -> Result<Option<Local>, EngineError> {
        let used = Used::File(path.clone());
        Ok(self.ask([used])?.local_at(path, offset)?)
    }

    /// Why a file may declare more than is known of it; none when all of it was read.
    pub fn hides(&self, file: &SourceFile) -> Result<Option<GapReason>, EngineError> {
        let scope = GapScope::File(file.path.clone());
        let used = Used::File(file.path.clone());
        let gaps = self.ask([used])?.gaps(scope, MOST_GAPS)?;
        let hides = gaps.iter().map(|gap| gap.reason).find(hides);
        // One of these may stand behind the gaps that were looked at.
        Ok(hides.or((gaps.len() >= MOST_GAPS).then_some(GapReason::TooManyFacts)))
    }

    /// Whether a type gets members while the program runs.
    pub fn registers_members(&self, row: &DeclarationRow) -> Result<bool, EngineError> {
        let scope = GapScope::Declaration(row.id());
        let used = Used::File(row.file.path.clone());
        let gaps = self.ask([used])?.gaps(scope, MOST_GAPS)?;
        Ok(gaps
            .iter()
            .any(|gap| gap.reason == GapReason::DynamicRegistration))
    }

    /// What is not known inside a declaration.
    pub fn gaps_in(&self, row: &DeclarationRow) -> Result<Vec<Gap>, EngineError> {
        let scope = GapScope::Declaration(row.id());
        let used = Used::File(row.file.path.clone());
        Ok(self.ask([used])?.gaps(scope, MOST_GAPS)?)
    }

    /// Why declarations may be missing from a file, or from any file at all.
    pub fn hiding_gaps(&self, file: Option<&RelativePath>) -> Result<Vec<Gap>, EngineError> {
        let (scope, most) = match file {
            Some(path) => (GapScope::File(path.clone()), MOST_GAPS),
            None => (GapScope::Everything, MOST_GAPS_OF_ALL),
        };
        let mut gaps = self.ask([])?.gaps(scope, most)?;
        let is_cut = gaps.len() >= most;
        gaps.retain(|gap| hides(&gap.reason));
        gaps.sort();
        if is_cut {
            gaps.push(Gap {
                path: file.cloned(),
                detail: Some(format!("only {most} of what is not known were looked at")),
                ..Gap::new(GapReason::TooManyFacts)
            });
        }
        Ok(gaps)
    }
}

/// Whether a file with such a gap may declare more than is known of it.
const fn hides(reason: &GapReason) -> bool {
    matches!(
        reason,
        GapReason::GrammarError
            | GapReason::UnknownLanguage
            | GapReason::FileTooLarge
            | GapReason::TooManyFacts
    )
}
