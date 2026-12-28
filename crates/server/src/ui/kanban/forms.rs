//! What the board's forms choose from and what they have to say beforehand, as the project's settings
//! and its labels have it.

use serde::Serialize;

use yw_app::records::KeptLabel;
use yw_domain::item::{ItemRepository, Severity, Stage};
use yw_domain::settings::{ListKind, ProjectSettings, TrackerSettings};
use yw_domain::tracker::{Publication, PublishCase, PublishDecision, decide_publish};

use crate::views::labels::LabelView;

/// Every severity, the most severe first.
const SEVERITIES: [Severity; 4] = [Severity::S1, Severity::S2, Severity::S3, Severity::S4];

/// What the forms are drawn from.
#[derive(Debug, Serialize)]
pub(super) struct Forms {
    modules: Vec<String>,
    environments: Vec<String>,
    work_types: Vec<String>,
    severities: [Severity; 4],
    repositories: Vec<String>,
    /// Every area, `repo:name`.
    areas: Vec<String>,
    /// The project's labels, by name.
    labels: Vec<LabelView>,
    /// Which items the project's tracker gets an issue for; none in a project that writes to no
    /// tracker.
    tracker: Option<Opens>,
}

impl Forms {
    /// The forms of a project with these settings and labels.
    pub(super) fn of(settings: &ProjectSettings, labels: Vec<KeptLabel>) -> Self {
        let names = |list| settings.lists().names(list).to_vec();
        Self {
            modules: names(ListKind::Modules),
            environments: names(ListKind::Environments),
            work_types: names(ListKind::WorkTypes),
            severities: SEVERITIES,
            repositories: settings
                .repos()
                .iter()
                .map(|repo| repo.id.to_string())
                .collect(),
            areas: settings
                .repos()
                .iter()
                .flat_map(|repo| {
                    repo.areas
                        .iter()
                        .map(|area| format!("{}:{}", repo.id, area.name))
                })
                .collect(),
            labels: labels.into_iter().map(LabelView::of).collect(),
            tracker: settings.tracker().map(Opens::of),
        }
    }
}

/// The items nobody claimed yet that get an issue in the tracker without anyone asking for it. A
/// claim opens the issue of any item.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Opens {
    /// Whether every item gets one, also one without a severity.
    always: bool,
    /// The severities whose items get one.
    severities: Vec<Severity>,
}

impl Opens {
    fn of(tracker: &TrackerSettings) -> Self {
        let opens = |severity| {
            let case = PublishCase {
                publication: &Publication::Unpublished,
                stage: Stage::Open,
                claiming: false,
                severity,
                asked: false,
                repository: &ItemRepository::Unnamed,
            };
            matches!(decide_publish(&case, tracker), PublishDecision::Now(_))
        };
        Self {
            always: opens(None),
            severities: SEVERITIES
                .into_iter()
                .filter(|severity| opens(Some(*severity)))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use yw_domain::hot_rule::HotRuleRegistry;

    use super::*;

    fn opens(publish: serde_json::Value) -> Option<Opens> {
        let document = serde_json::from_value(json!({
            "repos": [{"id": "api", "remote": "https://github.com/acme/widgets"}],
            "tracker": {
                "kind": "github",
                "board": {"owner": "acme", "number": 1, "owner_type": "organization"},
                "repos": ["acme/widgets"],
                "default_repo": "acme/widgets",
                "reader": "alice",
                "publish": publish
            }
        }))
        .unwrap();
        let settings = ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap();
        Forms::of(&settings, Vec::new()).tracker
    }

    #[test]
    fn the_forms_know_which_items_get_an_issue_without_anyone_asking() {
        assert_eq!(
            opens(json!({"when": "claimed_or_severity", "min_severity": "S2"})),
            Some(Opens {
                always: false,
                severities: vec![Severity::S1, Severity::S2]
            })
        );
        assert_eq!(
            opens(json!({"when": "always", "min_severity": "S1"})),
            Some(Opens {
                always: true,
                severities: SEVERITIES.to_vec()
            })
        );
    }
}
