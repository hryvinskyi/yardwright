//! The rows that are made of the facts of a file.

use rusqlite::{Connection, params};
use yw_code_model::digest::Digest;
use yw_code_model::facts::{Declaration, DeclarationKind, FileFacts, Import};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::place::Span;

use crate::codec::Hash;
use crate::lean::{LeanDeclaration, LeanReference};
use crate::touched::names_of;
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
    references: Vec<ReferenceRow>,
    /// In the order in which they stand in the file.
    imports: Vec<String>,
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
    json: String,
    /// The words of its name, those of the names that hold it, and that of its kind.
    words: (String, String, &'static str),
}

struct ReferenceRow {
    local: u32,
    source: Option<u32>,
    span: Span,
    name: String,
    json: String,
}

struct GapRow {
    start: Option<u32>,
    end: Option<u32>,
    json: String,
}

impl Rows {
    /// Makes the rows of facts that were checked.
    pub(crate) fn of(facts: &FileFacts) -> serde_json::Result<Self> {
        let mut leads = Vec::new();
        let declarations = facts
            .declarations
            .iter()
            .map(|declaration| DeclarationRow::of(facts, declaration, &mut leads))
            .collect::<serde_json::Result<_>>()?;
        let references = facts.references.iter().map(|reference| {
            Ok(ReferenceRow {
                local: reference.id.0,
                source: reference.source.map(|source| source.0),
                span: reference.site.span,
                name: reference.name.clone(),
                json: serde_json::to_string(&LeanReference::of(reference))?,
            })
        });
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
            references: references.collect::<serde_json::Result<_>>()?,
            imports: imports(facts, &mut leads)?,
            gaps: gaps.collect::<serde_json::Result<_>>()?,
            leads,
        };
        let words = facts.words.iter();
        rows.leads
            .extend(words.map(|word| (Lead::Mention, word.clone(), 0)));
        Ok(rows)
    }

    /// Writes them for the facts of an id.
    pub(crate) fn write(&self, db: &Connection, id: i64, shelf: i64) -> rusqlite::Result<()> {
        db.prepare_cached("INSERT INTO outlines VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?
            .execute(params![
                id,
                shelf,
                self.module,
                self.whole,
                self.children,
                self.lines,
                self.language,
                self.grammar
            ])?;
        self.write_declarations(db, id, shelf)?;
        let mut insert = db.prepare_cached(
            "INSERT INTO refs (facts, local, shelf, source, start, end, name, reference)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for row in &self.references {
            insert.execute(params![
                id,
                row.local,
                shelf,
                row.source,
                row.span.start,
                row.span.end,
                row.name,
                row.json
            ])?;
        }
        let mut insert = db.prepare_cached("INSERT INTO imports VALUES (?1, ?2, ?3)")?;
        for (place, import) in (0_u32..).zip(&self.imports) {
            insert.execute(params![id, place, import])?;
        }
        let mut insert = db.prepare_cached("INSERT INTO gaps VALUES (?1, ?2, ?3, ?4, ?5)")?;
        for (place, row) in (0_u32..).zip(&self.gaps) {
            insert.execute(params![id, place, row.start, row.end, row.json])?;
        }
        // Two candidates of one path may share their names.
        let mut insert =
            db.prepare_cached("INSERT OR IGNORE INTO leads VALUES (?1, ?2, ?3, ?4, ?5)")?;
        for (lead, name, place) in &self.leads {
            insert.execute(params![shelf, lead.code(), name, id, place])?;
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
                row.json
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
            json: serde_json::to_string(&LeanDeclaration::of(declaration))?,
            words: (
                words_of(&declaration.name),
                holders,
                declaration.kind.words(),
            ),
            qualified,
        })
    }
}

fn imports(
    facts: &FileFacts,
    leads: &mut Vec<(Lead, String, u32)>,
) -> serde_json::Result<Vec<String>> {
    let mut imports: Vec<&Import> = facts.imports.iter().collect();
    imports.sort_by_key(|import| import.site.span.start);
    let mut rows = Vec::with_capacity(imports.len());
    for (place, import) in (0..).zip(imports) {
        rows.push(serde_json::to_string(import)?);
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
