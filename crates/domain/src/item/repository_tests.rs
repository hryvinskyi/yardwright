use super::*;

fn asked(
    reference: Option<&str>,
    by: Role,
    repo: Option<&str>,
) -> Result<ItemRepository, CreateRefused> {
    let settings = crate::testing::settings(
        r#"{"repos":[
            {"id":"api","remote":"https://github.com/acme/api.git"},
            {"id":"web","remote":"git@github.com:acme/web.git"}]}"#,
    );
    let reference = reference.map(|text| ExternalRef::parse(text).unwrap());
    decide_create_item(
        reference.as_ref(),
        by,
        &settings,
        &RefSchemeRegistry::standard(),
    )?
    .asked(repo.map(|name| RepoId::parse(name).unwrap()))
}

#[test]
fn the_repository_asked_for_is_the_items_own_unless_its_reference_names_another() {
    let api = || RepoId::parse("api").unwrap();
    let differs = || Err(CreateRefused::RepositoryDiffers { asked: api() });
    let cases = [
        // Nothing asked: the reference decides.
        (None, Role::Member, None, Ok(ItemRepository::Unnamed)),
        // A local item is placed in the repository asked for.
        (
            None,
            Role::Member,
            Some("api"),
            Ok(ItemRepository::Listed(api())),
        ),
        // So is an item whose reference names no repository.
        (
            Some("jira:ACME-12"),
            Role::Member,
            Some("api"),
            Ok(ItemRepository::Listed(api())),
        ),
        // A reference naming the repository asked for agrees with it.
        (
            Some("gh:acme/api#1"),
            Role::Member,
            Some("api"),
            Ok(ItemRepository::Listed(api())),
        ),
        // A reference naming another listed repository is refused.
        (Some("gh:acme/web#1"), Role::Member, Some("api"), differs()),
        // So is one naming a repository the project does not list.
        (
            Some("gh:acme/search#3"),
            Role::Importer,
            Some("api"),
            differs(),
        ),
    ];
    for (reference, by, repo, expected) in cases {
        assert_eq!(
            asked(reference, by, repo),
            expected,
            "{reference:?} {repo:?}"
        );
    }
}

fn github_repos() -> ProjectSettings {
    crate::testing::settings(
        r#"{"repos":[
            {"id":"api","remote":"https://github.com/acme/api.git"},
            {"id":"web","remote":"git@github.com:acme/web.git"}]}"#,
    )
}

fn create(text: Option<&str>, by: Role) -> Result<ItemRepository, CreateRefused> {
    let reference = text.map(|t| ExternalRef::parse(t).unwrap());
    decide_create_item(
        reference.as_ref(),
        by,
        &github_repos(),
        &RefSchemeRegistry::standard(),
    )
}

#[test]
fn an_item_in_a_listed_repository_belongs_to_it() {
    for role in [Role::Admin, Role::Member, Role::Importer] {
        assert_eq!(
            create(Some("gh:Acme/Web#12"), role),
            Ok(ItemRepository::Listed(RepoId::parse("web").unwrap()))
        );
    }
}

#[test]
fn a_person_creating_an_item_in_an_unlisted_repository_is_refused() {
    let remote = RemoteUrl::parse("github.com/acme/wbe").unwrap();
    for role in [Role::Admin, Role::Member] {
        assert_eq!(
            create(Some("gh:acme/wbe#12"), role),
            Err(CreateRefused::UnlistedRepository {
                remote: remote.clone()
            }),
            "{role:?}"
        );
    }
}

#[test]
fn the_importer_creates_an_item_in_an_unlisted_repository() {
    assert_eq!(
        create(Some("gh:acme/search#3"), Role::Importer),
        Ok(ItemRepository::Unlisted(
            RemoteUrl::parse("github.com/acme/search").unwrap()
        ))
    );
}

#[test]
fn a_reference_naming_no_repository_is_not_checked() {
    for text in [None, Some("jira:ACME-12")] {
        assert_eq!(
            create(text, Role::Member),
            Ok(ItemRepository::Unnamed),
            "{text:?}"
        );
    }
}

#[test]
fn a_project_without_listed_repositories_accepts_any_reference() {
    let single = crate::testing::settings("{}");
    let reference = ExternalRef::parse("gh:acme/api#1").unwrap();
    assert_eq!(
        decide_create_item(
            Some(&reference),
            Role::Member,
            &single,
            &RefSchemeRegistry::standard()
        ),
        Ok(ItemRepository::Unnamed)
    );
}
