//! The settings with what an older client cannot read left out.

use super::{
    CodeSettings, DEFAULT_GRANT_AFTER, DEFAULT_IDLE_AREA_AFTER, KnowledgeSettings, ProjectSettings,
    default_release_after,
};
use crate::hot_rule::HotRuleSpec;
use crate::protection::RefKind;
use crate::slot::SlotCatalog;

impl ProjectSettings {
    /// The same settings with every protected tag left out and the protected branches kept: what
    /// a reader that knows protected branches only can parse.
    #[must_use]
    pub fn without_protected_tags(&self) -> Self {
        let mut kept = self.clone();
        for repo in &mut kept.repos {
            repo.protected_refs
                .retain(|rule| rule.target.kind() == RefKind::Branch);
        }
        kept
    }

    /// The same settings with every hot-file rule's recipe left out and the rules themselves
    /// kept: what a reader that knows no recipe can parse.
    #[must_use]
    pub fn without_recipes(&self) -> Self {
        let mut kept = self.clone();
        for repo in &mut kept.repos {
            repo.hot = std::mem::take(&mut repo.hot)
                .into_iter()
                .map(HotRuleSpec::without_recipe)
                .collect();
        }
        kept
    }

    /// The same settings with what every repository says of its code graph set to its default: what a
    /// reader that knows no code graph can parse, since [`ProjectSettings::to_document`] leaves the
    /// default out.
    #[must_use]
    pub fn without_code(&self) -> Self {
        let mut kept = self.clone();
        for repo in &mut kept.repos {
            repo.code = CodeSettings::default();
        }
        kept
    }

    /// The same settings with nothing said of the knowledge base: what a reader that knows none can parse.
    #[must_use]
    pub fn without_knowledge(&self) -> Self {
        Self {
            knowledge: KnowledgeSettings::default(),
            ..self.clone()
        }
    }

    /// The same settings with every branch pattern left out — each protected ref that covers
    /// branches by a prefix, and each frozen ref of a slot that does — and the branches named
    /// exactly, the tags and the slots themselves kept: what a reader that knows branches by their
    /// exact names only can parse.
    #[must_use]
    pub fn without_branch_patterns(&self) -> Self {
        let mut kept = self.clone();
        for repo in &mut kept.repos {
            repo.protected_refs.retain(|rule| {
                rule.target.kind() == RefKind::Tag || rule.target.prefix().is_none()
            });
        }
        let slots = self
            .slots
            .slots()
            .iter()
            .cloned()
            .map(|mut spec| {
                spec.freezes.retain(|frozen| frozen.prefix().is_none());
                spec
            })
            .collect();
        kept.slots = SlotCatalog::new(slots);
        kept
    }

    /// The same settings with every setting that decides how the server ends claims, takes areas
    /// from them, or grants edits in them on a holder's behalf on its own set to its default: what
    /// a reader that knows none of them can parse, since [`ProjectSettings::to_document`] leaves a
    /// setting at its default out. The claims' liveness, the areas and every other setting are
    /// kept.
    #[must_use]
    pub fn without_claim_endings(&self) -> Self {
        Self {
            release_after: default_release_after(self.stale_after),
            idle_area_after: DEFAULT_IDLE_AREA_AFTER,
            free_areas_at: Vec::new(),
            grant_after: DEFAULT_GRANT_AFTER,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use crate::testing::settings;

    #[test]
    fn without_claim_endings_the_release_delay_is_the_default_and_everything_else_stays() {
        let written = settings(
            r#"{"stale_after":"2d","release_after":"20d","idle_area_after":"30d",
                "free_areas_at":["Ready for QA"],"grant_after":"20m","yield_escalates_after":"1h",
                "areas":[{"name":"billing","paths":["packages/billing/**"]}]}"#,
        );
        let older = written.without_claim_endings();
        assert_eq!(older.release_after(), Duration::days(7));
        assert_eq!(older.idle_area_after(), Duration::days(7));
        assert!(older.free_areas_at().is_empty());
        assert_eq!(older.grant_after(), Duration::minutes(10));
        assert_eq!(older.stale_after(), written.stale_after());
        let mut expected = written.to_document();
        assert_eq!(expected.idle_area_after.as_deref(), Some("30d"));
        assert_eq!(expected.free_areas_at, ["Ready for QA"]);
        assert_eq!(expected.grant_after.as_deref(), Some("20m"));
        expected.release_after = None;
        expected.idle_area_after = None;
        expected.free_areas_at = Vec::new();
        expected.grant_after = None;
        assert_eq!(older.to_document(), expected);
        let late = settings(r#"{"stale_after":"10d","release_after":"30d"}"#);
        assert_eq!(
            late.without_claim_endings().release_after(),
            Duration::days(11),
            "the default follows the stale delay, so what an older reader gets still parses"
        );
        let plain = settings(r#"{"stale_after":"2d"}"#);
        assert_eq!(plain.without_claim_endings(), plain);
    }

    #[test]
    fn without_recipes_every_hot_rule_keeps_everything_but_its_recipe() {
        let one = settings(
            r#"{"areas":[{"name":"billing","paths":["packages/billing/**"]}],
                "hot":[{"paths":["**/*.lock"],"kind":"regenerate","note":"never merge it","recipe":"make lock"},
                       {"paths":["deploy/**"],"kind":"owner","area":"billing","note":"ask the holder"}],
                "grant_after":"20m"}"#,
        );
        let many = settings(
            r#"{"repos":[
                {"id":"api","remote":"example.com/acme/api",
                 "hot":[{"paths":["gen/**"],"kind":"regenerate","recipe":"make gen"}]},
                {"id":"web","remote":"example.com/acme/web",
                 "hot":[{"paths":["dist/**"],"kind":"regenerate","recipe":"npm run build"},
                        {"paths":["config/**"],"kind":"warn-shared"}]}]}"#,
        );
        for written in [one, many] {
            let older = written.without_recipes();
            let mut expected = written.to_document();
            let rules = expected.hot.iter_mut().chain(
                expected
                    .repos
                    .iter_mut()
                    .flat_map(|repo| repo.hot.iter_mut()),
            );
            let mut recipes = 0;
            for rule in rules {
                recipes += usize::from(rule.recipe.take().is_some());
            }
            assert!(recipes > 0, "the settings named recipes to leave out");
            assert_eq!(older.to_document(), expected);
            assert!(
                older
                    .repos()
                    .iter()
                    .flat_map(|repo| &repo.hot)
                    .all(|rule| rule.recipe().is_none())
            );
            let path = |text: &str| crate::paths::RelPath::parse(text).unwrap();
            for (repo, kept) in older.repos().iter().zip(written.repos()) {
                for file in ["Cargo.lock", "gen/a.rs", "dist/app.js", "deploy/x.yaml"] {
                    assert_eq!(
                        repo.merged_by_hand(&path(file)),
                        kept.merged_by_hand(&path(file)),
                        "the rules themselves are kept: {file}"
                    );
                }
            }
        }
        let plain = settings(r#"{"hot":[{"paths":["gen/**"],"kind":"regenerate"}]}"#);
        assert_eq!(plain.without_recipes(), plain);
    }
}
