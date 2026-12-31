//! From which definitions the answer to a question starts.

use std::collections::BTreeMap;
use std::sync::Arc;

use yw_code_model::answer::{Address, Found, FoundBy};
use yw_code_model::facts::{DeclarationKind, FileModule};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Directory, Language, RelativePath};
use yw_code_model::packages::Package;
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::{DeclarationRow, GraphReader, SourceFile, SymbolId};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::hidden::{is_unread, uncovered, unknown_words, unread};
use crate::modules::segments;
use crate::packages::own_packages;
use crate::places::{leads_out, nothing_stands};
use crate::question::{MOST_NAMES, Name, Question, Term};
use crate::wanted::Wanted;

/// The most definitions of one name, or of the names that begin alike, that are looked at.
const MOST_NAMED: usize = 20_000;

/// How many definitions a search by words is asked for, so that among those that fit equally well
/// the choice does not follow the order in which a graph keeps them. Where many tests fit better than
/// all others, it is asked for more.
const SEARCHED: [usize; 3] = [1000, 2000, 4000];

/// How many definitions are told that only likeness leads to.
pub const MOST_LIKELY: usize = 10;

/// How many of the files that may hide a definition are told.
const MOST_HIDING: usize = 20;

/// What stands for the own package at the beginning of a name in Rust.
const OWN_PACKAGE: &str = "crate";

/// Where the definitions come from that only likeness leads to. They count for a question that
/// names none.
#[derive(Debug, Clone, Copy)]
pub enum Likely<'a> {
    /// The engine looks for the words of the question in the names of definitions.
    Own,
    /// The caller looked for them. They are told in this order, and the engine looks for no others.
    Given {
        definitions: &'a [(SymbolId, FoundBy)],
        /// Whether the search that they come from ended before it had seen all.
        is_cut: bool,
    },
}

/// The definitions that the words of a question lead to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByWords {
    /// The best match first, those for tests last.
    pub definitions: Vec<SymbolId>,
    /// Whether the search ended before it had seen all that may stand before a test.
    pub is_cut: bool,
}

impl<'a> Likely<'a> {
    /// The definitions that the caller found.
    pub(crate) const fn given(self) -> &'a [(SymbolId, FoundBy)] {
        match self {
            Self::Own => &[],
            Self::Given { definitions, .. } => definitions,
        }
    }
}

/// Where an answer starts.
pub(crate) struct Start {
    pub row: Arc<DeclarationRow>,
    pub found_by: FoundBy,
    /// Whether it is what the question means. Of several that a name fits none is.
    pub is_meant: bool,
    /// Whether it is the only one that a name means, so that ways to it are looked for.
    pub is_alone: bool,
}

pub(crate) struct Starts {
    pub all: Vec<Start>,
    pub found: Found,
    pub gaps: Vec<Gap>,
    /// Whether there are more than were looked at.
    pub is_cut: bool,
}

#[derive(Default)]
struct Finds {
    rows: Vec<Arc<DeclarationRow>>,
    is_cut: bool,
    /// Whether something outside of the repository may be meant as well.
    is_disputed: bool,
    /// What is not known of the way to them.
    gaps: Vec<Gap>,
}

