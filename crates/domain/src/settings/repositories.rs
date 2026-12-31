//! One repository of a project's settings: what it declares, what it answers about a path or a
//! branch, and how it is read from a settings document.

use std::collections::{BTreeMap, BTreeSet};

use super::code::{self, CodeSettings};
use super::document::{
    AreaDocument, CodeDocument, ContractDocument, HotRuleDocument, PrStatusDocument,
    ProtectedRefDocument,
};
use super::{SettingsError, radar, review};
use crate::area::{Area, AreaName, QualifiedArea};
use crate::hot_rule::{HotRuleConfig, HotRuleRefused, HotRuleRegistry, HotRuleSpec, Note, Recipe};
use crate::paths::{PathGlob, RelPath};
use crate::pr_status::PrStatusSettings;
use crate::protection::{ProtectedRef, RefKind};
use crate::radar::{BranchName, Contract};
use crate::repo::{RemoteUrl, RepoId};
use crate::slot::RepoRef;

/// One repository of a project: its remote, areas, hot-file rules, protected branches, how its
/// pull requests get a status, its published contracts, which of its areas depend on which, and its
/// published code graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSpec {
    /// The repository's id.
    pub id: RepoId,
    /// Its normalised remote. The one repository of a project that lists none has no remote.
    pub remote: Option<RemoteUrl>,
    /// Its areas, in declaration order.
    pub areas: Vec<Area>,
    /// Its hot-file rules, in declaration order.
    pub hot: Vec<HotRuleSpec>,
    /// Its branches and tags only some members may push to, in declaration order, each ref or
    /// pattern once.
    pub protected_refs: Vec<ProtectedRef>,
    /// Whether and how its pull requests get a status.
    pub pr_status: PrStatusSettings,
    /// Its published contracts, in declaration order.
    pub contracts: Vec<Contract>,
    /// For each of its areas that depends on others, those areas, of any repository; an area
    /// never depends on itself.
    pub area_deps: BTreeMap<AreaName, BTreeSet<QualifiedArea>>,
    /// Who reads its published code graph, and what is kept of it.
    pub code: CodeSettings,
}

impl RepoSpec {
    /// The area of this name.
    pub fn area(&self, name: &AreaName) -> Option<&Area> {
        self.areas.iter().find(|area| area.name == *name)
    }

    /// The first area, in declaration order, that contains the path.
    pub fn area_for(&self, path: &RelPath) -> Option<&Area> {
        self.areas.iter().find(|area| area.contains(path))
    }

    /// The first hot-file rule, in declaration order, whose globs match the path.
    pub fn hot_rule_for(&self, path: &RelPath) -> Option<&HotRuleSpec> {
        self.hot.iter().find(|rule| rule.matches(path))
    }

    /// The area the path is a path of by the repository's hot-file rules: the area of the first
    /// rule matching it, in declaration order, when that rule decides the files it matches as paths
    /// of an area (an `owner` rule), as an edit check decides the path. `None` when no rule matches
    /// or the first that does names no such area.
    pub fn hot_area_for(&self, path: &RelPath) -> Option<&QualifiedArea> {
        self.hot_rule_for(path).and_then(HotRuleSpec::as_area)
    }

    /// Whether the path is merged by hand when two branches change it: as the first hot-file rule
    /// matching it answers, and yes when none matches.
    pub fn merged_by_hand(&self, path: &RelPath) -> bool {
        self.hot_rule_for(path)
            .is_none_or(HotRuleSpec::merged_by_hand)
    }

    /// The hot-file rules that name a recipe, in declaration order: each rule's globs with the
    /// command that regenerates the files they match. Only a rule whose kind takes a recipe names
    /// one.
    pub fn recipes(&self) -> impl Iterator<Item = (&[PathGlob], &Recipe)> {
        self.hot
            .iter()
            .filter_map(|rule| rule.recipe().map(|recipe| (rule.paths(), recipe)))
    }

