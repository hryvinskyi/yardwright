//! Reading one view as it was when the reader was opened.

mod references;
mod search;
mod statements;

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Params, Row, TransactionBehavior, params};
use yw_code_model::adapter::AdapterProgram;
use yw_code_model::evidence::Evidence;
use yw_code_model::facts::{FileFacts, FileModule, Import, Local, LocalId, Skeleton};
use yw_code_model::gaps::Gap;
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::RelativePath;
use yw_code_model::packages::Package;
use yw_code_model::place::Span;
use yw_code_model::publication::Speaker;
use yw_code_model::reader::{
    Binding, BindingTarget, Coverage, DeclarationRow, FileId, FileRow, GapScope, GraphReader,
    ImportRow, Moved, Observation, Page, Programs, ReadError, ReferenceId, ReferenceRow,
    Resolution, SourceFile, SymbolId, Used,
};
use yw_code_model::recent::Recent;
use yw_code_model::snapshot::{ResolverVersion, Version};

use self::references::Blocks;
use self::search::Measure;
use crate::codec::{Json, digest, json, text};
use crate::error::StoreError;
use crate::evidence;
use crate::facts;
use crate::kept::{self, Offered};
use crate::key::ViewKey;
use crate::lean;
use crate::report::CoveredAt;
use crate::rows::Lead;
use crate::view::{self, SeenFiles, View, programs};
use crate::words::LAST;

type Answer<T> = Result<T, ReadError>;

/// How many columns tell of the file of a row, before those of the row itself.
const FILE_COLUMNS: usize = 9;

/// How long the end of a reader waits for a writer. What it wants to keep can be had again.
const PATIENCE: Duration = Duration::from_millis(100);

/// How many declarations, references and local variables stay in memory of the files whose facts were
/// read whole. They take some thirty megabytes.
const MOST_FACTS: usize = 100_000;

/// The room for the facts of one file, by that measure.
fn weight(facts: &Arc<FileFacts>) -> usize {
    1 + facts.declarations.len() + facts.references.len() + facts.locals.len()
}

/// One view as it was when the reader was opened, whatever is written meanwhile.
///
/// While it lives, the store cannot give back the space of what was deleted. A store in memory cannot
/// be written at all until its readers have ended.
#[derive(Debug)]
pub struct Reader {
    db: Connection,
    view: View,
    packages: OnceCell<Arc<[Package]>>,
    interfaces: OnceCell<Arc<[InterfaceFact]>>,
    /// What those who spoke of the view are as evidence, by their names.
    witnesses: OnceCell<BTreeMap<String, Evidence>>,
    programs: OnceCell<Arc<Programs>>,
    /// The files that rows were read of, by their id.
    files: RefCell<HashMap<u64, Known>>,
    /// What the weight of a word is reckoned by.
    measure: OnceCell<Measure>,
    blocks: Blocks,
    /// Facts by their id.
    facts: Recent<i64, Arc<FileFacts>>,
    /// The resolutions that are written when the reader ends.
    offered: RefCell<BTreeMap<ReferenceId, Offered>>,
}

fn unread(error: rusqlite::Error) -> ReadError {
    StoreError::from(error).into()
}

/// The most rows that a statement gives, with one more that says whether there are others.
fn and_one(most: usize) -> i64 {
    i64::try_from(most).unwrap_or(i64::MAX).saturating_add(1)
}

fn at_most(most: usize) -> i64 {
    i64::try_from(most).unwrap_or(i64::MAX)
}

/// The id behind which rows are asked for, as two numbers.
fn behind(after: Option<ReferenceId>) -> (i64, i64) {
    after.map_or((-1, -1), |after| {
        let file = i64::try_from(after.file.0).unwrap_or(i64::MAX);
        (file, i64::from(after.local.0))
    })
}

/// A file of the view and where its references are.
#[derive(Debug, Clone)]
struct Known {
    file: Arc<SourceFile>,
    facts: i64,
    /// How many references there are.
    references: u32,
    /// The first of their blocks; none when there are no references.
    block: Option<i64>,
}

/// A part of the graph as the files from one path to before another one.
struct Range {
    from: String,
    before: String,
    /// Whether it holds what is of no file.
    pathless: bool,
    /// The part of the one file.
    extent: Option<Span>,
}

