//! Which kinds of declarations a use of a name can mean.

use yw_code_model::facts::{Declaration, DeclarationKind, ReferenceRole, Target};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Language;
use yw_code_model::reader::{DeclarationRow, ReferenceRow};
use yw_code_model::terms::{Origin, TermKind};

use crate::modules::share_names;

/// What a name is looked for as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Wanted {
    /// Something that is called by its name.
    Called,
    /// A member that is called. Where fields have a space of their own, one that holds a function is
    /// not what the name of a method means.
    CalledMember,
    /// A type.
    Type,
    /// A type or a module: whatever can hold the name that is behind it.
    Holder,
    /// A member that is read or written as a field.
    Field,
    /// Anything that can stand for a value.
    Value,
    /// A macro.
    Macro,
    /// Whatever has the name.
    Anything,
}

impl Wanted {
    /// What a reference looks for. In Python a type is a value as every other one, and a variable may
    /// hold it.
    pub fn by(row: &ReferenceRow) -> Self {
        match (row.reference.role, &row.reference.target) {
            (ReferenceRole::Type | ReferenceRole::Supertype, _)
                if row.file.language == Language::python() =>
            {
                Self::Value
            }
            (ReferenceRole::Call, Target::Member { .. }) => Self::CalledMember,
            (ReferenceRole::Call, Target::Path(_) | Target::Dynamic) => Self::Called,
            (ReferenceRole::Value, _) => Self::Value,
            (ReferenceRole::Type | ReferenceRole::Supertype, _) => Self::Type,
            (ReferenceRole::Field, _) => Self::Field,
            (ReferenceRole::Import, _) => Self::Anything,
            (ReferenceRole::Macro, _) => Self::Macro,
        }
    }

    /// Whether a declaration of this kind can be meant. A block of an implementation has the name of
    /// its type and is never meant by it.
    pub const fn admits(self, kind: DeclarationKind) -> bool {
        use DeclarationKind::{
            Alias, Constant, Enum, Field, Function, Implementation, Interface, Method, Other,
            Trait, Type, Variant,
        };
        match self {
            Self::Called => matches!(
                kind,
                Function | Method | Constant | Type | Enum | Variant | Alias | Other
            ),
            Self::CalledMember => matches!(kind, Function | Method | Type | Variant | Other),
            // Where a variant is made or matched, its name stands where the name of a type does.
            Self::Type | Self::Holder => matches!(
                kind,
                Type | Interface | Trait | Enum | Variant | Alias | Other
            ),
            Self::Field => matches!(kind, Field | Constant | Variant | Other),
            Self::Value => matches!(
                kind,
                Function | Method | Field | Constant | Type | Enum | Variant | Alias | Other
            ),
            Self::Macro => matches!(kind, Function | Other),
            Self::Anything => !matches!(kind, Implementation),
        }
    }

    /// Whether a declaration can be meant. A function and a macro of one name stand apart, and only
    /// the macro is called as one.
    pub fn means(self, declaration: &Declaration) -> bool {
        self.admits(declaration.kind) && (self != Self::Macro || may_be_a_macro(declaration))
    }

    /// The same where fields and methods share one space of names, so that whoever takes one of them
    /// takes the other just so.
    #[must_use]
    pub const fn in_one_space(self) -> Self {
        match self {
            Self::Called | Self::CalledMember | Self::Field | Self::Value => Self::Value,
            Self::Type | Self::Holder | Self::Macro | Self::Anything => self,
        }
    }

    /// Whether a declaration can be meant, by its kind and its language.
    pub fn may_mean(self, row: &DeclarationRow) -> bool {
        let is_member = row.declaration.container.is_some();
        let wanted = if is_member && share_names(&row.file.language) {
            self.in_one_space()
        } else {
            self
        };
        wanted.means(&row.declaration)
    }

    /// The same where the name is taken of a module, which has no members of its own.
    #[must_use]
    pub const fn in_module(self) -> Self {
        match self {
            Self::CalledMember => Self::Called,
            Self::Field => Self::Value,
            Self::Called
            | Self::Type
            | Self::Holder
            | Self::Value
            | Self::Macro
            | Self::Anything => self,
        }
    }

    /// Whether the name of a module can be meant.
    pub const fn admits_modules(self) -> bool {
        match self {
            Self::Value | Self::Holder | Self::Anything => true,
            Self::Called | Self::CalledMember | Self::Type | Self::Field | Self::Macro => false,
        }
    }
}

/// Whether a declaration is a macro, or of a kind that is not known. A macro is stated as a function of
/// which no text says what it gives, only that this is hidden.
fn may_be_a_macro(declaration: &Declaration) -> bool {
    let result = &declaration.result;
    declaration.kind != DeclarationKind::Function
        || (result.origin == Origin::Inferred
            && result.kind == TermKind::Unknown(GapReason::MacroCall))
}

/// Whether a declaration has members and can be the type of a value.
pub(crate) const fn is_type(kind: DeclarationKind) -> bool {
    use DeclarationKind::{Enum, Interface, Trait, Type};
    matches!(kind, Type | Interface | Trait | Enum)
}

/// Whether a declaration only promises members to those that fulfil it.
pub(crate) const fn is_contract(kind: DeclarationKind) -> bool {
    matches!(kind, DeclarationKind::Interface | DeclarationKind::Trait)
}

/// Whether a declaration holds a value that is stated, and is none itself.
pub(crate) const fn holds_a_value(kind: DeclarationKind) -> bool {
    matches!(kind, DeclarationKind::Field | DeclarationKind::Constant)
}