    /// Whether an area or a hot-file rule matches the path.
    pub fn is_governed(&self, path: &RelPath) -> bool {
        self.hot_rule_for(path).is_some() || self.area_for(path).is_some()
    }

    /// Whether it protects a branch, by its name or by a pattern; protected tags alone do not
    /// count.
    pub fn protects_branch(&self) -> bool {
        self.protected_refs
            .iter()
            .any(|rule| rule.target.kind() == RefKind::Branch)
    }

    /// Whether it protects the branch of this name.
    pub fn protects(&self, branch: &BranchName) -> bool {
        let name = format!("refs/heads/{branch}");
        self.protected_refs
            .iter()
            .any(|rule| rule.target.kind() == RefKind::Branch && rule.target.covers(&name))
    }

    /// Whether it protects branches and yet neither `main` nor `master`, the names a repository's
    /// default branch usually has: a merge then delivers its work only into a protected branch, so
    /// a pull request merged into the default branch completes no claim.
    pub fn leaves_main_unprotected(&self) -> bool {
        let covered = |name: &str| {
            self.protected_refs
                .iter()
                .any(|rule| rule.target.kind() == RefKind::Branch && rule.target.covers(name))
        };
        self.protects_branch() && !covered("refs/heads/main") && !covered("refs/heads/master")
    }

    /// The branch `name` (`refs/heads/main`, or `main`) of this repository.
    pub fn branch(&self, name: &str) -> Option<RepoRef> {
        let full = if name.starts_with("refs/") {
            name.to_owned()
        } else {
            format!("refs/heads/{name}")
        };
        RepoRef::of(self.id.clone(), &full)
    }

    /// The contracts, in declaration order, whose globs match the path.
    pub fn contracts_for<'a>(&'a self, path: &'a RelPath) -> impl Iterator<Item = &'a Contract> {
        self.contracts
            .iter()
            .filter(move |contract| contract.covers(path))
    }

    /// The area name qualified by this repository.
    pub fn qualify(&self, name: &AreaName) -> QualifiedArea {
        QualifiedArea {
            repo: self.id.clone(),
            name: name.clone(),
        }
    }
}

/// The parts of one repository as written, before validation.
pub(super) struct RepoInput<'a> {
    pub(super) id: &'a str,
    pub(super) remote: Option<&'a str>,
    pub(super) areas: &'a [AreaDocument],
    pub(super) hot: &'a [HotRuleDocument],
    pub(super) protected_refs: &'a [ProtectedRefDocument],
    pub(super) pr_status: Option<&'a PrStatusDocument>,
    pub(super) contracts: &'a [ContractDocument],
    pub(super) area_deps: &'a BTreeMap<String, Vec<String>>,
    pub(super) code: Option<&'a CodeDocument>,
}

pub(super) fn parse_repo(
    input: &RepoInput<'_>,
    hot_rules: &HotRuleRegistry,
) -> Result<RepoSpec, SettingsError> {
    let id = RepoId::parse(input.id).map_err(|error| SettingsError::RepoId {
        id: input.id.to_owned(),
        error,
    })?;
    let remote = input
        .remote
        .map(|text| {
            RemoteUrl::parse(text).map_err(|error| SettingsError::Remote {
                repo: id.clone(),
                error,
            })
        })
        .transpose()?;
    let mut areas: Vec<Area> = Vec::with_capacity(input.areas.len());
    let mut names = BTreeSet::new();
    for written in input.areas {
        let area = parse_area(&id, written)?;
        if !names.insert(area.name.clone()) {
            return Err(SettingsError::DuplicateArea {
                area: QualifiedArea {
                    repo: id,
                    name: area.name,
                },
            });
        }
        areas.push(area);
    }
    let protected_refs = review::parse_protected_refs(&id, input.protected_refs)?;
    let pr_status = review::parse_pr_status(&id, input.pr_status)?;
    let contracts = radar::parse_contracts(&id, input.contracts)?;
    let code = code::parse_code(&id, input.code)?;
    let mut repo = RepoSpec {
        id,
        remote,
        areas,
        hot: Vec::with_capacity(input.hot.len()),
        protected_refs,
        pr_status,
        contracts,
        area_deps: BTreeMap::new(),
        code,
    };
    repo.area_deps = radar::parse_area_deps(&repo, input.area_deps)?;
    for (index, written) in input.hot.iter().enumerate() {
        let rule = parse_hot_rule(&repo, index + 1, written, hot_rules)?;
        repo.hot.push(rule);
    }
    Ok(repo)
}

