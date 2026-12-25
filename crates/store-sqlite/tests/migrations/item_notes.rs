use super::*;

use yw_domain::item::NoteOrigin;

/// A note yw wrote about a value of the board is told from what its reader wrote by hand, also when
/// the item has two of the same field.
#[tokio::test]
async fn a_note_of_before_about_a_value_of_the_board_is_not_one_a_member_wrote() {
    let of_board = |field: &str, value: &str| {
        format!(
            "The board shows {field} \"{value}\" for this item, which the project does not list, so yw left the item''s {field} empty."
        )
    };
    let texts = [
        (61, of_board("severity", "Blocker"), NoteOrigin::FromTracker),
        (62, of_board("severity", "Later"), NoteOrigin::FromTracker),
        (63, of_board("module", "100%"), NoteOrigin::FromTracker),
        (64, of_board("environment", "QA 2"), NoteOrigin::FromTracker),
        (65, of_board("work type", "Spike"), NoteOrigin::FromTracker),
        (
            66,
            "The board shows severity \"Blocker\" for this item.".to_owned(),
            NoteOrigin::ByHand,
        ),
        (
            67,
            format!("{} Ask carol.", of_board("module", "Sort")),
            NoteOrigin::ByHand,
        ),
    ];
    let mut rows = "INSERT INTO projects (id, slug, created_at) VALUES (1, 'widgets', 0);
        INSERT INTO members (project_id, id, handle, display_name, role, created_at)
            VALUES (1, 11, 'alice', 'Alice', 'admin', 0);
        INSERT INTO items (project_id, id, title, status, created_by, created_at, rank, stage)
            VALUES (1, 51, 'Refund rounding', 'open', 11, 0, 'a', 'open');
"
    .to_owned();
    for (id, text, _) in &texts {
        rows.push_str(&format!(
            "INSERT INTO item_notes (project_id, id, item_id, author, at, text, published) \
             VALUES (1, {id}, 51, 11, {id}, '{text}', 0);\n"
        ));
    }
    let (_dir, path) = database_at(35, &rows).await;
    let store = open(&path).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let notes = tx.notes_of(ProjectId(1), ItemId(51)).await.unwrap();
    let mut told: Vec<_> = notes
        .iter()
        .map(|stored| (stored.note.id.get(), stored.origin()))
        .collect();
    told.sort_by_key(|(id, _)| *id);
    let expected: Vec<_> = texts.iter().map(|(id, _, origin)| (*id, *origin)).collect();
    assert_eq!(told, expected);
}