impl Range {
    fn file(path: &RelativePath, extent: Option<Span>) -> Self {
        Self {
            from: path.as_str().to_owned(),
            before: format!("{path}\0"),
            pathless: false,
            extent,
        }
    }

    fn all(pathless: bool) -> Self {
        Self {
            from: String::new(),
            before: LAST.to_owned(),
            pathless,
            extent: None,
        }
    }
}

impl Reader {
    /// Begins to read a view over a connection of its own.
    pub(crate) fn open(db: Connection, key: &ViewKey) -> Result<Self, StoreError> {
        // The first statement after this one fixes what is seen until the reader ends.
        db.execute_batch("BEGIN DEFERRED")?;
        let view = View::get(&db, key)?;
        Ok(Self {
            db,
            view,
            packages: OnceCell::new(),
            interfaces: OnceCell::new(),
            witnesses: OnceCell::new(),
            programs: OnceCell::new(),
            files: RefCell::default(),
            measure: OnceCell::new(),
            blocks: Blocks::default(),
            facts: Recent::new(MOST_FACTS, weight),
            offered: RefCell::default(),
        })
    }

    /// Ends reading, keeps the resolutions that were offered, and gives their number.
    ///
    /// None are kept when the view was written since the reader was opened, for they may be of files
    /// that changed, and none when somebody else is writing.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written for another reason.
    pub fn finish(self) -> Result<u64, StoreError> {
        let Self {
            mut db,
            view,
            offered,
            ..
        } = self;
        let offered = offered.into_inner();
        if offered.is_empty() {
            return Ok(0);
        }
        db.execute_batch("COMMIT")?;
        db.busy_timeout(PATIENCE)?;
        match keep(&mut db, &view, &offered) {
            Err(StoreError::Busy) => Ok(0),
            kept => kept,
        }
    }

