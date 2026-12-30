//! Which repository is meant.

use serde_json::{Value, json};
use yw_client::api::CodeCatalogue;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::settings::{ProjectSettings, SettingsDocument};

use super::{known_as, read_as};

/// The id of a repository, the path of its remote, and whether its graph is open to the caller.
const REPOSITORIES: [(&str, &str, bool); 5] = [
    ("billing", "acme/api", true),
    ("legacy", "other/api", true),
    ("old", "acme/shop", true),
    ("site", "acme/old", true),
    ("web", "acme/web", false),
];

fn settings() -> ProjectSettings {
    let repos = REPOSITORIES.map(|(id, path, _)| {
        let remote = format!("https://github.com/{path}.git");
        json!({"id": id, "remote": remote})
    });
    let document: SettingsDocument = serde_json::from_value(json!({ "repos": repos })).unwrap();
    ProjectSettings::parse(&document, &HotRuleRegistry::standard()).unwrap()
}

fn catalogue() -> CodeCatalogue {
    let repositories: [Value; 5] = REPOSITORIES.map(|(id, _, readable)| {
        let branch = json!({"name": "main", "ground": "settings"});
        json!({"repository": id, "readable": readable, "texts": false, "branch": branch, "targets": []})
    });
    serde_json::from_value(json!({ "repositories": repositories })).unwrap()
}

#[test]
fn a_repository_is_named_by_its_id_or_by_the_end_of_its_address() {
    let (settings, catalogue) = (settings(), catalogue());
    let cases = [
        ("billing", Ok("billing")),
        // An id counts before the end of another one's address.
        ("old", Ok("old")),
        ("Acme/old", Ok("site")),
        ("github.com/other/api.git", Ok("legacy")),
        ("api", Err("ambiguous_repository")),
        // Not a whole part.
        ("ther/api", Err("unknown_repository")),
        ("", Err("unknown_repository")),
        // It is there, and closed.
        ("web", Err("unknown_repository")),
    ];
    for (text, meant) in cases {
        let named = read_as(text, &catalogue, &settings);
        let named = named.as_ref().map(|one| one.repository.as_str());
        assert_eq!(named.map_err(|error| error.code.as_str()), meant, "{text}");
    }
    let published = known_as("web", &catalogue, &settings).unwrap();
    assert_eq!(published.repository.as_str(), "web");
}
