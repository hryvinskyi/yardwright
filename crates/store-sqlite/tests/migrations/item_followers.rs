use super::*;

use yw_app::records::WhichNews;
use yw_domain::event::{EventKind, Released};

/// Everybody who made or holds an item of before follows it, and nobody whom the tracker, an import
/// or an integration made its author; nothing of before is news.
#[tokio::test]
async fn whoever_holds_or_made_an_item_of_before_follows_it_from_the_upgrade_on() {
    let rows = "INSERT INTO projects (id, slug, created_at) VALUES (1, 'widgets', 0);
        INSERT INTO members (project_id, id, handle, display_name, role, created_at, removed_at)
            VALUES (1, 11, 'alice', 'Alice', 'admin', 0, NULL),
                   (1, 12, 'bob', 'Bob', 'member', 0, NULL),
                   (1, 13, 'carol', 'Carol', 'member', 0, 5),
                   (1, 14, 'bot', 'Bot', 'importer', 0, NULL);
        INSERT INTO items (project_id, id, external_ref, title, status, created_by, created_at,
            import_key, rank, stage) VALUES
            (1, 51, NULL, 'By hand', 'claimed', 11, 0, NULL, 'a', 'claimed'),
            (1, 52, 'gh:acme/widgets#2', 'Published by yw', 'open', 11, 0, NULL, 'b', 'open'),
            (1, 53, 'gh:acme/widgets#3', 'Of the tracker', 'open', 11, 0, NULL, 'c', 'open'),
            (1, 54, NULL, 'Imported', 'open', 11, 0, 'mail-1', 'd', 'open'),
            (1, 55, NULL, 'Closed', 'done', 11, 0, NULL, 'e', 'closed'),
            (1, 56, NULL, 'By one who left', 'open', 13, 0, NULL, 'f', 'open'),
            (1, 57, NULL, 'By an integration', 'open', 14, 0, NULL, 'g', 'open'),
            (1, 58, NULL, 'Dropped', 'dropped', 11, 0, NULL, 'h', 'closed');
        INSERT INTO sessions (project_id, id, member_id, host, label, agent, push, last_seen)
            VALUES (1, 31, 12, 'laptop', 'laptop/cli', 'cli', 0, 5);
        INSERT INTO claims (project_id, item_id, member_id, session_id, host, areas, claimed_at,
            renewed_at, last_seen) VALUES (1, 51, 12, 31, 'laptop', '[]', 10, 11, 12);
        INSERT INTO events (id, project_id, kind, payload, at) VALUES
            (1, 1, 'item_published',
                '{\"item\":52,\"reference\":\"gh:acme/widgets#2\"}', 1),
            (2, 1, 'released', '{\"item\":51,\"member\":12}', 2);
        INSERT INTO event_items (project_id, item_id, event_id) VALUES (1, 52, 1), (1, 51, 2);";
    let (_dir, path) = database_at(35, rows).await;
    let store = open(&path).await.unwrap();
    let project = ProjectId(1);
    let mut tx = store.begin().await.unwrap();
    let mut following = Vec::new();
    for member in 11..=14 {
        for item in 51..=58 {
            if tx
                .follows(project, ItemId(item), MemberId(member))
                .await
                .unwrap()
            {
                following.push((member, item));
            }
        }
    }
    assert_eq!(following, [(11, 51), (11, 52), (12, 51)]);

    let alice = MemberId(11);
    let news = |found: Vec<yw_app::records::StoredNews>| -> Vec<ItemId> {
        found.into_iter().map(|news| news.item).collect()
    };
    let all = &WhichNews::All;
    let before = tx.news_of(project, alice, all, 10).await.unwrap();
    assert_eq!(news(before), []);
    let released = EventKind::Released(Released {
        item: ItemId(51),
        member: MemberId(12),
    });
    let at = time::OffsetDateTime::UNIX_EPOCH;
    tx.append_event(project, at, &released).await.unwrap();
    let after = tx.news_of(project, alice, all, 10).await.unwrap();
    assert_eq!(news(after), [ItemId(51)]);
}