/// How well what stands before a name fits a definition; the greatest fits best.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// Something is left open, so that a longer part that fits is better.
    InPart {
        /// How many segments right before the name are those around the definition.
        segments: usize,
        /// Whether those before them name the package or the repository, and only what stands between
        /// the two is not said.
        is_whole: bool,
    },
    /// Every segment fits, and nothing stands between them. It does not matter whether a module has the
    /// name or the package: the name may mean either.
    Exact,
}

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// The definitions that a question names. What can only be a name is looked for first, then
    /// the words as names, and only then what is likely.
    pub fn starts(&self, question: &Question, likely: Likely<'_>) -> Result<Starts, EngineError> {
        let mut starts = Starts {
            all: Vec::new(),
            found: Found::No,
            gaps: Vec::new(),
            is_cut: false,
        };
        let mut lacking = Vec::new();
        let mut is_choice = false;
        for term in &question.terms {
            let mut finds = self.meant_by(term)?;
            if finds.rows.is_empty() && finds.gaps.is_empty() {
                lacking.push(term);
            }
            starts.gaps.append(&mut finds.gaps);
            let all_are_meant = matches!(term, Term::Name(name) if name.is_beginning);
            is_choice |= finds.is_disputed || (finds.rows.len() > 1 && !all_are_meant);
            let found_by = match term {
                Term::Place { .. } | Term::Definition { .. } => FoundBy::Address,
                Term::Name(_) => FoundBy::Name,
            };
            starts.add(finds, found_by, all_are_meant);
        }
        if starts.all.is_empty() {
            for finds in self.named_by_words(question)? {
                is_choice |= finds.rows.len() > 1;
                starts.add(finds, FoundBy::Name, false);
            }
        }
        if starts.all.is_empty() {
            match likely {
                Likely::Own if question.words.is_empty() => {}
                Likely::Own => {
                    let mut finds = self.holding(&question.words)?;
                    finds.rows.truncate(MOST_LIKELY);
                    starts.add(finds, FoundBy::Words, false);
                }
                Likely::Given {
                    definitions,
                    is_cut,
                } => {
                    starts.is_cut |= is_cut;
                    for (symbol, found_by) in definitions {
                        let row = self.lookups.declaration(*symbol)?;
                        let row = row.ok_or(EngineError::NoSuchDeclaration)?;
                        starts.add(Finds::of(vec![row]), *found_by, false);
                    }
                }
            }
        }
        // Likeness of words or of meaning says for none of several that it is meant.
        let is_like = |start: &Start| !is_named(start.found_by);
        let likely = starts.all.iter().filter(|start| is_like(start)).count();
        let is_only_likeness = likely == starts.all.len();
        for start in &mut starts.all {
            if !is_named(start.found_by) {
                let is_meant = is_only_likeness && likely == 1 && !starts.is_cut;
                start.is_meant = is_meant;
                start.is_alone = is_meant;
            }
        }
        starts.found = if starts.all.is_empty() {
            Found::No
        } else if is_choice || (is_only_likeness && likely > 1) {
            Found::Ambiguous
        } else {
            Found::Yes
        };
        if starts.all.is_empty() {
            let mut names: Vec<&str> = Vec::new();
            let lacking = lacking.iter().filter_map(|term| term.own_name());
            for name in lacking.chain(question.words.iter().map(String::as_str)) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            starts.gaps.extend(self.what_may_hide(&names)?);
        } else {
            let nothing = lacking.iter().map(|term| nothing_named(term));
            starts.gaps.extend(nothing);
        }
        Ok(starts)
    }

    fn meant_by(&self, term: &Term) -> Result<Finds, EngineError> {
        let rows = match term {
            Term::Name(name) => return self.with_name(name),
            Term::Place { path, place } => return self.meant_at(path, *place),
            Term::Definition {
                path,
                qualified,
                is_called,
            } => {
                let Some(file) = self.lookups.file(path)? else {
                    return Ok(Finds::of(Vec::new()));
                };
                let mut rows = self.lookups.declared_in(&file.file)?;
                rows.retain(|row| row.qualified == *qualified && admits(row, *is_called));
                // A block has the name of its type, and is meant only where no type is.
                let is_block = |row: &Arc<DeclarationRow>| {
                    row.declaration.kind == DeclarationKind::Implementation
                };
                if !rows.iter().all(is_block) {
                    rows.retain(|row| !is_block(row));
                }
                rows
            }
        };
        Ok(Finds::of(self.by_address(rows)))
    }

    /// The definition at a place, or those that the name there leads to, with all that leaves open
    /// where it leads.
    fn meant_at(&self, path: &RelativePath, place: Place) -> Result<Finds, EngineError> {
        let Some(file) = self.lookups.file(path)? else {
            return Ok(Finds::default());
        };
        let Some(offset) = file.lines.offset(place) else {
            return Ok(Finds::default());
        };
        if let Some(row) = self.lookups.declaration_at(path, offset)? {
            return Ok(Finds::of(vec![row]));
        }
        let Some(reference) = self.lookups.reference_at(path, offset)? else {
            // A local variable is no definition, and it is known for what it is.
            if self.lookups.local_at(path, offset)?.is_some() {
                return Ok(Finds::default());
            }
            let span = Span {
                start: offset,
                end: offset,
            };
            let spot = Spot {
                file: Arc::clone(&file.file),
                site: Site { span, place },
            };
            return Ok(Finds {
                gaps: vec![nothing_stands(&spot)],
                ..Finds::default()
            });
        };
        let resolution = self.resolve(&reference)?;
        let mut gaps = resolution.gaps.clone();
        gaps.extend(leads_out(&resolution, &Spot::of_reference(&reference)));
        let is_conflict = |gap: &Gap| gap.reason == GapReason::ConflictingEvidence;
        let is_disputed = !resolution.outside.is_empty() && gaps.iter().any(is_conflict);
        let mut rows = Vec::new();
        for target in resolution.targets {
            rows.extend(self.lookups.declaration(target.symbol)?);
        }
        Ok(Finds {
            is_disputed: is_disputed && !rows.is_empty(),
            rows: self.by_address(rows),
            is_cut: false,
            gaps,
        })
    }

    /// The definitions of a name. What stands before the name is held to the containers and the
    /// modules of each. Those that fit it exactly are meant, all of them. When there is none, those that
    /// fit the longest part of it are, and which part fits nothing is told.
    fn with_name(&self, name: &Name) -> Result<Finds, EngineError> {
        let named = self
            .lookups
            .all_named(&name.name, name.is_beginning, MOST_NAMED)?;
        let mut rows = named.rows;
        rows.retain(|row| {
            row.declaration.kind != DeclarationKind::Implementation && admits(row, name.is_called)
        });
        let mut gaps = Vec::new();
        if !name.qualifier.is_empty() {
            let mut fits = Vec::new();
            for row in rows {
                if let Some(fit) = self.fitting(&row, &name.qualifier)? {
                    fits.push((fit, row));
                }
            }
            let best = fits.iter().map(|(fit, _)| *fit).max();
            gaps.extend(best.and_then(|best| best.doubt(name)));
            rows = fits
                .into_iter()
                .filter(|(fit, _)| Some(*fit) == best)
                .map(|(_, row)| row)
                .collect();
        }
        Ok(Finds {
            rows: self.by_address(rows),
            is_cut: named.cut,
            is_disputed: false,
            gaps,
        })
    }

    /// How well what stands before a name fits what is around a definition; none when the name leads
    /// elsewhere.
    fn fitting(
        &self,
        row: &DeclarationRow,
        qualifier: &[String],
    ) -> Result<Option<Fit>, EngineError> {
        let mut around: Vec<Vec<String>> = Vec::new();
        let mut held = row.declaration.container;
        while let Some(container) = held {
            let id = SymbolId {
                file: row.file.id,
                local: container,
            };
            let Some(container) = self.lookups.declaration(id)? else {
                break;
            };
            held = container.declaration.container;
            let mut names = vec![container.declaration.name.clone()];
            // `<Type as Trait>` stands there as one segment.
            let label = container.qualified.rfind('<');
            let label = label.and_then(|start| container.qualified.split_at_checked(start));
            names.extend(label.map(|(_, label)| label.to_owned()));
            around.push(names);
        }
        let containers = around.len();
        let modules = [
            segments(&row.file.module),
            row.declaration.module.as_slice(),
        ]
        .concat();
        let inner = modules.iter().rev();
        around.extend(inner.map(|segment| vec![segment.clone()]));
        let segments = qualifier
            .iter()
            .rev()
            .zip(around)
            .take_while(|(wanted, names)| names.contains(wanted))
            .count();
        let rest = before(qualifier, segments);
        if rest.is_empty() {
            return Ok(Some(Fit::Exact));
        }
        let packages = self.lookups.packages()?;
        let own = own_packages(&packages, &row.file.path);
        let is_direct_by_prefix = segments >= containers
            && is_told_by_a_prefix(&modules, before(qualifier, containers), &row.file, &own);
        let mut roots = own.iter().flat_map(|package| &package.roots);
        let is_prefix = roots.any(|root| root.prefix == rest);
        let is_whole =
            is_direct_by_prefix || is_prefix || self.names_the_whole(rest, &row.file, &own);
        let between = segments
            .checked_sub(containers)
            .map(|inside| before(&modules, inside));
        let is_direct = is_direct_by_prefix
            || (is_whole && between.is_some_and(|between| is_a_root(between, &row.file, &own)));
        if is_direct {
            return Ok(Some(Fit::Exact));
        }
        // A module may pass on what stands in one below it, and the variants of an enum. A namespace
        // has only what is declared in it.
        let is_closed = is_prefix && matches!(row.file.module, FileModule::Named(_));
        let is_passed_on = is_whole
            && !is_closed
            && (containers == 0 || row.declaration.kind == DeclarationKind::Variant);
        Ok((segments > 0 || is_passed_on).then_some(Fit::InPart { segments, is_whole }))
    }

    /// Whether this is a name of a package that a file is of, or of the repository. Code writes a
    /// package `acme-post` as `acme_post`, and a name in a question has no slash, so that `post` stands
    /// for `acme/post`.
    fn names_the_whole(&self, names: &[String], file: &SourceFile, own: &[&Package]) -> bool {
        let [name] = names else {
            return false;
        };
        let written = |name: &str| name.replace('-', "_");
        let is_it = |other: &str| written(other) == written(name);
        let is_package = |package: &&Package| {
            let last = package.name.rsplit_once('/').map(|(_, last)| last);
            is_it(&package.name) || last.is_some_and(is_it)
        };
        (name == OWN_PACKAGE && file.language == Language::rust())
            || own.iter().any(is_package)
            || is_it(self.lookups.version().repository.as_str())
    }

    /// The definitions that words of a question lead to, the best match first; none when the
    /// question has something that can only be a name, or its words are names.
    pub fn by_words(&self, question: &Question) -> Result<Option<ByWords>, EngineError> {
        if !question.is_in_words() || !self.named_by_words(question)?.is_empty() {
            return Ok(None);
        }
        let found = self.holding(&question.words)?;
        Ok(Some(ByWords {
            definitions: found.rows.iter().map(|row| row.id()).collect(),
            is_cut: found.is_cut,
        }))
    }

    /// The definitions of each word that is a name; empty when the words lead only to what is likely.
    /// A word that stands alone may name several definitions, which leaves a choice. In a sentence such
    /// a word may as well be meant as a word, so there none counts as a name unless each that names
    /// something names one definition. Those that count are names of the question as its terms are.
    fn named_by_words(&self, question: &Question) -> Result<Vec<Finds>, EngineError> {
        let words = &question.words;
        let mut named = Vec::new();
        for word in words {
            let finds = self.with_name(&Name::plain(word))?;
            if words.len() > 1 && (finds.rows.len() > 1 || finds.is_cut) {
                return Ok(Vec::new());
            }
            if !finds.rows.is_empty() {
                named.push(finds);
            }
        }
        if !named.is_empty() && question.terms.len() + named.len() > MOST_NAMES {
            return Err(EngineError::TooManyNames { most: MOST_NAMES });
        }
        Ok(named)
    }

    /// The definitions in whose names some of the words stand, the best match first. Those for tests
    /// come behind all others, since the name of a test is a sentence and holds many words. So the
    /// search goes on until it has enough others or has seen all, and is cut where it ends before.
    fn holding(&self, words: &[String]) -> Result<Finds, EngineError> {
        let mut found = Vec::new();
        let mut is_cut = false;
        for most in SEARCHED {
            let page = self.lookups.search(words, most)?;
            let is_full = page.len() >= most;
            found.clear();
            for (row, weight) in page {
                if row.declaration.kind != DeclarationKind::Implementation {
                    let test = row.declaration.test || self.is_for_tests(&row.file.path)?;
                    found.push((test, weight, row));
                }
            }
            let others = found.iter().filter(|(test, ..)| !test).count();
            is_cut = is_full && others < MOST_LIKELY;
            if !is_cut {
                break;
            }
        }
        found.sort_by(|(test, weight, row), (other_test, other_weight, other)| {
            let addresses = || self.address(row).cmp(&self.address(other));
            test.cmp(other_test)
                .then(other_weight.total_cmp(weight))
                .then_with(addresses)
        });
        let rows = found.into_iter().map(|(_, _, row)| Arc::new(row));
        Ok(Finds {
            rows: rows.collect(),
            is_cut,
            ..Finds::default()
        })
    }

    fn by_address(&self, mut rows: Vec<Arc<DeclarationRow>>) -> Vec<Arc<DeclarationRow>> {
        rows.sort_by_cached_key(|row| -> Address { self.address(row) });
        rows
    }

    /// Where a definition of one of these names could stand that was not found.
    fn what_may_hide(&self, names: &[&str]) -> Result<Vec<Gap>, EngineError> {
        let mut gaps = Vec::new();
        for name in names.iter().take(MOST_NAMES) {
            let files = self.lookups.mentions(name, MOST_HIDING)?;
            for path in files.rows {
                let file = self.lookups.file(&path)?;
                let nothing_reads_it = file.is_some_and(|row| is_unread(&row.file));
                gaps.push(if nothing_reads_it {
                    unread(&self.lookups, name, path)?
                } else {
                    uncovered(name, path)
                });
            }
            if files.more {
                gaps.push(Gap {
                    detail: Some(format!(
                        "more files hold {name} where no reference covers it"
                    )),
                    ..Gap::new(GapReason::UnresolvedName)
                });
            }
        }
        gaps.extend(unknown_words(&self.lookups)?);
        let left = names.len().saturating_sub(MOST_NAMES);
        gaps.extend(left_out(
            left,
            "word was not looked for",
            "words were not looked for",
        ));
        let hiding = self.lookups.hiding_gaps(None)?;
        let rest = hiding.len().saturating_sub(MOST_HIDING);
        gaps.extend(hiding.into_iter().take(MOST_HIDING));
        gaps.extend(left_out(rest, "place was not read", "places were not read"));
        Ok(gaps)
    }
}

