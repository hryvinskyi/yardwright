//! Where the code is that an address names, in one snapshot.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_engine::{Engine, EngineError, NamedMember, stands_among_tests};
use yw_code_model::digest::{Digest, Digester};
use yw_code_model::facts::{DeclarationKind, FileFacts, FileModule};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Directory, RelativePath};
use yw_code_model::packages::Package;
use yw_code_model::reader::{
    Budget, DeclarationRow, FileId, GraphReader, ReadError, ReferenceRow, SourceFile, SymbolId,
    Used,
};
use yw_code_model::recent::Recent;

use crate::address::{Address, Lines};
use crate::found::{Doubt, Found, Gone, Ground, Lookup};
use crate::in_file::{MOST_TOLD, ReadFile, around, called};
use crate::paths::{Astray, Entry, Paths};
use crate::proof::{Level, Located, NoProof, Place, PlaceKind, that_it_exists};

/// How many declarations of one name are looked at.
const MOST_NAMED: usize = 200;

/// How many declarations and references the files have together that are kept between two questions.
const MOST_KEPT: usize = 400_000;

/// Looks addresses up in one snapshot for as long as the budget allows.
pub struct Resolver<'a, R: GraphReader + ?Sized> {
    pub(crate) graph: &'a R,
    budget: &'a dyn Budget,
    pub(crate) engine: Engine<'a, R>,
    paths: &'a Paths,
    pub(crate) packages: Arc<[Package]>,
    read: Recent<FileId, Arc<FileFacts>>,
}

/// One question, with what it asked for so far.
pub(crate) struct Asked<'q> {
    pub grounds: BTreeSet<Ground>,
    pub level: Option<Level>,
    pub package: Option<&'q str>,
}

/// Declarations that an address may mean.
struct Named {
    rows: Vec<DeclarationRow>,
    /// Whether there may be others.
    more: bool,
}

/// A file of the graph with what it says.
pub(crate) type WithFacts = (Arc<SourceFile>, Arc<FileFacts>);

/// Why a question ended before its answer.
pub(crate) enum Ended {
    /// The budget or a limit was reached.
    Unfinished,
    Failed(ReadError),
}

impl From<ReadError> for Ended {
    fn from(error: ReadError) -> Self {
        Self::Failed(error)
    }
}

impl From<EngineError> for Ended {
    fn from(error: EngineError) -> Self {
        match error {
            EngineError::Read(error) => Self::Failed(error),
            // The ids come from the same snapshot, so that none of the others is ever met here.
            EngineError::Stopped(_)
            | EngineError::NoSuchRepository
            | EngineError::RepositoryTwice
            | EngineError::NoSuchReference
            | EngineError::NoSuchDeclaration
            | EngineError::NoSuchFile(_)
            | EngineError::NoSuchPlace { .. }
            | EngineError::QuestionTooLong { .. }
            | EngineError::TooManyNames { .. }
            | EngineError::EmptyQuestion
            | EngineError::OutOfBounds { .. }
            | EngineError::Continuation(_)
            | EngineError::Encode(_) => Self::Unfinished,
        }
    }
}

