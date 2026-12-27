use super::*;

#[test]
fn an_item_created_before_creations_said_more_reads_as_checked_and_part_of_nothing() {
    let stored = serde_json::json!({
        "kind": "item_created",
        "payload": {"item": 4, "external_ref": null, "title": "Rounding", "by": 1},
    });
    let EventKind::ItemCreated(created) = serde_json::from_value(stored).unwrap() else {
        panic!("not an item creation");
    };
    assert_eq!((created.similar_unchecked, created.parent), (None, None));
}
