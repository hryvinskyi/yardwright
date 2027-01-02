//! The rows that are made of the facts of a file.

use std::collections::BTreeMap;
use std::io;

use rusqlite::{Connection, params};
use yw_code_model::digest::Digest;
use yw_code_model::facts::{Declaration, DeclarationKind, FileFacts, Import, LocalId, Reference};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::place::Span;
use yw_code_model::touched::names_of;

use crate::blocks::{Block, blocks};
use crate::codec::Hash;
use crate::lean::{LeanDeclaration, LeanImport};
use crate::numbers;
use crate::squeezed::squeeze;
use crate::words::{shelf_word, words_of};

/// What a row of `leads` leads to, and by which names.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Lead {
    /// An implementation, by the names of its type and of its contract.
    Implementation,
    /// A declaration, by the names of its supertypes.
    Subtype,
    /// An import, by the names of what it gives another name.
    Alias,
    /// An import, by what its path begins with.
    Beginning,
    /// The file itself, by the identifiers that no reference covers.
    Mention,
    /// The file itself, by the empty name, when it has such identifiers and they are not known here.
    Wordless,
}

impl Lead {
    /// The number that stands for it in the table.
    pub(crate) const fn code(self) -> u32 {
        match self {
            Self::Implementation => 1,
            Self::Subtype => 2,
            Self::Alias => 3,
            Self::Beginning => 4,
            Self::Mention => 5,
            Self::Wordless => 6,
        }
    }
}

/// Everything that is written of the facts of one file beside their text. Making it takes no
/// database.
pub(crate) struct Rows {
    module: String,
    /// Whether the grammar read the whole file.
    whole: bool,
    children: Option<String>,
    lines: String,
    language: String,
    grammar: String,
    declarations: Vec<DeclarationRow>,
    /// How many references there are.
    count: usize,
    blocks: Vec<Block>,
    /// The references of each name.
    uses: Vec<(String, Vec<u8>)>,
    runs: Vec<Run>,
    /// In the order in which they stand in the file.
    imports: Vec<Vec<u8>>,
    gaps: Vec<GapRow>,
    leads: Vec<(Lead, String, u32)>,
}

struct DeclarationRow {
    local: u32,
    container: Option<u32>,
    span: Span,
    name: String,
    qualified: String,
    signature: Digest,
    body: Digest,
    lean: Vec<u8>,
    /// The words of its name, those of the names that hold it, and that of its kind.
    words: (String, String, &'static str),
}

/// References of one declaration that stand behind each other.
struct Run {
    source: LocalId,
    first: LocalId,
    last: LocalId,
}

struct GapRow {
    start: Option<u32>,
    end: Option<u32>,
    json: String,
}

impl Rows {
    /// Makes the rows of facts that were checked.
    pub(crate) fn of(facts: &FileFacts) -> io::Result<Self> {
        let mut leads = Vec::new();
        let declarations = facts
            .declarations
            .iter()
            .map(|declaration| DeclarationRow::of(facts, declaration, &mut leads))
            .collect::<serde_json::Result<_>>()?;
        let gaps = facts.gaps.iter().map(|gap| {
            let (start, end) = ends(gap);
            Ok(GapRow {
                start,
                end,
                json: serde_json::to_string(gap)?,
            })
        });
        let children = (!facts.children.is_empty())
            .then(|| serde_json::to_string(&facts.children))
            .transpose()?;
        let mut rows = Self {
            module: serde_json::to_string(&facts.module)?,
            whole: facts
                .gaps
                .iter()
                .all(|gap| gap.reason != GapReason::GrammarError),
            children,
            lines: serde_json::to_string(&facts.lines)?,
            language: facts.language.as_str().to_owned(),
            grammar: facts.grammar.0.clone(),
            declarations,
            count: facts.references.len(),
            blocks: blocks(&facts.references)?,
            uses: uses(&facts.references),
            runs: runs(&facts.references),
            imports: imports(facts, &mut leads)?,
            gaps: gaps.collect::<serde_json::Result<_>>()?,
            leads,
        };
        let words = facts.words.iter();
        rows.leads
            .extend(words.map(|word| (Lead::Mention, word.clone(), 0)));
        if facts.lacks_words() {
            rows.leads.push((Lead::Wordless, String::new(), 0));
        }
        Ok(rows)
    }