impl<'a, R: GraphReader + ?Sized> Resolver<'a, R> {
    /// Looks addresses up in this graph, whose paths these are.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn new(graph: &'a R, paths: &'a Paths, budget: &'a dyn Budget) -> Result<Self, ReadError> {
        Ok(Self {
            graph,
            budget,
            engine: Engine::new(graph, budget),
            paths,
            packages: graph.packages()?,
            read: Recent::new(MOST_KEPT, |facts| {
                facts
                    .declarations
                    .len()
                    .saturating_add(facts.references.len())
            }),
        })
    }

    /// What stands for an address of which these are the possible readings, the likeliest first. The first of
    /// them that leads somewhere is the one that is meant. `package` is the name of the package whose text
    /// has it, and without a level the usual one for the place is meant.
    ///
    /// # Errors
    /// [`ReadError`] when the graph cannot be read.
    pub fn look_up(
        &self,
        readings: &[Address],
        package: Option<&str>,
        level: Option<Level>,
    ) -> Result<Lookup, ReadError> {
        let mut asked = Asked {
            grounds: BTreeSet::new(),
            level,
            package,
        };
        let mut best = Found::Nothing;
        let bare: Vec<Address> = readings.iter().filter_map(without_signs).collect();
        for reading in readings.iter().chain(&bare) {
            let found = match self.read(reading, &mut asked) {
                Ok(found) => found,
                Err(Ended::Unfinished) => Found::Unsure(Doubt::NotFinished),
                Err(Ended::Failed(error)) => return Err(error),
            };
            if weight(&found) > weight(&best) {
                best = found;
            }
            if matches!(best, Found::Here(_)) {
                break;
            }
        }
        Ok(Lookup {
            found: best,
            grounds: asked.grounds,
        })
    }

    fn read(&self, reading: &Address, asked: &mut Asked<'_>) -> Result<Found, Ended> {
        if self.budget.stop().is_some() {
            return Err(Ended::Unfinished);
        }
        match reading {
            Address::File { path, lines } => self.file(path, *lines, asked),
            Address::InFile { path, symbol } => self.in_file(path, symbol, asked),
            Address::Symbol(names) => self.symbol(names, asked),
        }
    }

    fn led(&self, path: &str, asked: &mut Asked<'_>) -> Result<Vec<Entry>, Astray> {
        let directory = asked.package.and_then(|package| {
            asked.grounds.insert(Ground::Code(Used::Packages));
            self.directory_of(package)
        });
        self.paths.find(path, directory, &mut asked.grounds)
    }

    /// The directory of the only package of this name.
    fn directory_of(&self, name: &str) -> Option<&Directory> {
        let mut named = self.packages.iter().filter(|package| package.name == name);
        let only = named.next()?;
        named
            .all(|other| other.directory == only.directory)
            .then_some(&only.directory)
    }

    fn file(
        &self,
        path: &str,
        lines: Option<Lines>,
        asked: &mut Asked<'_>,
    ) -> Result<Found, Ended> {
        let entries = match self.led(path, asked) {
            Ok(entries) => entries,
            Err(astray) => return Ok(not_there(astray, lines.is_some())),
        };
        let [entry] = entries.as_slice() else {
            return Ok(several_paths(&entries));
        };
        match entry {
            Entry::File(path) => self.whole(path, lines, asked),
            Entry::Directory(_) if lines.is_some() => Ok(Found::Gone(Gone::NoFile)),
            Entry::Directory(path) => {
                let kind = PlaceKind::Directory;
                let level = asked.level.unwrap_or_else(|| kind.usual_level());
                Ok(Found::Here(Located {
                    place: Place {
                        path: path.clone(),
                        symbol: None,
                        kind,
                        lines: None,
                    },
                    files: None,
                    proof: match level {
                        Level::Exists => Ok(that_it_exists(kind)),
                        Level::Text | Level::Signature | Level::Definition | Level::Behaviour => {
                            Err(NoProof::NoSuchLevel)
                        }
                    },
                }))
            }
        }
    }

    fn whole(
        &self,
        path: &RelativePath,
        lines: Option<Lines>,
        asked: &mut Asked<'_>,
    ) -> Result<Found, Ended> {
        let Some((file, facts)) = self.facts(path, asked)? else {
            return Ok(Found::Unsure(Doubt::NotInGraph));
        };
        Ok(Found::Here(
            read_file(&file, &facts).whole(lines, asked.level),
        ))
    }

    /// The facts of a file; none when the graph only names it.
    pub(crate) fn facts(
        &self,
        path: &RelativePath,
        asked: &mut Asked<'_>,
    ) -> Result<Option<WithFacts>, Ended> {
        if !self.paths.is_read(path) {
            return Ok(None);
        }
        asked.grounds.insert(Ground::Code(Used::File(path.clone())));
        let Some(row) = self.graph.file(path)? else {
            return Ok(None);
        };
        let facts = self.facts_of(row.file.id)?;
        Ok(Some((row.file, facts)))
    }

    pub(crate) fn facts_of(&self, file: FileId) -> Result<Arc<FileFacts>, Ended> {
        Ok(self.read.or_read(file, || {
            let facts = self.graph.facts(file)?;
            facts.ok_or(ReadError::Gone)
        })?)
    }

    fn in_file(&self, path: &str, names: &[String], asked: &mut Asked<'_>) -> Result<Found, Ended> {
        let entries = match self.led(path, asked) {
            Ok(entries) => entries,
            Err(astray) => return Ok(not_there(astray, true)),
        };
        if entries.len() > MOST_TOLD {
            return Ok(several_paths(&entries));
        }
        // Of several files that the path may mean, the one that has the symbol is meant.
        let mut found = Vec::new();
        for entry in &entries {
            let Entry::File(path) = entry else {
                continue;
            };
            let one = match self.facts(path, asked)? {
                Some((file, facts)) => self.named_in(&file, &facts, names, asked)?,
                None => Found::Unsure(Doubt::NotInGraph),
            };
            found.push(one);
        }
        Ok(one_of(found).unwrap_or(Found::Gone(Gone::NoFile)))
    }

    fn named_in(
        &self,
        file: &Arc<SourceFile>,
        facts: &FileFacts,
        names: &[String],
        asked: &mut Asked<'_>,
    ) -> Result<Found, Ended> {
        let found = read_file(file, facts).symbol(names, asked.level);
        let (Found::Gone(_), Some((own, outer))) = (&found, names.split_last()) else {
            return Ok(found);
        };
        let holders = called(facts, outer);
        let [holder] = holders.as_slice() else {
            return Ok(found);
        };
        let holder = SymbolId {
            file: file.id,
            local: holder.id,
        };
        self.member(holder, own, asked)
    }

    /// The member that a type has under a name, whoever declares it.
    fn member(&self, of: SymbolId, name: &str, asked: &mut Asked<'_>) -> Result<Found, Ended> {
        let NamedMember { rows, gaps, used } = self.engine.member_named(of, name)?;
        let found = match (rows.as_slice(), gaps.first()) {
            ([one], None) => {
                let mut located = self.located(one, asked)?;
                if one.file.id != of.file
                    && let Found::Here(located) = &mut located
                {
                    located.files = Some(self.digest_of(&used)?);
                }
                located
            }
            ([], _)
                if gaps
                    .iter()
                    .all(|gap| gap.reason == GapReason::MemberNotHere) =>
            {
                Found::Gone(Gone::NoSymbol)
            }
            ([] | [_], Some(gap)) => Found::Unsure(Doubt::Unproven(gap.reason)),
            (several, _) => several_rows(&several.iter().collect::<Vec<_>>(), false),
        };
        asked.grounds.extend(used.into_iter().map(Ground::Code));
        Ok(found)
    }

    /// The digest of all files that an answer rests on.
    fn digest_of(&self, used: &BTreeSet<Used>) -> Result<Digest, Ended> {
        let mut digester = Digester::new();
        for used in used {
            let Used::File(path) = used else {
                continue;
            };
            digester.part(path.as_str().as_bytes());
            if let Some(row) = self.graph.file(path)? {
                digester.part(row.file.content.as_bytes());
            }
        }
        Ok(digester.finish())
    }

    fn located(&self, row: &DeclarationRow, asked: &mut Asked<'_>) -> Result<Found, Ended> {
        let Some((file, facts)) = self.facts(&row.file.path, asked)? else {
            return Ok(Found::Unsure(Doubt::NotInGraph));
        };
        let located = read_file(&file, &facts).located(&row.declaration, asked.level);
        Ok(Found::Here(located))
    }

    fn symbol(&self, names: &[String], asked: &mut Asked<'_>) -> Result<Found, Ended> {
        let Some((own, outer)) = names.split_last() else {
            return Ok(Found::Nothing);
        };
        let named = self.named(own, outer, asked)?;
        if outer.is_empty() {
            return self.by_one_word(&named, asked);
        }
        if !named.rows.is_empty() {
            return self.only(&named, asked);
        }
        let Some((holder, above)) = outer.split_last() else {
            return Ok(Found::Nothing);
        };
        let mut types = self.named(holder, above, asked)?;
        types.rows.retain(|row| has_members(row.declaration.kind));
        match types.rows.as_slice() {
            [] => Ok(Found::Nothing),
            [one] if !types.more => {
                let found = self.member(one.id(), own, asked)?;
                if matches!(found, Found::Gone(_)) && self.is_of_a_library(own, asked)? {
                    return Ok(Found::Unsure(Doubt::Unproven(GapReason::ExternalPackage)));
                }
                Ok(found)
            }
            several if several.len() > MOST_TOLD || types.more => Ok(several_rows(
                &several.iter().collect::<Vec<_>>(),
                types.more,
            )),
            several => {
                let mut found = Vec::new();
                for one in several {
                    found.push(self.member(one.id(), own, asked)?);
                }
                Ok(one_of(found).unwrap_or(Found::Nothing))
            }
        }
    }

    /// Whether the code uses a name that it declares nowhere, tests apart. Such a member is that of a library,
    /// and a type of the library may be called as one that is here.
    fn is_of_a_library(&self, name: &str, asked: &mut Asked<'_>) -> Result<bool, Ended> {
        asked.grounds.extend([
            Ground::Code(Used::Name(name.to_owned())),
            Ground::Code(Used::Packages),
            Ground::Called(name.to_owned()),
        ]);
        let declared = self.graph.declarations_named(name, MOST_NAMED)?;
        if declared.more || !declared.rows.iter().all(|row| self.is_for_tests(row)) {
            return Ok(false);
        }
        let used = self.graph.references_named(name, None, MOST_NAMED)?;
        let is_in_tests = |row: &ReferenceRow| stands_among_tests(&self.packages, &row.file.path);
        Ok(used.more || !used.rows.iter().all(is_in_tests))
    }

    pub(crate) fn is_for_tests(&self, row: &DeclarationRow) -> bool {
        row.declaration.test || stands_among_tests(&self.packages, &row.file.path)
    }

    /// The declarations of a name that stand in what these names call, those for tests only where there are
    /// no others.
    fn named(&self, own: &str, outer: &[String], asked: &mut Asked<'_>) -> Result<Named, Ended> {
        asked
            .grounds
            .insert(Ground::Code(Used::Name(own.to_owned())));
        let page = self.graph.declarations_named(own, MOST_NAMED)?;
        let mut rows = Vec::new();
        for row in page.rows {
            if row.declaration.kind != DeclarationKind::Implementation
                && self.stands_in(&row, outer)?
            {
                rows.push(row);
            }
        }
        if !rows.iter().all(|row| self.is_for_tests(row)) {
            rows.retain(|row| !self.is_for_tests(row));
        }
        Ok(Named {
            rows,
            more: page.more,
        })
    }

    fn stands_in(&self, row: &DeclarationRow, outer: &[String]) -> Result<bool, Ended> {
        if outer.is_empty() {
            return Ok(true);
        }
        let module = match &row.file.module {
            FileModule::Tree(module) | FileModule::Named(module) => module,
        };
        // Most declarations of a common name stand in something else, and their files need not be read.
        let may_stand_in = |name: &String| row.qualified.contains(name) || module.contains(name);
        if !outer.iter().all(may_stand_in) {
            return Ok(false);
        }
        let facts = self.facts_of(row.file.id)?;
        let mut names: Vec<&str> = module.iter().map(String::as_str).collect();
        names.extend(around(&facts, &row.declaration));
        Ok(names.ends_with(&outer.iter().map(String::as_str).collect::<Vec<_>>()))
    }

    /// What a single word means. It is no name of a member, which nobody could tell from the same word for a
    /// setting or a column. Where several things are called so, the word is taken for a name of code only when
    /// a type is among them.
    fn by_one_word(&self, named: &Named, asked: &mut Asked<'_>) -> Result<Found, Ended> {
        let free = |row: &&DeclarationRow| row.declaration.container.is_none();
        let free: Vec<&DeclarationRow> = named.rows.iter().filter(free).collect();
        match free.as_slice() {
            [one] if !named.more => self.located(one, asked),
            several if several.iter().any(|row| has_members(row.declaration.kind)) => {
                Ok(several_rows(several, named.more))
            }
            _ => Ok(Found::Nothing),
        }
    }

    /// The declaration that is meant where a type is meant before a member of the same name.
    fn only(&self, named: &Named, asked: &mut Asked<'_>) -> Result<Found, Ended> {
        let free = |row: &&DeclarationRow| row.declaration.container.is_none();
        let free: Vec<&DeclarationRow> = named.rows.iter().filter(free).collect();
        let meant = if free.is_empty() {
            named.rows.iter().collect()
        } else {
            free
        };
        match meant.as_slice() {
            [one] if !named.more => self.located(one, asked),
            several => Ok(several_rows(several, named.more)),
        }
    }
}

