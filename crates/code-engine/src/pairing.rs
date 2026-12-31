//! Which definition of the state before a change is which one of the state after it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use yw_code_model::digest::Digest;
use yw_code_model::facts::{DeclarationKind, LocalId, ReferenceRole};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::{Budget, DeclarationRow, FileId, GraphReader, SourceFile, SymbolId};

use crate::error::EngineError;
use crate::lookups::{Lookups, go_on};
use crate::packages::package_of;
use crate::wanted::is_type;

/// How many tokens a body has that says by itself which definition it is of.
const TELLING_BODY: u32 = 24;

/// The most definitions that are named as fitting another one equally well.
const MOST_PARTNERS: usize = 10;

type Row = Arc<DeclarationRow>;

/// The definitions of the files that changed, in one of the two states.
pub(crate) struct State {
    pub rows: Vec<Row>,
    /// Those that call themselves, so that their body changes with their name.
    recursive: BTreeSet<SymbolId>,
    /// The package of each file that has one.
    packages: BTreeMap<FileId, String>,
}

/// The definitions that fit another one equally well.
pub(crate) struct Partners {
    /// The first of them by their addresses.
    pub first: Vec<Row>,
    /// How many more there are.
    pub more: usize,
}

/// The definitions that are one before and after a change.
pub(crate) struct Pairing {
    /// The path after the change of each file that is there in both states and changed.
    pub paths: BTreeMap<RelativePath, RelativePath>,
    pub pairs: BTreeMap<SymbolId, (Row, Row)>,
    /// The name that each type of a file has after the change, by the file and the name before it.
    /// Of several with one name it is that of the first.
    names: BTreeMap<(FileId, String), (LocalId, String)>,
    /// The definitions of the new state that have a pair.
    taken: BTreeSet<SymbolId>,
    /// Those that fit a definition of the old state equally well, so that none was taken.
    pub partners_after: BTreeMap<SymbolId, Arc<Partners>>,
    /// The same for a definition of the new state.
    pub partners_before: BTreeMap<SymbolId, Arc<Partners>>,
}

/// What stands around a definition, by what it is after the change.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Home {
    /// The file, and the modules inside it.
    File(RelativePath, Vec<String>),
    /// The definition that holds it.
    Held(SymbolId),
}

/// What two definitions have to have in common to be one, the strongest ground first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ground {
    /// The name, in a definition that is one before and after.
    NameInHolder,
    /// The type and the contract of a block, where the type may have another name now.
    TypeOfBlock,
    /// The qualified name in the package, the body and the signature.
    NameAndAll,
    NameAndBody,
    NameAndSignature,
    /// A body that is no short one, the signature and what stands around.
    BodySignatureHome,
    BodyAndSignature,
    Body,
    /// A short body, the signature and what stands around.
    ShortBody,
    /// Both call themselves and have one signature, one place and bodies of one length.
    Recursion,
}

const GROUNDS: [Ground; 10] = [
    Ground::NameInHolder,
    Ground::TypeOfBlock,
    Ground::NameAndAll,
    Ground::NameAndBody,
    Ground::NameAndSignature,
    Ground::BodySignatureHome,
    Ground::BodyAndSignature,
    Ground::Body,
    Ground::ShortBody,
    Ground::Recursion,
];

/// What a definition has of a ground. Two are one by it when these are equal.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Mark {
    kind: DeclarationKind,
    name: Option<String>,
    package: Option<String>,
    body: Option<Digest>,
    signature: Option<Digest>,
    tokens: Option<u32>,
    home: Option<Home>,
}

/// The definitions of both states that have one mark.
type Alike = BTreeMap<Mark, (Vec<Row>, Vec<Row>)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Before,
    After,
}

impl State {
    pub fn of<R: GraphReader + ?Sized>(
        lookups: &Lookups<'_, R>,
        files: &[Arc<SourceFile>],
    ) -> Result<Self, EngineError> {
        let mut state = Self {
            rows: Vec::new(),
            recursive: BTreeSet::new(),
            packages: BTreeMap::new(),
        };
        let packages = lookups.packages()?;
        for file in files {
            if let Some(package) = package_of(&packages, &file.path) {
                state.packages.insert(file.id, package.name.clone());
            }
            state.rows.extend(lookups.declared_in(file)?);
            let Some(facts) = lookups.facts(file)? else {
                continue;
            };
            for reference in &facts.references {
                let source = reference.source.and_then(|id| facts.declaration(id));
                if let Some(source) = source
                    && reference.role == ReferenceRole::Call
                    && reference.name == source.name
                {
                    state.recursive.insert(SymbolId {
                        file: file.id,
                        local: source.id,
                    });
                }
            }
        }
        Ok(state)
    }
}

impl Partners {
    fn of(rows: &[Row]) -> Self {
        let mut first = rows.to_vec();
        first.sort_by_cached_key(|row| {
            let path = row.file.path.clone();
            (path, row.qualified.clone(), row.declaration.site)
        });
        first.truncate(MOST_PARTNERS);
        Self {
            more: rows.len() - first.len(),
            first,
        }
    }
}

