//! What a project says of its knowledge base, validated and written back.

use super::SettingsError;
use super::document::{KnowledgeDocument, KnowledgeRoleDocument, KnowledgeSupersededDocument};
use crate::document::{DocumentPath, DocumentRole, RoleRule, RoleSign, SupersededSign};

/// The most rules of roles.
const MOST_ROLES: usize = 100;

/// Whether the project keeps its documents on the server, and what they are to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnowledgeSettings {
    /// Whether it does.
    pub enabled: bool,
    /// Which documents have a role; the first rule that fits tells.
    pub roles: Vec<RoleRule>,
    /// What tells that another document took the place of one.
    pub superseded: SupersededSign,
}

impl KnowledgeSettings {
    /// The role of the document at `path`; `says` tells whether a field of its metadata, named first, has a
    /// value.
    pub fn role_of(&self, path: &DocumentPath, says: impl Fn(&str, &str) -> bool) -> DocumentRole {
        let fits = self.roles.iter().find(|rule| rule.sign.is_of(path, &says));
        fits.map_or_else(DocumentRole::default, |rule| rule.role)
    }
}

/// Validates what is written of the knowledge base.
pub(super) fn parse_knowledge(
    document: Option<&KnowledgeDocument>,
) -> Result<KnowledgeSettings, SettingsError> {
    let Some(document) = document else {
        return Ok(KnowledgeSettings::default());
    };
    if document.roles.len() > MOST_ROLES {
        return Err(SettingsError::KnowledgeRoles { most: MOST_ROLES });
    }
    let rules = document.roles.iter().zip(1..).map(|(rule, number)| {
        let (folder, field, value) = (&rule.folder, &rule.field, &rule.value);
        RoleSign::parse(folder.as_deref(), field.as_deref(), value.as_deref())
            .map(|sign| RoleRule {
                sign,
                role: rule.role,
            })
            .map_err(|error| SettingsError::KnowledgeRole { number, error })
    });
    let superseded = document.superseded.as_ref();
    let superseded = superseded.map(|sign| SupersededSign::parse(&sign.field, &sign.value));
    Ok(KnowledgeSettings {
        enabled: document.enabled,
        roles: rules.collect::<Result<_, _>>()?,
        superseded: superseded
            .transpose()
            .map_err(SettingsError::KnowledgeSuperseded)?
            .unwrap_or_default(),
    })
}

/// What is said of the knowledge base written back; nothing when all is the default.
pub(super) fn knowledge_document(knowledge: &KnowledgeSettings) -> Option<KnowledgeDocument> {
    let rules = knowledge.roles.iter().map(|rule| {
        let role = rule.role;
        match &rule.sign {
            RoleSign::Folder(folder) => KnowledgeRoleDocument {
                folder: Some(folder.to_string()),
                field: None,
                value: None,
                role,
            },
            RoleSign::Field { name, value } => KnowledgeRoleDocument {
                folder: None,
                field: Some(name.clone()),
                value: Some(value.clone()),
                role,
            },
        }
    });
    (*knowledge != KnowledgeSettings::default()).then(|| KnowledgeDocument {
        enabled: knowledge.enabled,
        roles: rules.collect(),
        superseded: (knowledge.superseded != SupersededSign::default()).then(|| {
            KnowledgeSupersededDocument {
                field: knowledge.superseded.field().to_owned(),
                value: knowledge.superseded.begins().to_owned(),
            }
        }),
    })
}