fn parse_area(repo: &RepoId, written: &AreaDocument) -> Result<Area, SettingsError> {
    let name = AreaName::parse(&written.name).map_err(|error| SettingsError::AreaName {
        repo: repo.clone(),
        name: written.name.clone(),
        error,
    })?;
    let qualified = || QualifiedArea {
        repo: repo.clone(),
        name: name.clone(),
    };
    if written.paths.is_empty() {
        return Err(SettingsError::AreaWithoutPaths { area: qualified() });
    }
    let paths = written
        .paths
        .iter()
        .map(|glob| {
            PathGlob::parse(glob).map_err(|error| SettingsError::AreaGlob {
                area: qualified(),
                glob: glob.clone(),
                error,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Area { name, paths })
}

fn parse_hot_rule(
    repo: &RepoSpec,
    number: usize,
    written: &HotRuleDocument,
    hot_rules: &HotRuleRegistry,
) -> Result<HotRuleSpec, SettingsError> {
    if written.paths.is_empty() {
        return Err(SettingsError::HotRuleWithoutPaths {
            repo: repo.id.clone(),
            number,
        });
    }
    let paths = written
        .paths
        .iter()
        .map(|glob| {
            PathGlob::parse(glob).map_err(|error| SettingsError::HotRuleGlob {
                repo: repo.id.clone(),
                number,
                glob: glob.clone(),
                error,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let rule_error = |error| SettingsError::HotRule {
        repo: repo.id.clone(),
        number,
        error,
    };
    let kind = hot_rules.kind(&written.kind).map_err(rule_error)?;
    let area = written
        .area
        .as_deref()
        .map(|text| {
            AreaName::parse(text)
                .ok()
                .filter(|name| repo.area(name).is_some())
                .map(|name| repo.qualify(&name))
                .ok_or_else(|| SettingsError::HotRuleArea {
                    repo: repo.id.clone(),
                    number,
                    area: text.to_owned(),
                })
        })
        .transpose()?;
    let note = written
        .note
        .as_deref()
        .map(|text| {
            Note::parse(text).map_err(|error| SettingsError::HotRuleNote {
                repo: repo.id.clone(),
                number,
                error,
            })
        })
        .transpose()?;
    let recipe = written
        .recipe
        .as_deref()
        .map(|text| {
            Recipe::parse(text).map_err(|error| SettingsError::HotRuleRecipe {
                repo: repo.id.clone(),
                number,
                error,
            })
        })
        .transpose()?;
    let rule = hot_rules
        .build(&HotRuleConfig {
            kind: &kind,
            area: area.as_ref(),
            note: note.as_ref(),
        })
        .map_err(rule_error)?;
    if recipe.is_some() && !rule.takes_recipe() {
        return Err(rule_error(HotRuleRefused::RecipeNotAllowed { kind }));
    }
    Ok(HotRuleSpec::new(paths, kind, area, note, recipe, rule))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hot_rule::RecipeError;
    use crate::paths::PathGlobError;
    use crate::settings::ProjectSettings;
    use crate::testing::{document, settings};

    fn refusal(json: &str) -> SettingsError {
        ProjectSettings::parse(&document(json), &HotRuleRegistry::standard()).unwrap_err()
    }

    #[test]
    fn area_rules() {
        assert_eq!(
            refusal(
                r#"{"areas":[{"name":"billing","paths":["a/**"]},{"name":"billing","paths":["b/**"]}]}"#
            ),
            SettingsError::DuplicateArea {
                area: QualifiedArea::parse("default:billing").unwrap()
            }
        );
        assert_eq!(
            refusal(r#"{"areas":[{"name":"billing","paths":[]}]}"#),
            SettingsError::AreaWithoutPaths {
                area: QualifiedArea::parse("default:billing").unwrap()
            }
        );
        assert_eq!(
            refusal(r#"{"areas":[{"name":"billing"}]}"#),
            SettingsError::AreaWithoutPaths {
                area: QualifiedArea::parse("default:billing").unwrap()
            }
        );
        assert!(matches!(
            refusal(r#"{"areas":[{"name":"Billing","paths":["a/**"]}]}"#),
            SettingsError::AreaName { .. }
        ));
        assert!(matches!(
            refusal(r#"{"areas":[{"name":"billing","paths":["/abs/**"]}]}"#),
            SettingsError::AreaGlob {
                error: PathGlobError::Absolute,
                ..
            }
        ));
    }

    #[test]
    fn hot_rule_rules() {
        let areas = r#""areas":[{"name":"billing","paths":["packages/billing/**"]}]"#;
        let with_hot = |hot: &str| format!("{{{areas},\"hot\":[{hot}]}}");
        assert_eq!(
            refusal(&with_hot(r#"{"paths":[],"kind":"free"}"#)),
            SettingsError::HotRuleWithoutPaths {
                repo: RepoId::implicit(),
                number: 1
            }
        );
        assert!(matches!(
            refusal(&with_hot(r#"{"paths":["x"],"kind":"lock"}"#)),
            SettingsError::HotRule {
                number: 1,
                error: HotRuleRefused::UnknownKind { .. },
                ..
            }
        ));
        assert_eq!(
            refusal(&with_hot(
                r#"{"paths":["x"],"kind":"free"},{"paths":["y"],"kind":"owner","area":"search"}"#
            )),
            SettingsError::HotRuleArea {
                repo: RepoId::implicit(),
                number: 2,
                area: "search".to_owned()
            }
        );
        assert!(matches!(
            refusal(&with_hot(r#"{"paths":["y"],"kind":"owner"}"#)),
            SettingsError::HotRule {
                error: HotRuleRefused::AreaRequired { .. },
                ..
            }
        ));
        assert!(matches!(
            refusal(&with_hot(
                r#"{"paths":["y"],"kind":"free","area":"billing"}"#
            )),
            SettingsError::HotRule {
                error: HotRuleRefused::AreaNotAllowed { .. },
                ..
            }
        ));
        assert!(matches!(
            refusal(&with_hot(r#"{"paths":["y"],"kind":"free","note":"  "}"#)),
            SettingsError::HotRuleNote { .. }
        ));
        assert!(matches!(
            refusal(&with_hot(r#"{"paths":["y/"],"kind":"free"}"#)),
            SettingsError::HotRuleGlob { .. }
        ));
        let parsed = settings(&with_hot(
            r#"{"paths":["y"],"kind":"owner","area":"billing","note":"ask the holder"}"#,
        ));
        let rule = &parsed.repos()[0].hot[0];
        assert_eq!(rule.kind().as_str(), "owner");
        assert_eq!(
            rule.area(),
            Some(&QualifiedArea::parse("default:billing").unwrap())
        );
        assert_eq!(rule.note().map(Note::as_str), Some("ask the holder"));
    }

    #[test]
    fn a_regenerate_rule_names_its_recipe_and_writes_it_back_unchanged() {
        let json = r#"{"hot":[{"paths":["**/*.lock"],"kind":"regenerate","note":"never merge it",
                        "recipe":"  cargo generate-lockfile  "},
                       {"paths":["gen/**"],"kind":"regenerate"}]}"#;
        let parsed = settings(json);
        let hot = &parsed.repos()[0].hot;
        assert_eq!(
            hot[0].recipe().map(Recipe::as_str),
            Some("cargo generate-lockfile")
        );
        assert_eq!(hot[0].note().map(Note::as_str), Some("never merge it"));
        assert_eq!(hot[1].recipe(), None);
        let document = parsed.to_document();
        assert_eq!(
            document.hot[0].recipe.as_deref(),
            Some("cargo generate-lockfile")
        );
        assert_eq!(document.hot[1].recipe, None);
        assert_eq!(
            ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap(),
            parsed
        );
        let other = settings(
            r#"{"hot":[{"paths":["**/*.lock"],"kind":"regenerate","note":"never merge it",
                        "recipe":"make lock"},
                       {"paths":["gen/**"],"kind":"regenerate"}]}"#,
        );
        assert_ne!(
            other, parsed,
            "a changed recipe is a change of the settings"
        );
    }

    #[test]
    fn a_recipe_is_one_short_line_on_a_kind_that_takes_one() {
        let areas = r#""areas":[{"name":"billing","paths":["packages/billing/**"]}]"#;
        let with_hot = |hot: &str| format!("{{{areas},\"hot\":[{hot}]}}");
        let long = "r".repeat(201);
        for recipe in ["", "   ", "make\\nmake check", long.as_str()] {
            let hot = format!(
                r#"{{"paths":["x"],"kind":"free"}},{{"paths":["y"],"kind":"regenerate","recipe":"{recipe}"}}"#
            );
            assert_eq!(
                refusal(&with_hot(&hot)),
                SettingsError::HotRuleRecipe {
                    repo: RepoId::implicit(),
                    number: 2,
                    error: RecipeError::Malformed,
                },
                "{recipe:?}"
            );
        }
        for (name, area) in [
            ("owner", r#","area":"billing""#),
            ("warn-shared", ""),
            ("free", ""),
        ] {
            let hot = format!(r#"{{"paths":["y"],"kind":"{name}"{area},"recipe":"make gen"}}"#);
            let refused = refusal(&with_hot(&hot));
            let kind = HotRuleRegistry::standard().kind(name).unwrap();
            assert_eq!(
                refused,
                SettingsError::HotRule {
                    repo: RepoId::implicit(),
                    number: 1,
                    error: HotRuleRefused::RecipeNotAllowed { kind },
                },
                "{name}"
            );
            assert_eq!(
                refused.to_string(),
                format!("hot rule 1 of repository 'default': a '{name}' rule takes no recipe")
            );
        }
    }

    #[derive(Debug)]
    struct Quiet;

    impl crate::hot_rule::HotRule for Quiet {
        fn decide(&self, _ctx: &crate::hot_rule::HotContext<'_>) -> crate::hot_rule::HotDecision {
            crate::hot_rule::HotDecision::Decide(crate::edit::Verdict::Allowed)
        }
    }

    #[test]
    fn a_kind_registered_later_takes_no_recipe_unless_it_says_so() {
        fn build(
            _config: &HotRuleConfig<'_>,
        ) -> Result<std::sync::Arc<dyn crate::hot_rule::HotRule>, HotRuleRefused> {
            Ok(std::sync::Arc::new(Quiet))
        }
        let registry = HotRuleRegistry::standard().with("quiet", build);
        let refused = ProjectSettings::parse(
            &document(r#"{"hot":[{"paths":["y"],"kind":"quiet","recipe":"make gen"}]}"#),
            &registry,
        )
        .unwrap_err();
        assert_eq!(
            refused,
            SettingsError::HotRule {
                repo: RepoId::implicit(),
                number: 1,
                error: HotRuleRefused::RecipeNotAllowed {
                    kind: registry.kind("quiet").unwrap()
                },
            }
        );
        assert!(
            ProjectSettings::parse(
                &document(r#"{"hot":[{"paths":["y"],"kind":"quiet"}]}"#),
                &registry
            )
            .is_ok()
        );
    }

    #[test]
    fn a_repository_lists_the_recipes_of_its_own_rules_in_declaration_order() {
        let parsed = settings(
            r#"{"repos":[
                {"id":"api","remote":"example.com/acme/api",
                 "hot":[{"paths":["**/*.lock","lock/**"],"kind":"regenerate","recipe":"make lock"},
                        {"paths":["config/**"],"kind":"warn-shared"},
                        {"paths":["dist/**"],"kind":"regenerate"},
                        {"paths":["gen/**"],"kind":"regenerate","recipe":"make gen"}]},
                {"id":"web","remote":"example.com/acme/web",
                 "hot":[{"paths":["build/**"],"kind":"regenerate","recipe":"npm run build"}]}]}"#,
        );
        let listed = |repo: &RepoSpec| -> Vec<(Vec<String>, String)> {
            repo.recipes()
                .map(|(paths, recipe)| {
                    (
                        paths.iter().map(ToString::to_string).collect(),
                        recipe.to_string(),
                    )
                })
                .collect()
        };
        assert_eq!(
            listed(&parsed.repos()[0]),
            [
                (
                    vec!["**/*.lock".to_owned(), "lock/**".to_owned()],
                    "make lock".to_owned()
                ),
                (vec!["gen/**".to_owned()], "make gen".to_owned()),
            ]
        );
        assert_eq!(
            listed(&parsed.repos()[1]),
            [(vec!["build/**".to_owned()], "npm run build".to_owned())]
        );
        assert!(listed(&settings("{}").repos()[0]).is_empty());
    }

    #[test]
    fn repository_rules() {
        assert_eq!(
            refusal(
                r#"{"areas":[{"name":"a","paths":["a/**"]}],"repos":[{"id":"api","remote":"example.com/acme/api"}]}"#
            ),
            SettingsError::MixedLayout
        );
        assert_eq!(
            refusal(
                r#"{"hot":[{"paths":["x"],"kind":"free"}],"repos":[{"id":"api","remote":"example.com/acme/api"}]}"#
            ),
            SettingsError::MixedLayout
        );
        assert_eq!(
            refusal(
                r#"{"repos":[{"id":"api","remote":"example.com/acme/api"},{"id":"api","remote":"example.com/acme/web"}]}"#
            ),
            SettingsError::DuplicateRepo {
                repo: RepoId::parse("api").unwrap()
            }
        );
        assert_eq!(
            refusal(
                r#"{"repos":[{"id":"api","remote":"example.com/acme/api"},{"id":"web","remote":"git@example.com:Acme/API.git"}]}"#
            ),
            SettingsError::DuplicateRemote {
                remote: RemoteUrl::parse("example.com/acme/api").unwrap()
            }
        );
        assert!(matches!(
            refusal(r#"{"repos":[{"id":"API","remote":"example.com/acme/api"}]}"#),
            SettingsError::RepoId { .. }
        ));
        assert!(matches!(
            refusal(r#"{"repos":[{"id":"api","remote":"/srv/api"}]}"#),
            SettingsError::Remote { .. }
        ));
    }

    #[test]
    fn a_path_is_merged_by_hand_unless_the_first_hot_rule_matching_it_says_otherwise() {
        let parsed = settings(
            r#"{"areas":[{"name":"billing","paths":["src/billing/**"]}],
                "hot":[{"paths":["composer.lock"],"kind":"regenerate"},
                       {"paths":["src/billing/rates.lock"],"kind":"warn-shared"},
                       {"paths":["**/*.lock"],"kind":"regenerate"}]}"#,
        );
        let repo = &parsed.repos()[0];
        let rel = |text: &str| RelPath::parse(text).unwrap();
        assert!(
            repo.merged_by_hand(&rel("src/billing/round.rs")),
            "no rule matches it"
        );
        assert!(!repo.merged_by_hand(&rel("composer.lock")));
        assert!(!repo.merged_by_hand(&rel("web/yarn.lock")));
        assert!(
            repo.merged_by_hand(&rel("src/billing/rates.lock")),
            "the first rule matching it decides, though a later regenerate glob matches it too"
        );
    }
}