impl Fit {
    /// What is not known when nothing fits a name better.
    fn doubt(self, name: &Name) -> Option<Gap> {
        match self {
            Self::InPart { is_whole: true, .. } => Some(indirect(name)),
            Self::InPart { segments, .. } => Some(unfitting(before(&name.qualifier, segments))),
            Self::Exact => None,
        }
    }
}

impl Starts {
    /// Adds what a part of the question leads to. A definition to which several parts lead is taken
    /// for what the surest of them says of it.
    fn add(&mut self, finds: Finds, found_by: FoundBy, all_are_meant: bool) {
        self.is_cut |= finds.is_cut;
        let is_only = finds.rows.len() == 1 && !finds.is_cut && !finds.is_disputed;
        let is_alone = is_only && !all_are_meant;
        let is_meant = is_alone || all_are_meant;
        let ids = self.all.iter().map(|start| start.row.id());
        let mut known: BTreeMap<SymbolId, usize> = ids.zip(0..).collect();
        for row in finds.rows {
            let place = known.get(&row.id());
            if let Some(start) = place.and_then(|place| self.all.get_mut(*place)) {
                start.found_by = start.found_by.min(found_by);
                start.is_meant |= is_meant;
                start.is_alone |= is_alone;
            } else {
                known.insert(row.id(), self.all.len());
                self.all.push(Start {
                    row,
                    found_by,
                    is_meant,
                    is_alone,
                });
            }
        }
    }
}

