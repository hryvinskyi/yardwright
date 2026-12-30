//! Which definition of the state before a change is which one of the state after it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use yw_code_model::digest::Digest;
use yw_code_model::facts::{DeclarationKind, ReferenceRole};
use yw_code_model::names::RelativePath;
use yw_code_model::packages::Package;
use yw_code_model::reader::{DeclarationRow, GraphReader, SourceFile, SymbolId};

use crate::error::EngineError;
use crate::lookups::Lookups;
use crate::packages::package_of;
use crate::wanted::is_type;

/// How many tokens a body has that says by itself which definition it is of.
const TELLING_BODY: u32 = 24;

type Row = Arc<DeclarationRow>;

/// The definitions of the files that changed, in one of the two states.
pub(crate) struct State {
    pub rows: Vec<Row>,
    /// Those that call themselves, so that their body changes with their name.
    recursive: BTreeSet<SymbolId>,
    packages: Arc<[Package]>,
}

/// The definitions that are one before and after a change.
pub(crate) struct Pairing {
    /// The path after the change of each file that is there in both states and changed.
    pub paths: BTreeMap<RelativePath, RelativePath>,
    pub pairs: BTreeMap<SymbolId, (Row, Row)>,
    /// The definitions of the new state that have a pair.
    taken: BTreeSet<SymbolId>,
    /// Those that fit a definition of the old state equally well, so that none was taken.
    pub partners_after: BTreeMap<SymbolId, Vec<Row>>,
    /// The same for a definition of the new state.
    pub partners_before: BTreeMap<SymbolId, Vec<Row>>,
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
            packages: lookups.packages()?,
        };
        for file in files {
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

impl Pairing {
    /// Finds the pairs. A definition is first looked for at its address in the file, then by each
    /// ground, from the strongest to the weakest; a pair may show what stands around others, so
    /// that they are gone through until nothing new is found. What a ground leaves open between
    /// several stays open.
    pub fn of(before: &State, after: &State, paths: BTreeMap<RelativePath, RelativePath>) -> Self {
        let mut pairing = Self {
            paths,
            pairs: BTreeMap::new(),
            taken: BTreeSet::new(),
            partners_after: BTreeMap::new(),
            partners_before: BTreeMap::new(),
        };
        pairing.pair_by_address(before, after);
        while GROUNDS
            .iter()
            .any(|ground| pairing.pair_by(*ground, before, after))
        {}
        for ground in GROUNDS {
            for (old, new) in pairing.alike(ground, before, after).into_values() {
                if old.is_empty() || new.is_empty() {
                    continue;
                }
                for row in &old {
                    let partners = pairing.partners_after.entry(row.id());
                    partners.or_insert_with(|| new.clone());
                }
                for row in &new {
                    let partners = pairing.partners_before.entry(row.id());
                    partners.or_insert_with(|| old.clone());
                }
            }
        }
        pairing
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
            self.pair_in_order(old, new);
        }
    }

    /// Pairs by one ground, and says whether there was a pair.
    fn pair_by(&mut self, ground: Ground, before: &State, after: &State) -> bool {
        let known = self.pairs.len();
        for (old, new) in self.alike(ground, before, after).into_values() {
            if ground.has_an_order() {
                self.pair_in_order(old, new);
            } else if let ([old], [new]) = (old.as_slice(), new.as_slice()) {
                self.pair(old, new);
            }
        }
        self.pairs.len() > known
    }

    /// Pairs those that did not change at all first, and the others one after the other.
    fn pair_in_order(&mut self, old: Vec<Row>, mut new: Vec<Row>) {
        let digests = |row: &Row| (row.declaration.signature, row.declaration.body);
        let mut rest = Vec::new();
        for row in old {
            match new.iter().position(|other| digests(other) == digests(&row)) {
                Some(position) => self.pair(&row, &new.remove(position)),
                None => rest.push(row),
            }
        }
        for (old, new) in rest.iter().zip(&new) {
            self.pair(old, new);
        }
    }

    fn pair(&mut self, old: &Row, new: &Row) {
        self.taken.insert(new.id());
        self.pairs
            .insert(old.id(), (Arc::clone(old), Arc::clone(new)));
    }

    /// The definitions without a pair, by what they have of a ground.
    fn alike(&self, ground: Ground, before: &State, after: &State) -> Alike {
        let mut alike = Alike::new();
        for row in &before.rows {
            if !self.pairs.contains_key(&row.id())
                && let Some(mark) = self.mark(ground, row, before, Side::Before)
            {
                alike.entry(mark).or_default().0.push(Arc::clone(row));
            }
        }
        for row in &after.rows {
            if !self.taken.contains(&row.id())
                && let Some(mark) = self.mark(ground, row, after, Side::After)
                && let Some((_, new)) = alike.get_mut(&mark)
            {
                new.push(Arc::clone(row));
            }
        }
        alike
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
            let package = package_of(&state.packages, &row.file.path);
            has_ground.then(|| Mark {
                name: Some(row.qualified.clone()),
                package: package.map(|package| package.name.clone()),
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
        let name = &block.declaration.name;
        let renamed = self.pairs.values().find(|(old, _)| {
            side == Side::Before
                && old.file.id == block.file.id
                && is_type(old.declaration.kind)
                && old.declaration.name == *name
        });
        renamed.map_or_else(|| name.clone(), |(_, new)| new.declaration.name.clone())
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
