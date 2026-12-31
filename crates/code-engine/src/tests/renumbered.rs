//! A graph whose files have other ids, as in a store that read them in another order.

use std::sync::Arc;

use yw_code_model::facts::{FileFacts, FileModule, Import, Local, Skeleton};
use yw_code_model::fakes::MemoryGraph;
use yw_code_model::gaps::Gap;
use yw_code_model::interfaces::InterfaceFact;
use yw_code_model::names::RelativePath;
use yw_code_model::packages::Package;
use yw_code_model::reader::{
    Binding, Coverage, DeclarationRow, FileId, FileRow, GapScope, GraphReader, ImportRow, Moved,
    Observation, Page, Programs, ReadError, ReferenceId, ReferenceRow, Resolution, SourceFile,
    SymbolId,
};
use yw_code_model::snapshot::Version;

/// More rows than a small program has.
const ALL: usize = 100_000;

/// The same graph with the ids of its files the other way round. It keeps no resolution.
pub struct Renumbered(pub MemoryGraph);

/// Another id of the same file; asked twice it gives the first one.
fn turned(id: FileId) -> FileId {
    FileId(1_000 - id.0)
}

fn symbol(id: SymbolId) -> SymbolId {
    SymbolId {
        file: turned(id.file),
        ..id
    }
}

fn reference(id: ReferenceId) -> ReferenceId {
    ReferenceId {
        file: turned(id.file),
        ..id
    }
}

fn file(file: &Arc<SourceFile>) -> Arc<SourceFile> {
    Arc::new(SourceFile {
        id: turned(file.id),
        ..SourceFile::clone(file)
    })
}

fn row(row: FileRow) -> FileRow {
    FileRow {
        file: file(&row.file),
        ..row
    }
}

fn declaration(row: DeclarationRow) -> DeclarationRow {
    DeclarationRow {
        file: file(&row.file),
        ..row
    }
}

fn used(row: ReferenceRow) -> ReferenceRow {
    ReferenceRow {
        file: file(&row.file),
        ..row
    }
}

fn import(row: ImportRow) -> ImportRow {
    ImportRow {
        file: file(&row.file),
        ..row
    }
}

fn declarations(rows: Vec<DeclarationRow>) -> Vec<DeclarationRow> {
    let mut rows: Vec<DeclarationRow> = rows.into_iter().map(declaration).collect();
    rows.sort_by_key(DeclarationRow::id);
    rows
}

fn uses(rows: Page<ReferenceRow>, after: Option<ReferenceId>, most: usize) -> Page<ReferenceRow> {
    let mut rows: Vec<ReferenceRow> = rows.rows.into_iter().map(used).collect();
    rows.sort_by_key(ReferenceRow::id);
    Page::first(rows.into_iter().filter(|row| Some(row.id()) > after), most)
}

impl GraphReader for Renumbered {
    fn version(&self) -> &Version {
        self.0.version()
    }

    fn programs(&self) -> Result<Arc<Programs>, ReadError> {
        self.0.programs()
    }

    fn coverage(&self) -> Result<Coverage, ReadError> {
        self.0.coverage()
    }

    fn packages(&self) -> Result<Arc<[Package]>, ReadError> {
        self.0.packages()
    }

    fn interfaces(&self) -> Result<Arc<[InterfaceFact]>, ReadError> {
        self.0.interfaces()
    }

    fn file(&self, path: &RelativePath) -> Result<Option<FileRow>, ReadError> {
        Ok(self.0.file(path)?.map(row))
    }

    fn facts(&self, file: FileId) -> Result<Option<Arc<FileFacts>>, ReadError> {
        self.0.facts(turned(file))
    }

    fn skeleton(&self, file: FileId) -> Result<Option<Arc<Skeleton>>, ReadError> {
        self.0.skeleton(turned(file))
    }

    fn files(&self, after: Option<&RelativePath>, most: usize) -> Result<Page<FileRow>, ReadError> {
        let page = self.0.files(after, most)?;
        Ok(Page {
            rows: page.rows.into_iter().map(row).collect(),
            more: page.more,
        })
    }

    fn files_of(&self, module: &FileModule) -> Result<Vec<FileRow>, ReadError> {
        Ok(self.0.files_of(module)?.into_iter().map(row).collect())
    }