/// The same address without the `$` that some languages write before the names of variables and not where a
/// member is declared. None where there is no such sign, and for a single word, which may be a variable.
fn without_signs(address: &Address) -> Option<Address> {
    let bare = |names: &[String]| {
        let bare = |name: &String| name.trim_start_matches('$').to_owned();
        let has_sign = names.iter().any(|name| name.starts_with('$'));
        has_sign.then(|| names.iter().map(bare).collect::<Vec<_>>())
    };
    match address {
        Address::File { .. } => None,
        Address::InFile { path, symbol } => bare(symbol).map(|symbol| Address::InFile {
            path: path.clone(),
            symbol,
        }),
        Address::Symbol(names) if names.len() > 1 => bare(names).map(Address::Symbol),
        Address::Symbol(_) => None,
    }
}

pub(crate) fn read_file<'f>(file: &'f SourceFile, facts: &'f FileFacts) -> ReadFile<'f> {
    ReadFile {
        path: &file.path,
        content: file.content,
        facts,
        text: None,
    }
}

/// How much an answer says. Of two readings of one address the one that says more is meant.
const fn weight(found: &Found) -> u8 {
    match found {
        Found::Here(_) => 4,
        Found::Unsure(Doubt::Several { .. } | Doubt::Unproven(_) | Doubt::NotFinished) => 3,
        Found::Gone(_) => 2,
        Found::Unsure(Doubt::NotInGraph | Doubt::Unread) => 1,
        Found::Nothing => 0,
    }
}