    /// The files of the view, for [`Store::add_bindings`](crate::Store::add_bindings) to tell whether what
    /// programs say is of the files that are kept then.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn seen_files(&self) -> Result<SeenFiles, ReadError> {
        self.view.seen_files(&self.db).map_err(unread)
    }

    /// How well each file is covered, in the order of the paths.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn levels(&self) -> Result<Vec<CoveredAt>, ReadError> {
        view::levels(&self.db, self.view.id).map_err(unread)
    }

    /// Whether a build, a program outside or a report of coverage spoke of the view.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn is_spoken_of(&self) -> Result<bool, ReadError> {
        let spoken = self.one(statements::IS_SPOKEN_OF, [self.view.id], |row| row.get(0))?;
        Ok(spoken.unwrap_or(false))
    }

    /// Whether a build or a report of coverage spoke of the view.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn is_built(&self) -> Result<bool, ReadError> {
        let built = self.one(statements::IS_BUILT, [self.view.id], |row| row.get(0))?;
        Ok(built.unwrap_or(false))
    }

    /// The programs outside whose word where names lead stands in the view.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn programs_heard(&self) -> Result<BTreeSet<AdapterProgram>, ReadError> {
        evidence::programs_heard(&self.db, self.view.id).map_err(unread)
    }

    /// The files that are the same in an earlier view of the store and that builds cover in both,
    /// where they do not say the same of them. What leads to a file that is not the same is left out,
    /// for there the code is other and not what is known of it. So is what programs outside said: they
    /// are asked about a few places of one view, and that nobody asked about the other is no change.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn bound_otherwise(&self, before: &Self) -> Result<Vec<RelativePath>, ReadError> {
        let of = [before.view.id, self.view.id];
        self.all(statements::BOUND_OTHERWISE, of, |row| text(row, 0))
    }

    /// The first `most` rows of a statement that gives one more when there are more.
    fn page<T>(
        &self,
        statement: &str,
        params: impl Params,
        most: usize,
        row: impl Fn(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Answer<Page<T>> {
        let mut rows = self.all(statement, params, row)?;
        let more = rows.len() > most;
        rows.truncate(most);
        Ok(Page { rows, more })
    }

    fn all<T>(
        &self,
        statement: &str,
        params: impl Params,
        row: impl Fn(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Answer<Vec<T>> {
        self.db
            .prepare_cached(statement)
            .and_then(|mut statement| statement.query_map(params, row)?.collect())
            .map_err(unread)
    }

    fn one<T>(
        &self,
        statement: &str,
        params: impl Params,
        row: impl Fn(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Answer<Option<T>> {
        self.db
            .prepare_cached(statement)
            .and_then(|mut statement| statement.query_row(params, row).optional())
            .map_err(unread)
    }

    /// The file that the first columns of a row tell of. Rows of one file share it.
    fn known(&self, row: &Row<'_>) -> rusqlite::Result<Known> {
        let id = row.get(0)?;
        if let Some(known) = self.files.borrow().get(&id) {
            return Ok(known.clone());
        }
        let file = Arc::new(SourceFile {
            id: FileId(id),
            path: text(row, 1)?,
            content: digest(row, 2)?,
            language: text(row, 3)?,
            conditions: json(row, 4)?,
            module: json(row, 5)?,
        });
        let known = Known {
            file,
            facts: row.get(6)?,
            references: row.get(7)?,
            block: row.get(8)?,
        };
        self.files.borrow_mut().insert(id, known.clone());
        Ok(known)
    }

    fn source(&self, row: &Row<'_>) -> rusqlite::Result<Arc<SourceFile>> {
        self.known(row).map(|known| known.file)
    }

    fn file_row(&self, row: &Row<'_>) -> rusqlite::Result<FileRow> {
        Ok(FileRow {
            file: self.source(row)?,
            facts: digest(row, FILE_COLUMNS)?,
            lines: json(row, FILE_COLUMNS + 1)?,
        })
    }

    fn declaration_row(&self, row: &Row<'_>) -> rusqlite::Result<DeclarationRow> {
        Ok(DeclarationRow {
            file: self.source(row)?,
            qualified: row.get(FILE_COLUMNS)?,
            declaration: lean::declaration(row, FILE_COLUMNS + 1)?,
        })
    }

    fn import_row(&self, row: &Row<'_>) -> rusqlite::Result<ImportRow> {
        Ok(ImportRow {
            file: self.source(row)?,
            import: lean::import(row, FILE_COLUMNS)?,
        })
    }

    /// The declarations that a name leads to.
    fn led_to(&self, lead: Lead, name: &str) -> Answer<Vec<DeclarationRow>> {
        let of = params![self.view.id, self.view.shelf, lead.code(), name];
        self.all(statements::LED_TO, of, |row| self.declaration_row(row))
    }

    /// The whole facts of the file that a statement finds.
    fn whole(&self, statement: &str, params: impl Params) -> Answer<Option<Arc<FileFacts>>> {
        self.one(statement, params, |row| {
            let id: i64 = row.get(0)?;
            self.facts.or_read(id, || facts::read(row, 1).map(Arc::new))
        })
    }

    fn witnesses(&self) -> Answer<&BTreeMap<String, Evidence>> {
        if let Some(witnesses) = self.witnesses.get() {
            return Ok(witnesses);
        }
        let mut present = evidence::present(&self.db, self.view.id).map_err(unread)?;
        let Version {
            revision, layer, ..
        } = &self.view.version;
        for program in self.programs()?.values() {
            let speaker = Speaker::Adapter(program.id().clone());
            present
                .entry(speaker.to_string())
                .or_insert_with(|| Evidence::Adapter {
                    id: program.id().clone(),
                    version: program.version().to_owned(),
                    revision: revision.clone(),
                    local: layer.is_local(),
                });
        }
        Ok(self.witnesses.get_or_init(|| present))
    }

    /// The files of a scope; none when it names a declaration that is not there.
    fn range(&self, scope: &GapScope) -> Answer<Option<Range>> {
        Ok(match scope {
            GapScope::Everything | GapScope::Listed => Some(Range::all(true)),
            GapScope::Directory(directory) => Some(match directory.path() {
                None => Range::all(false),
                Some(path) => Range {
                    from: format!("{path}/"),
                    // The character that follows the slash.
                    before: format!("{path}0"),
                    pathless: false,
                    extent: None,
                },
            }),
            GapScope::File(path) => Some(Range::file(path, None)),
            GapScope::Declaration(id) => self
                .declaration(*id)?
                .map(|row| Range::file(&row.file.path, Some(row.declaration.extent))),
        })
    }
}

/// Writes resolutions, if the view is still the one they were made on.
fn keep(
    db: &mut Connection,
    read: &View,
    offered: &BTreeMap<ReferenceId, Offered>,
) -> Result<u64, StoreError> {
    let writing = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let is_same = writing
        .query_row(
            "SELECT change = ?2 AND resolver = ?3 FROM views WHERE id = ?1",
            params![read.id, read.change, ResolverVersion::CURRENT.0],
            |row| row.get(0),
        )
        .optional()?;
    if is_same != Some(true) {
        return Ok(0);
    }
    let mut kept = 0;
    for offered in offered.values() {
        if kept::put(&writing, read.id, offered)? {
            kept += 1;
        }
    }
    writing.commit()?;
    Ok(kept)
}

impl GraphReader for Reader {
    fn version(&self) -> &Version {
        &self.view.version
    }

    fn programs(&self) -> Answer<Arc<Programs>> {
        Ok(Arc::clone(self.programs.get_or_init(|| {
            Arc::new(programs(&self.view.versions.grammars))
        })))
    }

    fn coverage(&self) -> Answer<Coverage> {
        view::coverage(&self.db, self.view.id).map_err(unread)
    }

    fn packages(&self) -> Answer<Arc<[Package]>> {
        if let Some(packages) = self.packages.get() {
            return Ok(Arc::clone(packages));
        }
        let packages = view::packages(&self.db, self.view.id).map_err(unread)?;
        Ok(Arc::clone(self.packages.get_or_init(|| packages.into())))
    }

    fn interfaces(&self) -> Answer<Arc<[InterfaceFact]>> {
        if let Some(interfaces) = self.interfaces.get() {
            return Ok(Arc::clone(interfaces));
        }
        let interfaces = view::interfaces(&self.db, self.view.id).map_err(unread)?;
        Ok(Arc::clone(
            self.interfaces.get_or_init(|| interfaces.into()),
        ))
    }

    fn file(&self, path: &RelativePath) -> Answer<Option<FileRow>> {
        let of = params![self.view.id, path.as_str()];
        self.one(statements::FILE, of, |row| self.file_row(row))
    }

    fn facts(&self, file: FileId) -> Answer<Option<Arc<FileFacts>>> {
        self.whole(statements::TEXT_OF, params![self.view.id, file.0])
    }

    fn skeleton(&self, file: FileId) -> Answer<Option<Arc<Skeleton>>> {
        let of = params![self.view.id, file.0];
        self.one(statements::SKELETON, of, |row| lean::skeleton(row, 0))
            .map(|skeleton| skeleton.map(Arc::new))
    }

    fn files(&self, after: Option<&RelativePath>, most: usize) -> Answer<Page<FileRow>> {
        let after = after.map_or("", RelativePath::as_str);
        let of = params![self.view.id, after, and_one(most)];
        self.page(statements::FILES, of, most, |row| self.file_row(row))
    }

    fn files_of(&self, module: &FileModule) -> Answer<Vec<FileRow>> {
        let of = params![self.view.id, self.view.shelf, Json(module)];
        self.all(statements::FILES_OF, of, |row| self.file_row(row))
    }

    fn declarations_named(&self, name: &str, most: usize) -> Answer<Page<DeclarationRow>> {
        let of = params![self.view.id, self.view.shelf, name, and_one(most)];
        self.page(statements::NAMED, of, most, |row| self.declaration_row(row))
    }

    fn declarations_starting(&self, prefix: &str, most: usize) -> Answer<Page<DeclarationRow>> {
        let before = format!("{prefix}{LAST}");
        let of = params![self.view.id, self.view.shelf, prefix, and_one(most), before];
        self.page(statements::STARTING, of, most, |row| {
            self.declaration_row(row)
        })
    }

    fn declaration(&self, id: SymbolId) -> Answer<Option<DeclarationRow>> {
        let of = params![self.view.id, id.file.0, id.local.0];
        self.one(statements::DECLARATION, of, |row| self.declaration_row(row))
    }

    fn declaration_at(&self, path: &RelativePath, offset: u32) -> Answer<Option<DeclarationRow>> {
        let of = params![self.view.id, path.as_str(), offset];
        self.one(statements::DECLARATION_AT, of, |row| {
            self.declaration_row(row)
        })
    }

    fn members(&self, container: SymbolId) -> Answer<Vec<DeclarationRow>> {
        let of = params![self.view.id, container.file.0, container.local.0];
        self.all(statements::MEMBERS, of, |row| self.declaration_row(row))
    }

    fn implementations_of(&self, type_or_contract: &str) -> Answer<Vec<DeclarationRow>> {
        self.led_to(Lead::Implementation, type_or_contract)
    }

    fn subtypes_of(&self, name: &str) -> Answer<Vec<DeclarationRow>> {
        self.led_to(Lead::Subtype, name)
    }

    fn imports(&self, file: FileId) -> Answer<Arc<[Import]>> {
        let of = params![self.view.id, file.0];
        self.all(statements::IMPORTS, of, |row| lean::import(row, 0))
            .map(Arc::from)
    }

    fn imports_from(&self, first: &str, most: usize) -> Answer<Page<ImportRow>> {
        let lead = Lead::Beginning.code();
        let of = params![self.view.id, self.view.shelf, lead, first, and_one(most)];
        self.page(statements::IMPORTS_BY, of, most, |row| self.import_row(row))
    }

    fn reference(&self, id: ReferenceId) -> Answer<Option<ReferenceRow>> {
        self.reference_of(id).map_err(unread)
    }

    fn references_named(
        &self,
        name: &str,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Answer<Page<ReferenceRow>> {
        self.uses_of(name, after, most).map_err(unread)
    }

    fn references_from(
        &self,
        source: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Answer<Page<ReferenceRow>> {
        self.made_by(source, after, most).map_err(unread)
    }

    fn reference_at(&self, path: &RelativePath, offset: u32) -> Answer<Option<ReferenceRow>> {
        self.reference_standing(path, offset).map_err(unread)
    }

    fn local_at(&self, path: &RelativePath, offset: u32) -> Answer<Option<Local>> {
        let facts = self.whole(statements::TEXT_AT, params![self.view.id, path.as_str()])?;
        Ok(facts.and_then(|facts| {
            let mut locals = facts.locals.iter();
            locals
                .find(|local| local.site.span.contains(offset))
                .cloned()
        }))
    }

    fn aliases_of(&self, name: &str) -> Answer<Vec<ImportRow>> {
        let lead = Lead::Alias.code();
        let of = params![self.view.id, self.view.shelf, lead, name, i64::MAX];
        self.all(statements::IMPORTS_BY, of, |row| self.import_row(row))
    }

    fn bindings_from(&self, reference: ReferenceId) -> Answer<Vec<Binding>> {
        let of = params![self.view.id, reference.file.0, reference.local.0];
        let mut bindings = self.all(statements::BINDINGS_FROM, of, binding)?;
        bindings.extend(self.all(statements::BINDINGS_OUTSIDE, of, binding_outside)?);
        sort(&mut bindings);
        Ok(bindings)
    }

    fn moved(&self, _: ReferenceId) -> Answer<Option<Moved>> {
        Ok(None)
    }

    fn bindings_to(
        &self,
        target: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Answer<Page<Binding>> {
        let (file, local) = behind(after);
        let of = params![self.view.id, target.file.0, target.local.0, file, local];
        let take = || {
            let mut statement = self.db.prepare_cached(statements::BINDINGS_TO)?;
            let mut rows = statement.query(of)?;
            let mut page = Page {
                rows: Vec::<Binding>::new(),
                more: false,
            };
            while let Some(row) = rows.next()? {
                let next = binding(row)?;
                let last = page.rows.last().map(|last| last.reference);
                if page.rows.len() >= most && last != Some(next.reference) {
                    page.more = true;
                    break;
                }
                page.rows.push(next);
            }
            Ok(page)
        };
        let mut page = take().map_err(unread)?;
        sort(&mut page.rows);
        Ok(page)
    }

    fn gaps(&self, scope: GapScope, most: usize) -> Answer<Vec<Gap>> {
        let Some(range) = self.range(&scope)? else {
            return Ok(Vec::new());
        };
        let Range {
            from,
            before,
            pathless,
            extent,
        } = range;
        let (start, end) = (
            extent.map(|extent| extent.start),
            extent.map(|extent| extent.end),
        );
        let view = self.view.id;
        let of = params![view, from, before, start, end, at_most(most)];
        let mut gaps = if scope == GapScope::Listed {
            Vec::new()
        } else {
            self.all(statements::GAPS_IN_FILES, of, |row| {
                Ok(Gap {
                    path: Some(text(row, 0)?),
                    ..json(row, 1)?
                })
            })?
        };
        let rest = at_most(most.saturating_sub(gaps.len()));
        let of = params![view, from, before, start, end, pathless, rest];
        gaps.extend(self.all(statements::GAPS_OF_VIEW, of, |row| json(row, 0))?);
        Ok(gaps)
    }

    fn mentions(&self, name: &str, most: usize) -> Answer<Page<RelativePath>> {
        let lead = Lead::Mention.code();
        let of = params![self.view.id, self.view.shelf, lead, name, and_one(most)];
        self.page(statements::MENTIONS, of, most, |row| text(row, 0))
    }

    fn wordless(&self) -> Answer<Vec<RelativePath>> {
        let lead = Lead::Wordless.code();
        let of = params![self.view.id, self.view.shelf, lead, "", i64::MAX];
        self.all(statements::MENTIONS, of, |row| text(row, 0))
    }

    fn search(&self, words: &[String], most: usize) -> Answer<Vec<(DeclarationRow, f64)>> {
        let found = self.weighed(words, most).map_err(unread)?;
        let mut rows = Vec::with_capacity(found.len());
        for (id, weight) in found {
            rows.extend(self.declaration(id)?.map(|row| (row, weight)));
        }
        Ok(rows)
    }

    fn observations(&self, target: SymbolId, most: usize) -> Answer<Vec<Observation>> {
        let of = params![self.view.id, target.file.0, target.local.0, at_most(most)];
        self.all(statements::OBSERVATIONS, of, |row| {
            Ok(Observation {
                target,
                report: digest(row, 0)?,
                test: row.get(1)?,
                result: json(row, 2)?,
                revision: text(row, 3)?,
            })
        })
    }

    fn resolved(&self, reference: ReferenceId) -> Answer<Option<Resolution>> {
        if let Some(offered) = self.offered.borrow().get(&reference) {
            return Ok(Some(offered.resolution.clone()));
        }
        if self.view.resolver != ResolverVersion::CURRENT {
            return Ok(None);
        }
        let mut kept = kept::get(&self.db, self.view.id, reference).map_err(unread)?;
        let targets = kept.iter_mut().flat_map(|kept| &mut kept.targets);
        for evidence in targets.flat_map(|target| &mut target.evidence) {
            // The pairs are what they were, and a later artifact may have said so again.
            evidence::renew(evidence, self.witnesses()?);
        }
        Ok(kept)
    }

    /// The resolution is written when the reader ends with [`Reader::finish`].
    fn keep(&self, resolution: &Resolution) -> Answer<()> {
        let targets = resolution.targets.iter().map(|target| target.symbol.file);
        let ids: BTreeSet<FileId> = targets.chain([resolution.reference.file]).collect();
        let mut files = BTreeSet::new();
        for id in ids {
            let known = self
                .files
                .borrow()
                .get(&id.0)
                .map(|known| known.file.path.clone());
            let path = match known {
                Some(path) => Some(path),
                None => self.one(statements::PATH_OF, params![self.view.id, id.0], |row| {
                    text(row, 0)
                })?,
            };
            // One that names a file which is not there is none of this view.
            let Some(path) = path else {
                return Ok(());
            };
            files.insert(Used::File(path));
        }
        let offered = Offered {
            resolution: resolution.clone(),
            files,
        };
        self.offered
            .borrow_mut()
            .insert(resolution.reference, offered);
        Ok(())
    }
}

fn binding(row: &Row<'_>) -> rusqlite::Result<Binding> {
    Ok(Binding {
        reference: ReferenceId {
            file: FileId(row.get(0)?),
            local: LocalId(row.get(1)?),
        },
        target: BindingTarget::Here(SymbolId {
            file: FileId(row.get(2)?),
            local: LocalId(row.get(3)?),
        }),
        source: json(row, 4)?,
        revision: text(row, 5)?,
    })
}

fn binding_outside(row: &Row<'_>) -> rusqlite::Result<Binding> {
    Ok(Binding {
        reference: ReferenceId {
            file: FileId(row.get(0)?),
            local: LocalId(row.get(1)?),
        },
        target: BindingTarget::Outside(json(row, 2)?),
        source: json(row, 3)?,
        revision: text(row, 4)?,
    })
}

/// Bindings come in one order whichever of them was given first.
fn sort(bindings: &mut [Binding]) {
    bindings.sort_by(|one, other| {
        (one.reference, &one.source, &one.target).cmp(&(
            other.reference,
            &other.source,
            &other.target,
        ))
    });
}