    fn declarations_named(
        &self,
        name: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError> {
        let rows = self.0.declarations_named(name, ALL)?.rows;
        Ok(Page::first(declarations(rows), most))
    }

    fn declarations_starting(
        &self,
        prefix: &str,
        most: usize,
    ) -> Result<Page<DeclarationRow>, ReadError> {
        let rows = self.0.declarations_starting(prefix, ALL)?.rows;
        Ok(Page::first(declarations(rows), most))
    }

    fn declaration(&self, id: SymbolId) -> Result<Option<DeclarationRow>, ReadError> {
        Ok(self.0.declaration(symbol(id))?.map(declaration))
    }

    fn declaration_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<DeclarationRow>, ReadError> {
        Ok(self.0.declaration_at(path, offset)?.map(declaration))
    }

    fn members(&self, container: SymbolId) -> Result<Vec<DeclarationRow>, ReadError> {
        Ok(declarations(self.0.members(symbol(container))?))
    }

    fn implementations_of(&self, type_or_contract: &str) -> Result<Vec<DeclarationRow>, ReadError> {
        Ok(declarations(self.0.implementations_of(type_or_contract)?))
    }

    fn subtypes_of(&self, name: &str) -> Result<Vec<DeclarationRow>, ReadError> {
        Ok(declarations(self.0.subtypes_of(name)?))
    }

    fn imports(&self, file: FileId) -> Result<Arc<[Import]>, ReadError> {
        self.0.imports(turned(file))
    }

    fn imports_from(&self, first: &str, most: usize) -> Result<Page<ImportRow>, ReadError> {
        let page = self.0.imports_from(first, most)?;
        Ok(Page {
            rows: page.rows.into_iter().map(import).collect(),
            more: page.more,
        })
    }

    fn reference(&self, id: ReferenceId) -> Result<Option<ReferenceRow>, ReadError> {
        Ok(self.0.reference(reference(id))?.map(used))
    }

    fn references_named(
        &self,
        name: &str,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError> {
        Ok(uses(self.0.references_named(name, None, ALL)?, after, most))
    }

    fn references_from(
        &self,
        source: SymbolId,
        after: Option<ReferenceId>,
        most: usize,
    ) -> Result<Page<ReferenceRow>, ReadError> {
        let rows = self.0.references_from(symbol(source), None, ALL)?;
        Ok(uses(rows, after, most))
    }

    fn reference_at(
        &self,
        path: &RelativePath,
        offset: u32,
    ) -> Result<Option<ReferenceRow>, ReadError> {
        Ok(self.0.reference_at(path, offset)?.map(used))
    }

    fn local_at(&self, path: &RelativePath, offset: u32) -> Result<Option<Local>, ReadError> {
        self.0.local_at(path, offset)
    }

    fn aliases_of(&self, name: &str) -> Result<Vec<ImportRow>, ReadError> {
        Ok(self.0.aliases_of(name)?.into_iter().map(import).collect())
    }

    fn bindings_from(&self, _: ReferenceId) -> Result<Vec<Binding>, ReadError> {
        Ok(Vec::new())
    }

    fn moved(&self, _: ReferenceId) -> Result<Option<Moved>, ReadError> {
        Ok(None)
    }

    fn bindings_to(
        &self,
        _: SymbolId,
        _: Option<ReferenceId>,
        _: usize,
    ) -> Result<Page<Binding>, ReadError> {
        Ok(Page::first([], 0))
    }

    fn gaps(&self, scope: GapScope, most: usize) -> Result<Vec<Gap>, ReadError> {
        let scope = match scope {
            GapScope::Declaration(id) => GapScope::Declaration(symbol(id)),
            other => other,
        };
        self.0.gaps(scope, most)
    }

    fn mentions(&self, name: &str, most: usize) -> Result<Page<RelativePath>, ReadError> {
        self.0.mentions(name, most)
    }

    fn wordless(&self) -> Result<Vec<RelativePath>, ReadError> {
        self.0.wordless()
    }

    fn search(
        &self,
        words: &[String],
        most: usize,
    ) -> Result<Vec<(DeclarationRow, f64)>, ReadError> {
        let mut rows: Vec<(DeclarationRow, f64)> = self
            .0
            .search(words, ALL)?
            .into_iter()
            .map(|(row, weight)| (declaration(row), weight))
            .collect();
        rows.sort_by(|(one, weight), (other, than)| {
            than.total_cmp(weight).then(one.id().cmp(&other.id()))
        });
        rows.truncate(most);
        Ok(rows)
    }

    fn observations(&self, target: SymbolId, most: usize) -> Result<Vec<Observation>, ReadError> {
        self.0.observations(symbol(target), most)
    }

    fn resolved(&self, _: ReferenceId) -> Result<Option<Resolution>, ReadError> {
        Ok(None)
    }

    fn keep(&self, _: &Resolution) -> Result<(), ReadError> {
        Ok(())
    }
}
