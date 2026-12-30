//! The types that a value may have, each with the way to it.

use std::sync::Arc;

use yw_code_model::facts::FileModule;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;
use yw_code_model::reader::{DeclarationRow, OutsideTarget, SymbolId};
use yw_code_model::terms::{Term, TermKind};

use crate::evaluation::Spot;
use crate::modules::segments;
use crate::trail::{Missing, Trail};

/// How many types may be given to each other for a type to be told apart from others. Only one that
/// is given itself again and again reaches it.
const MOST_GIVEN: usize = 32;

/// One of the types that a value may have.
#[derive(Debug, Clone)]
pub(crate) struct Value {
    pub kind: ValueKind,
    pub trail: Trail,
}

#[derive(Debug, Clone)]
pub(crate) enum ValueKind {
    /// The absence of a value.
    Null,
    /// A type of the language itself.
    Builtin(String),
    /// An object of a declared type.
    Instance(DeclaredType),
    /// A declared type as a value.
    Itself(DeclaredType),
    /// A module as a value, whose members are what it offers.
    Module(FileModule),
    /// A function that is not called.
    Function { result: Term, setting: Setting },
    /// Something of all these types at once.
    All(Vec<Value>),
    /// A type that the graph does not hold.
    Foreign(Foreign),
    /// Something of which the type is not known.
    Unknown(Gap),
}

/// A type that is named and that the graph does not hold.
#[derive(Debug, Clone)]
pub(crate) struct Foreign {
    pub written: String,
    /// Why it is not here; none for a type that the language brings.
    pub missing: Option<Missing>,
    /// None when the text names no arguments.
    pub given: Option<Arc<Given>>,
    /// The contract as which alone it is seen.
    pub contract: Option<Arc<Value>>,
}

/// A type that the graph holds.
#[derive(Debug, Clone)]
pub(crate) struct DeclaredType {
    pub row: Arc<DeclarationRow>,
    /// None when it is not known what its parameters stand for.
    pub given: Option<Arc<Given>>,
    /// The one of its variants that the text names. Two values are of one type whichever they are.
    pub variant: Option<Arc<DeclarationRow>>,
    /// The contract as which alone it is seen.
    pub contract: Option<Arc<Value>>,
}

/// What the parameters of a declaration stand for. It is never empty.
#[derive(Debug)]
pub(crate) struct Given {
    pub arguments: Vec<Term>,
    /// Where the arguments are stated.
    pub setting: Setting,
    /// How many types were given to each other to make it.
    size: usize,
}

/// Where a type is stated, and for whom it is asked.
#[derive(Debug, Clone)]
pub(crate) struct Setting {
    /// The place that stands for a part of the type that has none of its own.
    pub at: Spot,
    /// The declaration whose text states the type.
    pub inside: Option<SymbolId>,
    /// The type of the object whose member is running; none when only the text says it.
    pub this: Option<Arc<ValueKind>>,
    /// What the parameters of the declaration itself stand for, when it is no member of an object.
    pub given: Option<Arc<Given>>,
    /// Whether the question stands inside the declaration too, so that the parameters of its types
    /// are the same ones.
    pub own: bool,
}

/// What makes two types the same one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Key {
    Null,
    Builtin(String),
    Instance(SymbolId, Option<GivenKey>),
    Itself(SymbolId, Option<GivenKey>),
    Module(FileModule),
    All(Vec<Key>),
    Foreign {
        written: String,
        outside: Option<OutsideTarget>,
        given: Option<GivenKey>,
    },
    Function {
        site: Site,
        setting: SettingKey,
    },
    Unknown(GapReason, Option<RelativePath>, Option<Site>),
    /// A type that is seen as a contract.
    AsContract(Box<Key>, Box<Key>),
}

impl Key {
    fn seen_as(self, contract: Option<&Arc<Value>>) -> Self {
        match contract {
            Some(contract) => Self::AsContract(Box::new(self), Box::new(contract.kind.key())),
            None => self,
        }
    }
}

/// What makes the same arguments mean the same types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GivenKey {
    arguments: Vec<Term>,
    setting: SettingKey,
}

/// What a type that a text states may depend on beside the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SettingKey {
    /// The file by which the names are read.
    stated_in: RelativePath,
    inside: Option<SymbolId>,
    this: Option<Box<Key>>,
    given: Option<Box<GivenKey>>,
    own: bool,
}

impl Setting {
    fn key(&self) -> SettingKey {
        SettingKey {
            stated_in: self.at.file.path.clone(),
            inside: self.inside,
            this: self.this.as_ref().map(|this| Box::new(this.key())),
            given: self.given.as_ref().map(|given| Box::new(given.key())),
            own: self.own,
        }
    }