    /// Writes them for the facts of an id.
    pub(crate) fn write(&self, db: &Connection, id: i64, shelf: i64) -> rusqlite::Result<()> {
        let first = self.write_blocks(db, id)?;
        db.prepare_cached("INSERT INTO outlines VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)")?
            .execute(params![
                id,
                shelf,
                self.count,
                first,
                self.module,
                self.whole,
                self.children,
                self.lines,
                self.language,
                self.grammar
            ])?;
        self.write_declarations(db, id, shelf)?;
        self.write_references(db, id, shelf)?;
        let mut insert = db.prepare_cached("INSERT INTO imports VALUES (?1, ?2, ?3)")?;
        for (place, import) in (0_u32..).zip(&self.imports) {
            insert.execute(params![id, place, import])?;
        }
        let mut insert = db.prepare_cached("INSERT INTO gaps VALUES (?1, ?2, ?3, ?4, ?5)")?;
        for (place, row) in (0_u32..).zip(&self.gaps) {
            insert.execute(params![id, place, row.start, row.end, row.json])?;
        }
        self.write_leads(db, id, shelf)
    }

    /// Adds the words of a file to facts that came without them. The same facts were made of the same
    /// text, so the words are theirs too.
    pub(crate) fn complete(&self, db: &Connection, id: i64, shelf: i64) -> rusqlite::Result<()> {
        let is_wordless = |(lead, ..): &(Lead, String, u32)| matches!(lead, Lead::Wordless);
        if self.leads.iter().any(is_wordless) {
            return Ok(());
        }
        let completed = db
            .prepare_cached(
                "DELETE FROM leads WHERE shelf = ?1 AND role = ?2 AND name = '' AND facts = ?3",
            )?
            .execute(params![shelf, Lead::Wordless.code(), id])?;
        if completed > 0 {
            self.write_leads(db, id, shelf)?;
        }
        Ok(())
    }

    fn write_leads(&self, db: &Connection, id: i64, shelf: i64) -> rusqlite::Result<()> {
        // Two candidates of one path may share their names.
        let mut insert =
            db.prepare_cached("INSERT OR IGNORE INTO leads VALUES (?1, ?2, ?3, ?4, ?5)")?;
        for (lead, name, place) in &self.leads {
            insert.execute(params![shelf, lead.code(), name, id, place])?;
        }
        Ok(())
    }

