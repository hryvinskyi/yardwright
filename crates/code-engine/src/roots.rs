//! From which definitions the answer to a question starts.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_code_model::answer::{Address, Found, FoundBy};
use yw_code_model::facts::DeclarationKind;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::reader::{DeclarationRow, GraphReader, SymbolId};

use crate::error::EngineError;
use crate::evaluation::Evaluation;
use crate::hidden::{is_unread, uncovered, unread};
use crate::modules::segments;
use crate::question::{Name, Question, Term};
use crate::wanted::Wanted;

/// The most definitions of one name, or of the names that begin alike, that are looked at.
const MOST_NAMED: usize = 20_000;

/// How many definitions a search by words is asked for, so that among those that fit equally well
/// the choice does not follow the order in which a graph keeps them.
const MOST_SEARCHED: usize = 1000;

/// How many definitions are told that only likeness leads to.
pub const MOST_LIKELY: usize = 10;

/// How many of the files that may hide a definition are told.
const MOST_HIDING: usize = 20;

/// Where the definitions come from that only likeness leads to. They count for a question that
/// names none.
#[derive(Debug, Clone, Copy)]
pub enum Likely<'a> {
    /// The engine looks for the words of the question in the names of definitions.
    Own,
    /// The caller looked for them. They are told in this order, and the engine looks for no others.
    Given(&'a [(SymbolId, FoundBy)]),
}