    fn size(&self) -> usize {
        let this = self.this.as_ref().map_or(0, |this| this.size());
        this + self.given.as_ref().map_or(0, |given| given.size)
    }
}

impl Given {
    /// None when there are no arguments.
    pub fn new(arguments: &[Term], setting: &Setting) -> Option<Arc<Self>> {
        if arguments.is_empty() {
            return None;
        }
        // Names are read by the file alone, so that the same names stated for two objects are the
        // same types.
        let setting = if arguments.iter().any(depends_on_object) {
            setting.clone()
        } else {
            Setting {
                at: setting.at.clone(),
                inside: None,
                this: None,
                given: None,
                own: true,
            }
        };
        Some(Arc::new(Self {
            arguments: arguments.to_vec(),
            size: 1 + setting.size(),
            setting,
        }))
    }

    pub const fn is_too_large(&self) -> bool {
        self.size > MOST_GIVEN
    }

    fn key(&self) -> GivenKey {
        GivenKey {
            arguments: self.arguments.clone(),
            setting: self.setting.key(),
        }
    }
}

/// Whether what a type is depends on the object or on the arguments of the declaration that states
/// it.
fn depends_on_object(term: &Term) -> bool {
    matches!(
        term.kind,
        TermKind::Parameter { .. } | TermKind::This | TermKind::Parent
    ) || term.parts().into_iter().any(depends_on_object)
}

impl DeclaredType {
    /// A type of which it is not known what its parameters stand for.
    pub const fn bare(row: Arc<DeclarationRow>) -> Self {
        Self {
            row,
            given: None,
            variant: None,
            contract: None,
        }
    }

    fn given_key(&self) -> Option<GivenKey> {
        self.given.as_ref().map(|given| given.key())
    }
}

impl ValueKind {
    pub fn key(&self) -> Key {
        match self {
            Self::Null => Key::Null,
            Self::Builtin(name) => Key::Builtin(name.clone()),
            Self::Instance(of) => {
                Key::Instance(of.row.id(), of.given_key()).seen_as(of.contract.as_ref())
            }
            Self::Itself(of) => {
                Key::Itself(of.row.id(), of.given_key()).seen_as(of.contract.as_ref())
            }
            Self::Module(module) => Key::Module(module.clone()),
            Self::Function { setting, .. } => Key::Function {
                site: setting.at.site,
                setting: setting.key(),
            },
            Self::All(parts) => Key::All(parts.iter().map(|part| part.kind.key()).collect()),
            Self::Foreign(foreign) => foreign.key(),
            Self::Unknown(gap) => Key::Unknown(gap.reason, gap.path.clone(), gap.site),
        }
    }

    /// The same type as it is told, which says nothing of its arguments.
    pub fn told_key(&self) -> Key {
        match self {
            Self::Instance(of) => Key::Instance(of.row.id(), None),
            Self::Itself(of) => Key::Itself(of.row.id(), None),
            Self::Null
            | Self::Builtin(_)
            | Self::Module(_)
            | Self::Function { .. }
            | Self::All(_)
            | Self::Foreign(_)
            | Self::Unknown(_) => self.key(),
        }
    }

    /// How many types were given to each other to make it.
    fn size(&self) -> usize {
        let of = |given: &Option<Arc<Given>>| given.as_ref().map_or(0, |given| given.size);
        match self {
            Self::Instance(DeclaredType { given, .. })
            | Self::Itself(DeclaredType { given, .. })
            | Self::Foreign(Foreign { given, .. }) => of(given),
            Self::Function { setting, .. } => setting.size(),
            Self::All(parts) => parts.iter().map(|part| part.kind.size()).sum(),
            Self::Null | Self::Builtin(_) | Self::Module(_) | Self::Unknown(_) => 0,
        }
    }

    /// The declared types that a value is of, all at once.
    pub fn declared(&self) -> Vec<&DeclaredType> {
        match self {
            Self::Instance(of) | Self::Itself(of) => vec![of],
            Self::All(parts) => parts.iter().flat_map(|part| part.kind.declared()).collect(),
            Self::Null
            | Self::Builtin(_)
            | Self::Module(_)
            | Self::Function { .. }
            | Self::Foreign(_)
            | Self::Unknown(_) => Vec::new(),
        }
    }

