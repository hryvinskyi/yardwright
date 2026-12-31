//! Which references an index leads to which declarations.

use std::collections::{BTreeSet, HashMap};

use yw_code_model::facts::{FileFacts, LocalId};
use yw_code_model::names::Language;
use yw_code_model::packages::Package;
use yw_code_model::place::Span;
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::BindingTarget;
use yw_code_store::{BoundPair, CoveredFile};

use super::symbol::{is_local, outside};

/// What an index says of the places that the graph knows. An occurrence at any other place, as that of
/// a local variable, is not kept.
#[derive(Default)]
pub(super) struct Pairs {
    /// The number of each symbol. One that is local to a document has the number of the document too.
    symbols: HashMap<(Option<usize>, String), usize>,
    known: Vec<Known>,
    references: Vec<Referred>,
    /// The places of references in files that no adapter reads.
    unread: BTreeSet<At>,
}

/// Where a reference stands: the number of the document and the bytes in it.
type At = (usize, Span);

/// A reference, with the number of the symbol that the index gives it.
struct Referred {
    at: At,
    reference: FactsEnd,
    symbol: usize,
}

/// What an index says of one symbol.
#[derive(Default)]
struct Known {
    /// Whether one of its documents defines it.
    is_defined: bool,
    /// The declarations where it does.
    declarations: Vec<FactsEnd>,
}

/// The places of one file that an occurrence can stand at.
pub(super) struct Places<'f> {
    file: &'f CoveredFile,
    /// Which document of the index it is.
    document: usize,
    declarations: HashMap<Span, Vec<FactsEnd>>,
    references: HashMap<Span, Vec<FactsEnd>>,
    /// Whether an adapter reads the file, so that a place which is not here is no reference.
    is_read: bool,
}

/// The pairs, and the places of references by where they lead.
pub(super) struct Joined {
    pub(super) pairs: Vec<BoundPair>,
    /// Those that lead to a declaration of the repository.
    pub(super) here: BTreeSet<At>,
    /// Those that lead into another package.
    pub(super) outside: BTreeSet<At>,
    /// Those with a symbol that nothing explains.
    pub(super) unexplained: BTreeSet<At>,
}

impl<'f> Places<'f> {
    pub(super) fn new(file: &'f CoveredFile, document: usize, facts: &FileFacts) -> Self {
        let mut places = Self {
            file,
            document,
            declarations: HashMap::new(),
            references: HashMap::new(),
            is_read: facts.language != Language::text(),
        };
        for one in &facts.declarations {
            let end = places.end(one.id);
            places
                .declarations
                .entry(one.site.span)
                .or_default()
                .push(end);
        }
        for one in &facts.references {
            let end = places.end(one.id);
            places
                .references
                .entry(one.site.span)
                .or_default()
                .push(end);
        }
        places
    }

    fn end(&self, local: LocalId) -> FactsEnd {
        FactsEnd {
            path: self.file.path.clone(),
            facts: self.file.facts,
            local,
        }
    }
}

impl Pairs {
    pub(super) fn add(
        &mut self,
        places: &Places<'_>,
        span: Span,
        symbol: String,
        is_definition: bool,
    ) {
        let found = if is_definition {
            &places.declarations
        } else {
            &places.references
        };
        let ends = found.get(&span).map_or(&[][..], Vec::as_slice);
        let at = (places.document, span);
        if ends.is_empty() && !is_definition {
            if !places.is_read {
                self.unread.insert(at);
            }
            return;
        }
        let document = is_local(&symbol).then_some(places.document);
        let next = self.known.len();
        let number = *self.symbols.entry((document, symbol)).or_insert(next);
        if number == next {
            self.known.push(Known::default());
        }
        if !is_definition {
            let ends = ends.iter().cloned();
            self.references.extend(ends.map(|reference| Referred {
                at,
                reference,
                symbol: number,
            }));
        } else if let Some(known) = self.known.get_mut(number) {
            known.is_defined = true;
            known.declarations.extend_from_slice(ends);
        }
    }

    /// Joins each reference with the declarations of its symbol, or with the declaration of another
    /// package that the symbol names.
    pub(super) fn join(self, packages: &[Package]) -> Joined {
        let is_here = |ecosystem: &_, name: &str| {
            let mut packages = packages.iter();
            packages.any(|package| package.ecosystem == *ecosystem && package.name == name)
        };
        let mut targets: Vec<Vec<BindingTarget<FactsEnd>>> = Vec::new();
        targets.resize_with(self.known.len(), Vec::new);
        for ((_, symbol), number) in self.symbols {
            let (Some(known), Some(targets)) = (self.known.get(number), targets.get_mut(number))
            else {
                continue;
            };
            if known.is_defined {
                targets.extend(known.declarations.iter().cloned().map(BindingTarget::Here));
            } else {
                targets.extend(outside(&symbol, is_here).map(BindingTarget::Outside));
            }
        }
        let mut joined = Joined {
            pairs: Vec::new(),
            here: BTreeSet::new(),
            outside: BTreeSet::new(),
            unexplained: self.unread,
        };
        for one in self.references {
            let targets = targets.get(one.symbol).map_or(&[][..], Vec::as_slice);
            if targets.is_empty() {
                joined.unexplained.insert(one.at);
            }
            for target in targets {
                match target {
                    BindingTarget::Here(_) => joined.here.insert(one.at),
                    BindingTarget::Outside(_) => joined.outside.insert(one.at),
                };
                joined.pairs.push(BoundPair {
                    reference: one.reference.clone(),
                    target: target.clone(),
                });
            }
        }
        joined
    }
}
