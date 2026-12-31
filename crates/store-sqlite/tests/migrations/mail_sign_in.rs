//! Signing in by mail over a database of before: nobody allowed it there, and nobody counts as just
//! signed in.

use super::*;

use time::OffsetDateTime;
use yw_app::records::ChannelState;
use yw_app::token::TokenHash;
use yw_domain::notify::{ChannelAddress, ChannelKind};

#[tokio::test]
async fn confirmed_addresses_and_sessions_of_before_stay_and_sign_nobody_in_by_mail() {
    let rows = format!(
        "{items} \
         INSERT INTO tokens (project_id, hash, prefix, member_id, created_at) \
             VALUES (1, 'hash:alice', 'AAAAAAAA', 11, 5); \
         INSERT INTO ui_sessions (hash, project_id, member_id, token_hash, expires_at) \
             VALUES ('ui:alice', 1, 11, 'hash:alice', 900); \
         INSERT INTO notify_channels (project_id, member_id, kind, state, address, at, created_at) \
             VALUES (1, 11, 'email', 'confirmed', 'alice@example.com', 40, 39);",
        items = items_at_first_schema(&["gh:acme/widgets#7"]),
    );
    let (_dir, path) = database_at(69, &rows).await;
    let store = open(&path).await.unwrap();
    let (project, alice) = (ProjectId(1), MemberId(11));
    let nanos = |n| OffsetDateTime::from_unix_timestamp_nanos(n).unwrap();
    let mut tx = store.read().await.unwrap();
    let kept = tx.channels_of(project, alice).await.unwrap();
    let state = ChannelState::Confirmed {
        address: ChannelAddress::parse(ChannelKind::Email, "alice@example.com").unwrap(),
        at: nanos(40),
        signs_in: false,
    };
    assert_eq!(kept.iter().map(|c| &c.state).collect::<Vec<_>>(), [&state]);
    let session = TokenHash::new("ui:alice".to_owned());
    let session = tx.ui_session(&session).await.unwrap().unwrap().record;
    assert_eq!(session.expires_at, nanos(900));
    assert_eq!(session.proved_at, OffsetDateTime::UNIX_EPOCH);
}
