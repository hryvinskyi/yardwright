//! The contract of the texts members keep for themselves, run against both stores like every other
//! case of the contract.

use super::*;

use yw_app::ports::Tx;
use yw_domain::saved_text::{SavedText, SavedWords, TextName};

contract!(
    a_member_has_one_text_of_a_name_and_theirs_go_without_anybody_elses,
    a_text_of_a_missing_member_fails_the_commit,
);

fn text(name: &str, words: &str) -> SavedText {
    SavedText {
        name: TextName::parse(name).unwrap(),
        words: SavedWords::parse(words).unwrap(),
    }
}

async fn a_member_has_one_text_of_a_name_and_theirs_go_without_anybody_elses(
    store: Arc<dyn Store>,
) {
    async fn of(tx: &mut dyn Tx, project: ProjectId, member: MemberId) -> Vec<SavedText> {
        tx.saved_texts(project, member).await.unwrap()
    }
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for text in [
        text("tests", "Run them"),
        text("bug", "Steps"),
        text("bug", "Steps,\nexpected"),
    ] {
        tx.save_text(A, ALICE, &text).await.unwrap();
    }
    tx.save_text(A, BOB, &text("bug", "Bob's")).await.unwrap();
    tx.save_text(B, DAVE, &text("bug", "Dave's")).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let both = [text("bug", "Steps,\nexpected"), text("tests", "Run them")];
    assert_eq!(of(&mut *tx, A, ALICE).await, both, "by name");
    let bug = TextName::parse("bug").unwrap();
    tx.delete_saved_text(A, ALICE, &bug).await.unwrap();
    tx.delete_saved_text(A, ALICE, &bug).await.unwrap();
    assert_eq!(of(&mut *tx, A, ALICE).await, both[1..]);
    tx.delete_saved_texts_of(A, ALICE).await.unwrap();
    assert_eq!(of(&mut *tx, A, ALICE).await, []);
    assert_eq!(of(&mut *tx, A, BOB).await, [text("bug", "Bob's")]);
    assert_eq!(of(&mut *tx, B, DAVE).await, [text("bug", "Dave's")]);
    tx.commit().await.unwrap();
}

async fn a_text_of_a_missing_member_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    tx.save_text(A, DAVE, &text("bug", "Steps")).await.unwrap();
    assert!(tx.commit().await.is_err(), "dave is of another project");
}