impl<'a> Likely<'a> {
    /// The definitions that the caller found.
    pub(crate) const fn given(self) -> &'a [(SymbolId, FoundBy)] {
        match self {
            Self::Own => &[],
            Self::Given(roots) => roots,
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

struct Finds {
    rows: Vec<Arc<DeclarationRow>>,
    is_cut: bool,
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
            let finds = self.meant_by(term)?;
            if finds.rows.is_empty() {
                lacking.push(term);
            }
            let all_are_meant = matches!(term, Term::Name(name) if name.is_beginning);
            is_choice |= finds.rows.len() > 1 && !all_are_meant;
            let found_by = match term {
                Term::Place { .. } | Term::Definition { .. } => FoundBy::Address,
                Term::Name(_) => FoundBy::Name,
            };
            starts.add(finds, found_by, all_are_meant);
        }
        if starts.all.is_empty() {
            for finds in self.named_by_words(&question.words)? {
                is_choice |= finds.rows.len() > 1;
                starts.add(finds, FoundBy::Name, false);
            }
        }
        if starts.all.is_empty() {
            match likely {
                Likely::Own if question.words.is_empty() => {}
                Likely::Own => {
                    let mut rows = self.holding(&question.words)?;
                    rows.truncate(MOST_LIKELY);
                    starts.add(Finds::of(rows), FoundBy::Words, false);
                }
                Likely::Given(roots) => {
                    for (symbol, found_by) in roots {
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
                let is_meant = is_only_likeness && likely == 1;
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
        starts.gaps = if starts.all.is_empty() {
            self.what_may_hide(&lacking)?
        } else {
            lacking.iter().map(|term| nothing_named(term)).collect()
        };
        Ok(starts)
    }

    fn meant_by(&self, term: &Term) -> Result<Finds, EngineError> {
        let rows = match term {
            Term::Name(name) => return self.with_name(name),
            Term::Place { path, place } => {
                let Some(file) = self.lookups.file(path)? else {
                    return Ok(Finds::of(Vec::new()));
                };
                let Some(offset) = file.lines.offset(*place) else {
                    return Ok(Finds::of(Vec::new()));
                };
                if let Some(row) = self.lookups.declaration_at(path, offset)? {
                    vec![row]
                } else if let Some(reference) = self.lookups.reference_at(path, offset)? {
                    let mut rows = Vec::new();
                    for target in self.resolve(&reference)?.targets {
                        rows.extend(self.lookups.declaration(target.symbol)?);
                    }
                    rows
                } else {
                    Vec::new()
                }
            }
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

    /// The definitions of a name. What stands before the name is held to the containers and the
    /// modules of each, and the ones that fit the longest part of it are meant.
    fn with_name(&self, name: &Name) -> Result<Finds, EngineError> {
        let named = self
            .lookups
            .all_named(&name.name, name.is_beginning, MOST_NAMED)?;
        let mut rows = named.rows;
        rows.retain(|row| {
            row.declaration.kind != DeclarationKind::Implementation && admits(row, name.is_called)
        });
        if !name.qualifier.is_empty() {
            let mut fits = Vec::new();
            for row in rows {
                fits.push((self.fitting(&row, &name.qualifier)?, row));
            }
            let best = fits.iter().map(|(length, _)| *length).max().unwrap_or(0);
            rows = fits
                .into_iter()
                .filter(|(length, _)| *length > 0 && *length == best)
                .map(|(_, row)| row)
                .collect();
        }
        Ok(Finds {
            rows: self.by_address(rows),
            is_cut: named.cut,
        })
    }

    /// How many segments right before a name are those around a definition.
    fn fitting(&self, row: &DeclarationRow, qualifier: &[String]) -> Result<usize, EngineError> {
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
        let modules = row.declaration.module.iter().rev();
        let modules = modules.chain(segments(&row.file.module).iter().rev());
        around.extend(modules.map(|segment| vec![segment.clone()]));
        Ok(qualifier
            .iter()
            .rev()
            .zip(around)
            .take_while(|(wanted, names)| names.contains(wanted))
            .count())
    }

    /// The definitions that words of a question lead to, the best match first; none when the
    /// question has something that can only be a name, or its words are names.
    pub fn by_words(&self, question: &Question) -> Result<Option<Vec<SymbolId>>, EngineError> {
        if !question.is_in_words() || !self.named_by_words(&question.words)?.is_empty() {
            return Ok(None);
        }
        let found = self.holding(&question.words)?;
        Ok(Some(found.iter().map(|row| row.id()).collect()))
    }

    /// The definitions of each word that is a name; empty when the words lead only to what is likely.
    /// A word that stands alone may name several definitions, which leaves a choice. In a sentence such
    /// a word may as well be meant as a word, so there none counts as a name unless each that names
    /// something names one definition.
    fn named_by_words(&self, words: &[String]) -> Result<Vec<Finds>, EngineError> {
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
        Ok(named)
    }

    /// The definitions in whose names some of the words stand, the best match first. Those for tests
    /// come behind all others, since the name of a test is a sentence and holds many words.
    fn holding(&self, words: &[String]) -> Result<Vec<Arc<DeclarationRow>>, EngineError> {
        let mut found = Vec::new();
        for (row, weight) in self.lookups.search(words, MOST_SEARCHED)? {
            if row.declaration.kind != DeclarationKind::Implementation {
                let test = row.declaration.test || self.is_for_tests(&row.file.path)?;
                found.push((test, weight, row));
            }
        }
        found.sort_by(|(test, weight, row), (other_test, other_weight, other)| {
            let addresses = || self.address(row).cmp(&self.address(other));
            test.cmp(other_test)
                .then(other_weight.total_cmp(weight))
                .then_with(addresses)
        });
        Ok(found.into_iter().map(|(_, _, row)| Arc::new(row)).collect())
    }

    fn by_address(&self, mut rows: Vec<Arc<DeclarationRow>>) -> Vec<Arc<DeclarationRow>> {
        rows.sort_by_cached_key(|row| -> Address { self.address(row) });
        rows
    }

    /// Where a definition could stand that was not found.
    fn what_may_hide(&self, lacking: &[&Term]) -> Result<Vec<Gap>, EngineError> {
        let mut gaps = Vec::new();
        for name in lacking.iter().filter_map(|term| term.own_name()) {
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
        }
        let hiding = self.lookups.hiding_gaps(None)?;
        let rest = hiding.len().saturating_sub(MOST_HIDING);
        gaps.extend(hiding.into_iter().take(MOST_HIDING));
        if rest > 0 {
            gaps.push(Gap {
                detail: Some(format!("{rest} more places were not read")),
                ..Gap::new(GapReason::Other)
            });
        }
        Ok(gaps)
    }
}

impl Starts {
    fn add(&mut self, finds: Finds, found_by: FoundBy, all_are_meant: bool) {
        self.is_cut |= finds.is_cut;
        let is_alone = finds.rows.len() == 1 && !finds.is_cut && !all_are_meant;
        let mut known: BTreeSet<SymbolId> = self.all.iter().map(|start| start.row.id()).collect();
        for row in finds.rows {
            if known.insert(row.id()) {
                self.all.push(Start {
                    row,
                    found_by,
                    is_meant: is_alone || all_are_meant,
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

fn nothing_named(term: &Term) -> Gap {
    Gap {
        detail: Some(format!("nothing is declared as {}", term.told())),
        ..Gap::new(GapReason::UnresolvedName)
    }
}
