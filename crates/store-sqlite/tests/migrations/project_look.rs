use yw_app::token::TokenHash;
use yw_domain::project::ProjectLook;

use super::*;

#[tokio::test]
async fn a_project_kept_before_it_had_a_look_is_gray_goes_by_its_slug_and_is_not_to_be_deleted() {
    let rows = format!(
        "{}\n\
         INSERT INTO tokens (hash, project_id, prefix, member_id, created_at, revoked_at) VALUES \
             ('hash:a', 1, 'AAAAAAAA', 11, 0, NULL);",
        items_at_first_schema(&["gh:acme/widgets#1"])
    );
    let (_dir, path) = database_at(65, &rows).await;
    let store = open(&path).await.unwrap();
    let mut tx = store.read().await.unwrap();
    let kept = tx.project(ProjectId(1)).await.unwrap().unwrap();
    assert_eq!((&kept.look, kept.closed()), (&ProjectLook::default(), None));
    let hash = TokenHash::new("hash:a".to_owned());
    let token = tx.token_by_hash(&hash).await.unwrap().unwrap().record;
    assert_eq!(token.again_key, None);
    assert!(token.is_active(), "its member still signs in with it");
}