impl Pairing {
    /// Finds the pairs. A definition is first looked for at its address in the file, then by each
    /// ground, from the strongest to the weakest; a pair may show what stands around others, so
    /// that they are gone through until nothing new is found. What a ground leaves open between
    /// several stays open.
    ///
    /// # Errors
    /// [`EngineError::Stopped`] when the budget ends, which is asked for every definition.
    pub fn of(
        before: &State,
        after: &State,
        paths: BTreeMap<RelativePath, RelativePath>,
        budget: &dyn Budget,
    ) -> Result<Self, EngineError> {
        let mut pairing = Self {
            paths,
            pairs: BTreeMap::new(),
            names: BTreeMap::new(),
            taken: BTreeSet::new(),
            partners_after: BTreeMap::new(),
            partners_before: BTreeMap::new(),
        };
        pairing.pair_by_address(before, after);
        while pairing.pair_by_a_ground(before, after, budget)? {}
        for ground in GROUNDS {
            for (old, new) in pairing.alike(ground, before, after, budget)?.into_values() {
                if old.is_empty() || new.is_empty() {
                    continue;
                }
                let of_old = Arc::new(Partners::of(&new));
                let of_new = Arc::new(Partners::of(&old));
                for row in &old {
                    let partners = pairing.partners_after.entry(row.id());
                    partners.or_insert_with(|| Arc::clone(&of_old));
                }
                for row in &new {
                    let partners = pairing.partners_before.entry(row.id());
                    partners.or_insert_with(|| Arc::clone(&of_new));
                }
            }
        }
        Ok(pairing)
    }

    pub fn has_pair(&self, side_after: SymbolId) -> bool {
        self.taken.contains(&side_after)
    }

    /// Whether both stand in the same surroundings.
    pub fn share_home(&self, before: &DeclarationRow, after: &DeclarationRow) -> bool {
        self.home(before, Side::Before)
            .is_some_and(|home| self.home(after, Side::After) == Some(home))
    }

    fn pair_by_address(&mut self, before: &State, after: &State) {
        type Place<'r> = (&'r RelativePath, DeclarationKind, &'r str);
        let mut places: BTreeMap<Place<'_>, (Vec<Row>, Vec<Row>)> = BTreeMap::new();
        let paths = self.paths.clone();
        for row in &before.rows {
            if let Some(path) = paths.get(&row.file.path) {
                let place = (path, row.declaration.kind, row.qualified.as_str());
                places.entry(place).or_default().0.push(Arc::clone(row));
            }
        }
        for row in &after.rows {
            let place = (&row.file.path, row.declaration.kind, row.qualified.as_str());
            if let Some((_, new)) = places.get_mut(&place) {
                new.push(Arc::clone(row));
            }
        }
        for (old, new) in places.into_values() {
            self.pair_in_order(&old, &new);
        }
    }