    /// The type as a person reads it.
    pub fn name(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Builtin(name) => name.clone(),
            Self::Instance(of) => of.row.declaration.name.clone(),
            Self::Itself(of) => format!("type {}", of.row.declaration.name),
            Self::Module(module) => format!("module {}", segments(module).join("::")),
            Self::Function { .. } => "function".to_owned(),
            Self::All(parts) => {
                let names: Vec<String> = parts.iter().map(|part| part.kind.name()).collect();
                names.join(" & ")
            }
            Self::Foreign(foreign) => foreign.written.clone(),
            Self::Unknown(gap) => gap.reason.words().to_owned(),
        }
    }

    /// The types that make it up when it is of several at once.
    pub fn parts(&self) -> &[Value] {
        match self {
            Self::All(parts) => parts,
            Self::Null
            | Self::Builtin(_)
            | Self::Instance(_)
            | Self::Itself(_)
            | Self::Module(_)
            | Self::Function { .. }
            | Self::Foreign(_)
            | Self::Unknown(_) => &[],
        }
    }

    /// The contract as which alone the type is seen.
    pub fn contract(&self) -> Option<&Value> {
        match self {
            Self::Instance(DeclaredType { contract, .. })
            | Self::Itself(DeclaredType { contract, .. })
            | Self::Foreign(Foreign { contract, .. }) => contract.as_deref(),
            Self::Null
            | Self::Builtin(_)
            | Self::Module(_)
            | Self::Function { .. }
            | Self::All(_)
            | Self::Unknown(_) => None,
        }
    }

    /// Why the type is not known; none for one that is.
    pub fn gap(&self) -> Option<&Gap> {
        match self {
            Self::Unknown(gap) => Some(gap),
            Self::Foreign(foreign) => foreign.missing.as_ref().map(|missing| &missing.gap),
            Self::Null
            | Self::Builtin(_)
            | Self::Instance(_)
            | Self::Itself(_)
            | Self::Module(_)
            | Self::Function { .. }
            | Self::All(_) => None,
        }
    }

    /// The type of the object while a member of it runs. Whoever took the member of it as of a
    /// contract, the object is all that its type is.
    pub fn as_this(&self) -> Self {
        match self {
            Self::Itself(of) | Self::Instance(of) => Self::Instance(DeclaredType {
                contract: None,
                ..of.clone()
            }),
            Self::Foreign(of) => Self::Foreign(Foreign {
                contract: None,
                ..of.clone()
            }),
            Self::Null
            | Self::Builtin(_)
            | Self::Module(_)
            | Self::Function { .. }
            | Self::All(_)
            | Self::Unknown(_) => self.clone(),
        }
    }
}

impl Foreign {
    fn key(&self) -> Key {
        Key::Foreign {
            written: self.written.clone(),
            outside: self.outside().cloned(),
            given: self.given.as_ref().map(|given| given.key()),
        }
        .seen_as(self.contract.as_ref())
    }

    /// What it is in a package whose code is not here, when that is known.
    fn outside(&self) -> Option<&OutsideTarget> {
        self.missing.as_ref()?.outside.as_ref()
    }

    /// Whether everything of this type is of the other one too. Without arguments the other one
    /// stands for all that it may be given.
    pub fn is_one_of(&self, other: &Self) -> bool {
        let is_the_same = match (&self.missing, &other.missing) {
            (None, None) => self.written == other.written,
            (Some(_), Some(_)) => self.outside().is_some() && self.outside() == other.outside(),
            (None, Some(_)) | (Some(_), None) => false,
        };
        is_the_same && (other.given.is_none() || self.key() == other.key())
    }
}

impl Value {
    pub const fn new(kind: ValueKind, trail: Trail) -> Self {
        Self { kind, trail }
    }

    pub fn unknown(gap: Gap) -> Self {
        Self::new(ValueKind::Unknown(gap), Trail::default())
    }

    /// The same type at the end of a way.
    #[must_use]
    pub fn behind(self, way: &Trail) -> Self {
        Self::new(self.kind, way.clone().then(self.trail))
    }
}

/// Leaves each type once. A value may have come by any of the ways, so that it is known no better
/// than by the weakest of them.
pub(crate) fn merge(values: Vec<Value>) -> Vec<Value> {
    merge_by(values, ValueKind::key)
}

/// The same, where this makes two types the same one.
pub(crate) fn merge_by(values: Vec<Value>, key: impl Fn(&ValueKind) -> Key) -> Vec<Value> {
    let mut merged: Vec<(Key, Value)> = Vec::new();
    for value in values {
        let key = key(&value.kind);
        let Some((_, kept)) = merged.iter_mut().find(|(known, _)| *known == key) else {
            merged.push((key, value));
            continue;
        };
        let conditions: Vec<_> = kept
            .trail
            .conditions
            .union(&value.trail.conditions)
            .cloned()
            .collect();
        if value.trail.weakness() > kept.trail.weakness() {
            *kept = value;
        }
        kept.trail.conditions.extend(conditions);
    }
    merged.into_iter().map(|(_, value)| value).collect()
}