impl Finds {
    const fn of(rows: Vec<Arc<DeclarationRow>>) -> Self {
        Self {
            rows,
            is_cut: false,
            is_disputed: false,
            gaps: Vec::new(),
        }
    }
}

const fn is_named(found_by: FoundBy) -> bool {
    match found_by {
        FoundBy::Address | FoundBy::Name => true,
        FoundBy::Words | FoundBy::Meaning | FoundBy::Other => false,
    }
}

fn admits(row: &DeclarationRow, is_called: bool) -> bool {
    !is_called || Wanted::CalledMember.admits(row.declaration.kind)
}

/// What stands before the last `count` segments.
fn before(segments: &[String], count: usize) -> &[String] {
    let left = segments.len().saturating_sub(count);
    segments.get(..left).unwrap_or_default()
}

/// What is told of those beyond a limit, in the words for one of them or for several.
fn left_out(count: usize, one: &str, several: &str) -> Option<Gap> {
    let what = if count == 1 { one } else { several };
    (count > 0).then(|| Gap {
        detail: Some(format!("{count} more {what}")),
        ..Gap::new(GapReason::Other)
    })
}

/// Whether the names lead to exactly these modules by the prefix of a source root, which may stand
/// for another path than the one it is written like.
fn is_told_by_a_prefix(
    modules: &[String],
    names: &[String],
    file: &SourceFile,
    own: &[&Package],
) -> bool {
    let mut roots = own.iter().flat_map(|package| &package.roots);
    matches!(file.module, FileModule::Tree(_))
        && roots.any(|root| {
            let inside = names.strip_prefix(root.prefix.as_slice());
            !root.prefix.is_empty()
                && inside.is_some_and(|inside| is_path_of(&root.directory, inside, modules))
        })
}