fn not_there(astray: Astray, is_surely_a_path: bool) -> Found {
    match astray {
        Astray::OtherCase(right) => Found::Gone(Gone::LetterCase {
            right: right.into(),
        }),
        Astray::NotInGraph => Found::Unsure(Doubt::NotInGraph),
        Astray::NoFile => Found::Gone(Gone::NoFile),
        Astray::Nowhere if is_surely_a_path => Found::Gone(Gone::NoFile),
        Astray::Nowhere => Found::Nothing,
    }
}

/// The only one of several answers that leads somewhere, or else the one that says most.
fn one_of(found: Vec<Found>) -> Option<Found> {
    let (here, mut others): (Vec<_>, Vec<_>) = found.into_iter().partition(|one| weight(one) == 4);
    let mut places: Vec<Place> = Vec::new();
    for one in &here {
        if let Found::Here(located) = one
            && !places.contains(&located.place)
        {
            places.push(located.place.clone());
        }
    }
    if places.len() > 1 {
        return Some(Found::Unsure(Doubt::Several {
            places,
            more: false,
        }));
    }
    others.sort_by_key(weight);
    here.into_iter().next().or_else(|| others.pop())
}

fn several_paths(entries: &[Entry]) -> Found {
    let place = |entry: &Entry| Place {
        path: entry.path().clone(),
        symbol: None,
        kind: match entry {
            Entry::File(_) => PlaceKind::File,
            Entry::Directory(_) => PlaceKind::Directory,
        },
        lines: None,
    };
    Found::Unsure(Doubt::Several {
        places: entries.iter().take(MOST_TOLD).map(place).collect(),
        more: entries.len() > MOST_TOLD,
    })
}

fn several_rows(rows: &[&DeclarationRow], more: bool) -> Found {
    let place = |row: &&DeclarationRow| {
        let line = row.declaration.site.place.line;
        Place {
            path: row.file.path.clone(),
            symbol: Some(row.qualified.clone()),
            kind: PlaceKind::Code(row.declaration.kind),
            lines: Some(Lines {
                first: line,
                last: line,
            }),
        }
    };
    Found::Unsure(Doubt::Several {
        places: rows.iter().take(MOST_TOLD).map(place).collect(),
        more: more || rows.len() > MOST_TOLD,
    })
}

const fn has_members(kind: DeclarationKind) -> bool {
    match kind {
        DeclarationKind::Type
        | DeclarationKind::Interface
        | DeclarationKind::Trait
        | DeclarationKind::Enum => true,
        DeclarationKind::Function
        | DeclarationKind::Method
        | DeclarationKind::Field
        | DeclarationKind::Constant
        | DeclarationKind::Variant
        | DeclarationKind::Alias
        | DeclarationKind::Module
        | DeclarationKind::Implementation
        | DeclarationKind::Other => false,
    }
}