    /// Pairs by the strongest ground that shows a pair, and says whether there was one.
    fn pair_by_a_ground(
        &mut self,
        before: &State,
        after: &State,
        budget: &dyn Budget,
    ) -> Result<bool, EngineError> {
        for ground in GROUNDS {
            if self.pair_by(ground, before, after, budget)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn pair_by(
        &mut self,
        ground: Ground,
        before: &State,
        after: &State,
        budget: &dyn Budget,
    ) -> Result<bool, EngineError> {
        let known = self.pairs.len();
        for (old, new) in self.alike(ground, before, after, budget)?.into_values() {
            if ground.has_an_order() {
                self.pair_in_order(&old, &new);
            } else if let ([old], [new]) = (old.as_slice(), new.as_slice()) {
                self.pair(old, new);
            }
        }
        Ok(self.pairs.len() > known)
    }

    /// Pairs those that did not change at all first, and the others one after the other.
    fn pair_in_order(&mut self, old: &[Row], new: &[Row]) {
        let digests = |row: &Row| (row.declaration.signature, row.declaration.body);
        let mut same: BTreeMap<_, VecDeque<&Row>> = BTreeMap::new();
        for row in new {
            same.entry(digests(row)).or_default().push_back(row);
        }
        let mut rest = Vec::new();
        for row in old {
            match same.get_mut(&digests(row)).and_then(VecDeque::pop_front) {
                Some(new) => self.pair(row, new),
                None => rest.push(row),
            }
        }
        let left = new.iter().filter(|row| !self.taken.contains(&row.id()));
        let left: Vec<&Row> = left.collect();
        for (old, new) in rest.into_iter().zip(left) {
            self.pair(old, new);
        }
    }

    fn pair(&mut self, old: &Row, new: &Row) {
        self.taken.insert(new.id());
        if is_type(old.declaration.kind) {
            let renamed = (old.declaration.id, new.declaration.name.clone());
            self.names
                .entry((old.file.id, old.declaration.name.clone()))
                .and_modify(|known| {
                    if renamed.0 < known.0 {
                        known.clone_from(&renamed);
                    }
                })
                .or_insert(renamed);
        }
        self.pairs
            .insert(old.id(), (Arc::clone(old), Arc::clone(new)));
    }

    /// The definitions without a pair, by what they have of a ground.
    fn alike(
        &self,
        ground: Ground,
        before: &State,
        after: &State,
        budget: &dyn Budget,
    ) -> Result<Alike, EngineError> {
        let mut alike = Alike::new();
        for row in &before.rows {
            go_on(budget)?;
            if !self.pairs.contains_key(&row.id())
                && let Some(mark) = self.mark(ground, row, before, Side::Before)
            {
                alike.entry(mark).or_default().0.push(Arc::clone(row));
            }
        }
        for row in &after.rows {
            go_on(budget)?;
            if !self.taken.contains(&row.id())
                && let Some(mark) = self.mark(ground, row, after, Side::After)
                && let Some((_, new)) = alike.get_mut(&mark)
            {
                new.push(Arc::clone(row));
            }
        }
        Ok(alike)
    }

    fn mark(&self, ground: Ground, row: &Row, state: &State, side: Side) -> Option<Mark> {
        let declaration = &row.declaration;
        let nothing = Mark {
            kind: declaration.kind,
            name: None,
            package: None,
            body: None,
            signature: None,
            tokens: None,
            home: None,
        };
        let body = Some(declaration.body);
        let signature = Some(declaration.signature);
        let is_telling = declaration.tokens >= TELLING_BODY;
        let named = |has_ground: bool| {
            has_ground.then(|| Mark {
                name: Some(row.qualified.clone()),
                package: state.packages.get(&row.file.id).cloned(),
                ..nothing.clone()
            })
        };
        let home = || self.home(row, side);
        match ground {
            Ground::NameInHolder => match home()? {
                Home::File(..) => None,
                held @ Home::Held(_) => Some(Mark {
                    name: Some(declaration.name.clone()),
                    home: Some(held),
                    ..nothing
                }),
            },
            Ground::TypeOfBlock => {
                if declaration.kind != DeclarationKind::Implementation {
                    return None;
                }
                let of = self.name_after(row, side);
                let contract = declaration.contract.as_ref();
                let contract = contract.map_or("", |contract| contract.name());
                Some(Mark {
                    name: Some(format!("{of} {contract}")),
                    home: Some(home()?),
                    ..nothing
                })
            }
            Ground::NameAndAll => named(true).map(|mark| Mark {
                body,
                signature,
                ..mark
            }),
            Ground::NameAndBody => named(declaration.tokens > 0).map(|mark| Mark { body, ..mark }),
            Ground::NameAndSignature => named(true).map(|mark| Mark { signature, ..mark }),
            Ground::BodySignatureHome | Ground::ShortBody => {
                let is_short = ground == Ground::ShortBody;
                (is_telling != is_short).then_some(Mark {
                    body,
                    signature,
                    home: Some(home()?),
                    ..nothing
                })
            }
            Ground::BodyAndSignature => is_telling.then_some(Mark {
                body,
                signature,
                ..nothing
            }),
            Ground::Body => is_telling.then_some(Mark { body, ..nothing }),
            Ground::Recursion => state.recursive.contains(&row.id()).then_some(Mark {
                signature,
                tokens: Some(declaration.tokens),
                home: Some(home()?),
                ..nothing
            }),
        }
    }

    /// What stands around a definition; none when what holds it has no pair.
    fn home(&self, row: &DeclarationRow, side: Side) -> Option<Home> {
        let held = row.declaration.container.map(|local| SymbolId {
            file: row.file.id,
            local,
        });
        let path = &row.file.path;
        Some(match (held, side) {
            (Some(held), Side::Before) => Home::Held(self.pairs.get(&held)?.1.id()),
            (Some(held), Side::After) => Home::Held(held),
            (None, Side::Before) => {
                let path = self.paths.get(path).unwrap_or(path);
                Home::File(path.clone(), row.declaration.module.clone())
            }
            (None, Side::After) => Home::File(path.clone(), row.declaration.module.clone()),
        })
    }

    /// The name that the type of a block has after the change.
    fn name_after(&self, block: &DeclarationRow, side: Side) -> String {
        let name = block.declaration.name.clone();
        match side {
            Side::Before => {
                let before = (block.file.id, name);
                let now = self.names.get(&before).map(|(_, now)| now.clone());
                now.unwrap_or(before.1)
            }
            Side::After => name,
        }
    }
}

impl Ground {
    /// Whether several that fit are told apart by the order in which they stand.
    const fn has_an_order(self) -> bool {
        match self {
            Self::NameInHolder | Self::TypeOfBlock => true,
            Self::NameAndAll
            | Self::NameAndBody
            | Self::NameAndSignature
            | Self::BodySignatureHome
            | Self::BodyAndSignature
            | Self::Body
            | Self::ShortBody
            | Self::Recursion => false,
        }
    }
}