/// Whether these modules are where the names of a package begin, or those of the repository.
fn is_a_root(modules: &[String], file: &SourceFile, own: &[&Package]) -> bool {
    let mut roots = own.iter().flat_map(|package| &package.roots);
    let is_root = match &file.module {
        FileModule::Named(_) => roots.any(|root| root.prefix == modules),
        FileModule::Tree(module) => {
            let mut packages = own.iter();
            packages.any(|package| is_path_of(&package.directory, &[], modules))
                || roots.any(|root| {
                    let is_alone = root.each_file_alone && file.path.directory() == root.directory;
                    is_path_of(&root.directory, &[], modules) || (is_alone && module == modules)
                })
        }
    };
    is_root || modules.is_empty()
}

/// Whether these modules are the path of a directory with what stands inside it.
fn is_path_of(directory: &Directory, inside: &[String], modules: &[String]) -> bool {
    let above = directory.path().into_iter().flat_map(RelativePath::parts);
    let path = above.chain(inside.iter().map(String::as_str));
    path.eq(modules.iter().map(String::as_str))
}

fn indirect(name: &Name) -> Gap {
    let whole = name.qualifier.join("::");
    let ending = if name.is_beginning { "*" } else { "" };
    let name = &name.name;
    Gap {
        detail: Some(format!(
            "nothing called {name}{ending} stands directly in {whole}"
        )),
        ..Gap::new(GapReason::UnresolvedName)
    }
}

fn unfitting(part: &[String]) -> Gap {
    let part = part.join("::");
    Gap {
        detail: Some(format!(
            "nothing that holds the definition is called {part}"
        )),
        ..Gap::new(GapReason::UnresolvedName)
    }
}

fn nothing_named(term: &Term) -> Gap {
    Gap {
        detail: Some(format!("nothing is declared as {}", term.told())),
        ..Gap::new(GapReason::UnresolvedName)
    }
}
