//! The areas that an importer hints for an item, resolved to those that the project declares.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::ItemRepository;
use crate::area::{AreaName, QualifiedArea};
use crate::settings::{AreaLookupError, ProjectSettings};

/// Why an area of a hint was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HintDropped {
    /// The text is no area name.
    Malformed,
    /// No repository of the project declares it.
    Undeclared,
    /// Several repositories declare an area of that name, and the item's own repository is not
    /// one of them.
    Ambiguous,
}

/// An area of a hint that was left out, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedHint {
    /// The text as given.
    pub text: String,
    /// Why.
    pub reason: HintDropped,
}

/// The areas of a hint the project declares, and the ones left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HintResolution {
    /// The areas kept, qualified by their repository.
    pub areas: BTreeSet<QualifiedArea>,
    /// The texts left out, in the order given.
    pub dropped: Vec<DroppedHint>,
}

/// Resolves the areas an importer hints for an item of `repository`. A bare name is the item's own
/// repository's area when that repository declares it, else the one area of that name the project
/// declares. An area the project does not declare is left out with a note, never refused: a hint
/// only advises.
pub fn resolve_hint(
    texts: &[String],
    repository: &ItemRepository,
    settings: &ProjectSettings,
) -> HintResolution {
    let own = match repository {
        ItemRepository::Listed(repo) => settings.repo(repo),
        ItemRepository::Unlisted(_) | ItemRepository::Unnamed if !settings.lists_repositories() => {
            settings.repos().first()
        }
        ItemRepository::Unlisted(_) | ItemRepository::Unnamed => None,
    };
    let mut resolution = HintResolution::default();
    for text in texts {
        let in_own = AreaName::parse(text).ok().and_then(|name| {
            own.filter(|repo| repo.area(&name).is_some())
                .map(|repo| repo.qualify(&name))
        });
        let resolved = in_own.map_or_else(|| settings.resolve_area(text), Ok);
        match resolved {
            Ok(area) => {
                resolution.areas.insert(area);
            }
            Err(error) => resolution.dropped.push(DroppedHint {
                text: text.clone(),
                reason: match error {
                    AreaLookupError::Malformed { .. } => HintDropped::Malformed,
                    AreaLookupError::NotFound { .. } => HintDropped::Undeclared,
                    AreaLookupError::Ambiguous { .. } => HintDropped::Ambiguous,
                },
            }),
        }
    }
    resolution
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::RepoId;

    fn hint(
        texts: &[&str],
        repository: &ItemRepository,
        settings: &ProjectSettings,
    ) -> HintResolution {
        let texts: Vec<String> = texts.iter().map(|t| (*t).to_owned()).collect();
        resolve_hint(&texts, repository, settings)
    }

    #[test]
    fn a_hint_keeps_the_declared_areas_and_drops_the_rest_with_a_note() {
        let settings = crate::testing::two_repo_settings();
        let web = ItemRepository::Listed(RepoId::parse("web").unwrap());
        let resolution = hint(
            &[
                "billing",
                "search",
                "api:billing-docs",
                "nowhere",
                "Not An Area",
                "web:search",
            ],
            &web,
            &settings,
        );
        let kept: Vec<String> = resolution.areas.iter().map(ToString::to_string).collect();
        assert_eq!(kept, ["api:billing-docs", "api:search", "web:billing"]);
        assert_eq!(
            resolution.dropped,
            [
                DroppedHint {
                    text: "nowhere".to_owned(),
                    reason: HintDropped::Undeclared
                },
                DroppedHint {
                    text: "Not An Area".to_owned(),
                    reason: HintDropped::Malformed
                },
                DroppedHint {
                    text: "web:search".to_owned(),
                    reason: HintDropped::Undeclared
                },
            ]
        );
    }

    #[test]
    fn a_bare_name_two_repositories_declare_is_dropped_unless_the_item_says_which() {
        let settings = crate::testing::two_repo_settings();
        let unnamed = hint(&["billing"], &ItemRepository::Unnamed, &settings);
        assert!(unnamed.areas.is_empty());
        assert_eq!(unnamed.dropped[0].reason, HintDropped::Ambiguous);
        let api = hint(
            &["billing"],
            &ItemRepository::Listed(RepoId::parse("api").unwrap()),
            &settings,
        );
        assert_eq!(
            api.areas
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["api:billing"]
        );
    }

    #[test]
    fn a_single_repository_project_qualifies_a_bare_name_with_its_repository() {
        let settings = crate::testing::settings(
            r#"{"areas":[{"name":"billing","paths":["packages/billing/**"]}]}"#,
        );
        let resolution = hint(&["billing"], &ItemRepository::Unnamed, &settings);
        assert_eq!(
            resolution
                .areas
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["default:billing"]
        );
        assert!(resolution.dropped.is_empty());
    }
}
