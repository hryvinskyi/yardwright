use yw_code_model::publication::PackKind;

use crate::RestorePacks;
use crate::testing::{CLOSED, OPEN, Team, base_of, commit, repo};

#[tokio::test]
async fn a_reader_takes_the_packs_of_a_branch_and_keeps_its_snapshot_meanwhile() {
    let team = Team::with(CLOSED).await;
    let main = team.put("gadgets", "main", 'a', &[]);
    let shelf = team.shelf("gadgets");
    let base = team
        .archive
        .put(&shelf, &base_of("feature"), &commit('b'), None, &[]);
    let restore = RestorePacks::new(&team.deps);
    let gadgets = repo("gadgets");
    let files = async |who, snapshot| {
        let pack = restore.pack(who, &gadgets, snapshot, PackKind::Files, None);
        pack.await
    };
    let alice = &team.alice.actor;
    assert!(files(alice, main).await.unwrap().is_some());
    assert_eq!(team.archive.lent_until(main), Some(15 * 60));
    let of_a_base = files(alice, base).await.unwrap_err();
    assert_eq!(of_a_base.code(), "view_expired");
    let closed = files(&team.bob.actor, main).await.unwrap_err();
    assert_eq!(closed.code(), "not_found");
}

#[tokio::test]
async fn texts_are_given_out_only_while_the_settings_admit_them() {
    let team = Team::with(OPEN).await;
    let main = team.put("widgets", "main", 'a', &[]);
    let restore = RestorePacks::new(&team.deps);
    let (bob, widgets) = (&team.bob.actor, repo("widgets"));
    let texts = async || {
        let manifest = restore.manifest(bob, &widgets, main).await.unwrap();
        let pack = restore.pack(bob, &widgets, main, PackKind::Texts, None);
        (manifest.texts, pack.await.map(|pack| pack.is_some()))
    };
    let (told, given) = texts().await;
    assert!(!told);
    assert_eq!(given.unwrap_err().code(), "texts_off");
    team.store_settings(&OPEN.replace("widgets\"}", "widgets\",\"code\":{\"texts\":true}}"))
        .await;
    let (told, given) = texts().await;
    assert!(told && given.unwrap());
}