    /// Writes the blocks of references under ids that follow each other, and gives the first of them.
    fn write_blocks(&self, db: &Connection, id: i64) -> rusqlite::Result<Option<i64>> {
        let mut insert = db.prepare_cached(
            "INSERT INTO refs (id, facts, start, end, rows) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        let mut first = None;
        for (block, place) in self.blocks.iter().zip(0_i64..) {
            // SQLite gives the first one an id above all others.
            let own = first.map(|first: i64| first + place);
            insert.execute(params![own, id, block.start, block.end, block.rows])?;
            first = first.or(Some(db.last_insert_rowid()));
        }
        Ok(first)
    }

    fn write_references(&self, db: &Connection, id: i64, shelf: i64) -> rusqlite::Result<()> {
        let mut insert = db.prepare_cached("INSERT INTO uses VALUES (?1, ?2, ?3, ?4)")?;
        for (name, ids) in &self.uses {
            insert.execute(params![shelf, name, id, ids])?;
        }
        let mut insert = db.prepare_cached("INSERT INTO runs VALUES (?1, ?2, ?3, ?4)")?;
        for run in &self.runs {
            insert.execute(params![id, run.source.0, run.first.0, run.last.0])?;
        }
        Ok(())
    }

    fn write_declarations(&self, db: &Connection, id: i64, shelf: i64) -> rusqlite::Result<()> {
        let mut insert = db.prepare_cached(
            "INSERT INTO declarations (facts, local, shelf, container, start, end, name, qualified,
                    signature, body, declaration)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )?;
        let mut index = db.prepare_cached(
            "INSERT INTO words (rowid, shelf, name, holders, kind) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for row in &self.declarations {
            insert.execute(params![
                id,
                row.local,
                shelf,
                row.container,
                row.span.start,
                row.span.end,
                row.name,
                row.qualified,
                Hash(row.signature),
                Hash(row.body),
                row.lean
            ])?;
            let (name, holders, kind) = &row.words;
            index.execute(params![
                db.last_insert_rowid(),
                shelf_word(shelf),
                name,
                holders,
                kind
            ])?;
        }
        Ok(())
    }
}

impl DeclarationRow {
    fn of(
        facts: &FileFacts,
        declaration: &Declaration,
        leads: &mut Vec<(Lead, String, u32)>,
    ) -> serde_json::Result<Self> {
        let local = declaration.id;
        if declaration.kind == DeclarationKind::Implementation {
            let given = declaration.target.iter().chain(&declaration.contract);
            let names = given.flat_map(names_of);
            leads.extend(names.map(|name| (Lead::Implementation, name.to_owned(), local.0)));
        }
        let above = declaration.supertypes.iter();
        let names = above.flat_map(|above| names_of(&above.path));
        leads.extend(names.map(|name| (Lead::Subtype, name.to_owned(), local.0)));
        // Every declaration of checked facts has one.
        let qualified = facts.qualified(local).unwrap_or_default();
        let holders = qualified
            .strip_suffix(declaration.name.as_str())
            .unwrap_or(&qualified)
            .split(|letter: char| !letter.is_alphanumeric() && letter != '_')
            .filter(|holder| !holder.is_empty())
            .map(words_of)
            .collect::<Vec<_>>()
            .join(" ");
        Ok(Self {
            local: local.0,
            container: declaration.container.map(|container| container.0),
            span: declaration.site.span,
            name: declaration.name.clone(),
            signature: declaration.signature,
            body: declaration.body,
            lean: squeeze(&serde_json::to_vec(&LeanDeclaration::of(declaration))?),
            words: (
                words_of(&declaration.name),
                holders,
                declaration.kind.words(),
            ),
            qualified,
        })
    }
}

/// The references of each name, in the order of the names.
fn uses(references: &[Reference]) -> Vec<(String, Vec<u8>)> {
    let mut uses = BTreeMap::<&str, Vec<LocalId>>::new();
    for reference in references {
        uses.entry(&reference.name).or_default().push(reference.id);
    }
    uses.into_iter()
        .map(|(name, ids)| (name.to_owned(), numbers::of_ids(&ids)))
        .collect()
}

fn runs(references: &[Reference]) -> Vec<Run> {
    let of_one_source = references.chunk_by(|one, next| one.source == next.source);
    let run = |run: &[Reference]| {
        let (first, last) = (run.first()?, run.last()?);
        Some(Run {
            source: first.source?,
            first: first.id,
            last: last.id,
        })
    };
    of_one_source.filter_map(run).collect()
}

fn imports(
    facts: &FileFacts,
    leads: &mut Vec<(Lead, String, u32)>,
) -> serde_json::Result<Vec<Vec<u8>>> {
    let mut imports: Vec<&Import> = facts.imports.iter().collect();
    imports.sort_by_key(|import| import.site.span.start);
    let mut rows = Vec::with_capacity(imports.len());
    for (place, import) in (0..).zip(imports) {
        rows.push(squeeze(&serde_json::to_vec(&LeanImport::of(import))?));
        if let Some(own) = &import.name {
            let names = names_of(&import.path).into_iter();
            let others = names.filter(|name| name != own);
            leads.extend(others.map(|name| (Lead::Alias, name.to_owned(), place)));
        }
        let beginnings = import.path.beginnings();
        leads.extend(beginnings.map(|name| (Lead::Beginning, name.to_owned(), place)));
    }
    Ok(rows)
}

/// Where a gap starts and ends, if it is of a place.
pub(crate) fn ends(gap: &Gap) -> (Option<u32>, Option<u32>) {
    let span: Option<Span> = gap.site.map(|site| site.span);
    (span.map(|span| span.start), span.map(|span| span.end))
}
