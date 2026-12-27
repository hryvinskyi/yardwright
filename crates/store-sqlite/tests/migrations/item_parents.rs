use super::*;

#[tokio::test]
async fn an_item_of_before_is_part_of_nothing_and_none_is_part_of_itself() {
    let rows = items_at_first_schema(&["gh:acme/widgets#7"]);
    let (_dir, path) = database_at(34, &rows).await;
    let store = open(&path).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let mut item = tx
        .item_state(ProjectId(1), ItemId(51))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(item.parent, None);
    item.parent = Some(ItemId(51));
    assert!(tx.save_item_state(ProjectId(1), &item).await.is_err());
}
