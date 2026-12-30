//! Which kinds of declarations a use of a name can mean.

use yw_code_model::facts::{DeclarationKind, ReferenceRole, Target};

/// What a name is looked for as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// Something that is called by its name.
    Called,
    /// A member that is called. A field that holds a function is not what the name of a method means.
    CalledMember,
    /// A type.
    Type,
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
    /// What a reference looks for.
    pub const fn by(role: ReferenceRole, target: &Target) -> Self {
        match (role, target) {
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
            Self::Type => matches!(kind, Type | Interface | Trait | Enum | Alias | Other),
            Self::Field => matches!(kind, Field | Constant | Variant | Other),
            Self::Value => matches!(
                kind,
                Function | Method | Field | Constant | Type | Enum | Variant | Alias | Other
            ),
            Self::Macro => matches!(kind, Function | Other),
            Self::Anything => !matches!(kind, Implementation),
        }
    }

    /// Whether the name of a module can be meant.
    pub const fn admits_modules(self) -> bool {
        match self {
            Self::Value | Self::Anything => true,
            Self::Called | Self::CalledMember | Self::Type | Self::Field | Self::Macro => false,
        }
    }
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
