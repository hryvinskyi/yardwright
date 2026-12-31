//! The contract of what is kept of a project besides its slug: how it looks, that it moved to another
//! server and that it is to be deleted, each kept with the project and replaced whole. While either
//! mark stands no listing that finds work across projects names the project.

use super::*;

use yw_app::public_url::PublicUrl;
use yw_app::records::Moved;
use yw_domain::colour::Colour;
use yw_domain::document::{Document, DocumentPath, FormerPath};
use yw_domain::ids::{DocumentId, VersionId};
use yw_domain::project::{Ends, ProjectLook, ProjectName};
use yw_domain::slot::{Liveness, SlotBoard};
use yw_domain::worktree::{Holder, PoolKey};

contract!(
    the_mark_that_a_project_moved_is_kept_with_it_and_replaced_whole,
    how_a_project_looks_and_that_it_ends_are_kept_with_it_and_replaced_whole,
    projects_whose_time_ran_out_are_listed_from_the_one_it_ran_out_for_first,
    a_project_that_moved_or_ends_is_in_no_listing_of_work_until_its_mark_is_cleared,
);

fn moved(seconds: i64, to: Option<&str>) -> Moved {
    Moved {
        at: at(seconds),
        to: to.map(|address| PublicUrl::parse(address).unwrap()),
    }
}

async fn mark(store: &Arc<dyn Store>, project: ProjectId, moved: Option<&Moved>) {
    let mut tx = store.begin().await.unwrap();
    tx.set_project_moved(project, moved).await.unwrap();
    tx.commit().await.unwrap();
}

async fn the_mark_that_a_project_moved_is_kept_with_it_and_replaced_whole(store: Arc<dyn Store>) {
    let addressed = moved(100, Some("https://yw.example.com"));
    let widgets = project(A, "widgets");
    let gadgets = ProjectRecord {
        moved: Some(addressed.clone()),
        ..project(B, "gadgets")
    };
    let mut tx = store.begin().await.unwrap();
    tx.insert_project(&widgets).await.unwrap();
    tx.insert_project(&gadgets).await.unwrap();
    tx.commit().await.unwrap();

    for mark_of_widgets in [Some(addressed), Some(moved(200, None)), None] {
        mark(&store, A, mark_of_widgets.as_ref()).await;
        let expected = Some(ProjectRecord {
            moved: mark_of_widgets,
            ..widgets.clone()
        });
        let mut tx = store.read().await.unwrap();
        assert_eq!(tx.project(A).await.unwrap(), expected);
        assert_eq!(tx.project_by_slug(&widgets.slug).await.unwrap(), expected);
        assert_eq!(
            tx.project(B).await.unwrap().as_ref(),
            Some(&gadgets),
            "a project stored with its mark keeps it, whatever another project's becomes"
        );
    }
}

fn ends(seconds: i64) -> Ends {
    Ends {
        at: at(seconds),
        by: Some(ALICE),
        erasing_since: None,
    }
}

async fn end(store: &Arc<dyn Store>, project: ProjectId, ends: Option<&Ends>) {
    let mut tx = store.begin().await.unwrap();
    tx.set_project_ends(project, ends).await.unwrap();
    tx.commit().await.unwrap();
}

async fn how_a_project_looks_and_that_it_ends_are_kept_with_it_and_replaced_whole(
    store: Arc<dyn Store>,
) {
    let look = |name: Option<&str>, colour| ProjectLook {
        name: name.map(|name| ProjectName::parse(name).unwrap()),
        colour,
    };
    let widgets = project(A, "widgets");
    let gadgets = ProjectRecord {
        look: look(Some("The gadgets shop"), Colour::Teal),
        ends: Some(ends(700)),
        ..project(B, "gadgets")
    };
    let mut tx = store.begin().await.unwrap();
    tx.insert_project(&widgets).await.unwrap();
    tx.insert_project(&gadgets).await.unwrap();
    tx.commit().await.unwrap();

    let erasing = Ends {
        erasing_since: Some(at(701)),
        by: None,
        ..ends(700)
    };
    for (look, ends) in [
        (look(Some("Widgets & Co"), Colour::Red), Some(ends(800))),
        (look(None, Colour::Blue), Some(erasing)),
        (ProjectLook::default(), None),
    ] {
        let mut tx = store.begin().await.unwrap();
        tx.set_project_look(A, &look).await.unwrap();
        tx.set_project_ends(A, ends.as_ref()).await.unwrap();
        tx.commit().await.unwrap();
        let expected = Some(ProjectRecord {
            look,
            ends,
            ..widgets.clone()
        });
        let mut tx = store.read().await.unwrap();
        assert_eq!(tx.project(A).await.unwrap(), expected);
        assert_eq!(tx.project_by_slug(&widgets.slug).await.unwrap(), expected);
        assert_eq!(tx.project(B).await.unwrap().as_ref(), Some(&gadgets));
    }
}

async fn projects_whose_time_ran_out_are_listed_from_the_one_it_ran_out_for_first(
    store: Arc<dyn Store>,
) {
    let ids = [1, 2, 3, 4].map(ProjectId);
    let mut tx = store.begin().await.unwrap();
    for (id, slug, over_at) in [
        (ids[0], "widgets", Some(900)),
        (ids[1], "gadgets", Some(800)),
        (ids[2], "globex", Some(901)),
        (ids[3], "acme", None),
    ] {
        let record = ProjectRecord {
            ends: over_at.map(ends),
            moved: (id == ids[1]).then(|| moved(100, None)),
            ..project(id, slug)
        };
        tx.insert_project(&record).await.unwrap();
    }
    tx.commit().await.unwrap();
    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.ended_project_ids(at(799)).await.unwrap(), []);
    assert_eq!(
        tx.ended_project_ids(at(900)).await.unwrap(),
        [ids[1], ids[0]],
        "one that moved goes too, and its time is over from the very moment it runs out"
    );
}

/// What every listing of work across projects answers, at a moment when only the Telegram link of
/// `widgets` is still valid.
#[derive(Debug, PartialEq, Eq)]
struct Listed {
    every: Vec<ProjectId>,
    live: Vec<ProjectId>,
    waiting_for_areas: Vec<ProjectId>,
    with_busy_slots: Vec<ProjectId>,
    with_links_to_rewrite: Vec<ProjectId>,
    busy_pools: Vec<(ProjectId, PoolKey)>,
    with_confirmed_channels: Vec<ProjectId>,
    due: Vec<ProjectId>,
    first_due: Vec<ProjectId>,
    holding_alices_code: Option<ProjectId>,
    holding_daves_code: Option<ProjectId>,
    a_link_waits: bool,
}

async fn listed(store: &Arc<dyn Store>) -> Listed {
    let now = at(600);
    let mut tx = store.read().await.unwrap();
    let projects = |groups: Vec<SendGroup>| groups.into_iter().map(|g| g.project).collect();
    Listed {
        every: tx.project_ids().await.unwrap(),
        live: tx.live_project_ids().await.unwrap(),
        waiting_for_areas: tx.pending_projects().await.unwrap(),
        with_busy_slots: tx.busy_slot_projects().await.unwrap(),
        with_links_to_rewrite: tx.rewriting_projects().await.unwrap(),
        busy_pools: tx.busy_worktree_pools().await.unwrap(),
        with_confirmed_channels: tx.notify_projects().await.unwrap(),
        due: projects(tx.due_send_groups_any_project(now, 10).await.unwrap()),
        first_due: projects(tx.due_send_groups_any_project(now, 1).await.unwrap()),
        holding_alices_code: tx
            .pending_link_by_code_any_project(&code("code-alice"))
            .await
            .unwrap()
            .map(|link| link.project),
        holding_daves_code: tx
            .pending_link_by_code_any_project(&code("code-dave"))
            .await
            .unwrap()
            .map(|link| link.project),
        a_link_waits: tx.unexpired_link_pending_any_project(now).await.unwrap(),
    }
}

/// Gives the project work of every kind a listing finds: a busy slot, a held worktree, a claim
/// that waits for an area, a document whose old path is in links, a confirmed channel with a send due at
/// `due`, and a Telegram link whose code expires at `link_expires`.
async fn give_work(
    store: &Arc<dyn Store>,
    project: ProjectId,
    (member, session, pool): (MemberId, SessionId, &PoolKey),
    (item, waits_for): (ItemId, ItemId),
    (thread, subject): (ThreadId, u64),
    (due, link_code, link_expires): (i64, &str, i64),
) {
    let mut tx = store.begin().await.unwrap();
    let board = SlotBoard {
        holds: vec![slot_hold("deploy:prod", member, session, Liveness::Session)],
        ..SlotBoard::default()
    };
    tx.put_slot_board(project, &board).await.unwrap();
    let held = worktree_pool(
        pool.clone(),
        vec![worktree_hold("worktree1", Holder::Session(session), 20)],
    );
    tx.put_worktree_pool(project, &held).await.unwrap();
    let mut waiting = claim(item, member, session, &[]);
    waiting.pending.insert(
        QualifiedArea::parse("api:billing").unwrap(),
        PendingArea::waiting_for(waits_for),
    );
    tx.save_claim(project, &waiting).await.unwrap();
    let moved = Document {
        id: DocumentId(701),
        path: DocumentPath::parse("Plans/fees.md").unwrap(),
        head: VersionId(801),
        removed_at: None,
    };
    tx.insert_document(project, &moved).await.unwrap();
    let left = FormerPath {
        document: moved.id,
        path: DocumentPath::parse("fees.md").unwrap(),
        moved_by: member,
        through: VersionId(0),
        is_rewriting: true,
    };
    tx.put_former_path(project, &left).await.unwrap();
    for channel in [
        confirmed(member, ChannelKind::Slack, "U0MEMBER1", 30),
        pending_link(member, link_code, link_expires),
    ] {
        tx.put_channel(project, &channel).await.unwrap();
    }
    let told = notification(101, member, subject, thread, 70);
    tx.insert_notification(project, &told).await.unwrap();
    tx.insert_send(project, &pending_send(101, ChannelKind::Slack, due))
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn a_project_that_moved_or_ends_is_in_no_listing_of_work_until_its_mark_is_cleared(
    store: Arc<dyn Store>,
) {
    let (widgets, gadgets) = seed_conversations(&store).await;
    let alices = pool_key(ALICE, "laptop", "a1");
    let daves = pool_key(DAVE, "laptop", "d1");
    let daves_other = ItemId(62);
    let mut tx = store.begin().await.unwrap();
    tx.insert_item(B, &item(daves_other, None, DAVE))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    give_work(
        &store,
        A,
        (ALICE, ALICE_LAPTOP, &alices),
        (FIRST, SECOND),
        (widgets.id, 91),
        (100, "code-alice", 900),
    )
    .await;
    give_work(
        &store,
        B,
        (DAVE, DAVE_LAPTOP, &daves),
        (GADGET, daves_other),
        (gadgets.id, 95),
        (200, "code-dave", 300),
    )
    .await;

    let both = || Listed {
        every: vec![A, B],
        live: vec![A, B],
        waiting_for_areas: vec![A, B],
        with_busy_slots: vec![A, B],
        with_links_to_rewrite: vec![A, B],
        busy_pools: vec![(A, alices.clone()), (B, daves.clone())],
        with_confirmed_channels: vec![A, B],
        due: vec![A, B],
        first_due: vec![A],
        holding_alices_code: Some(A),
        holding_daves_code: Some(B),
        a_link_waits: true,
    };
    assert_eq!(listed(&store).await, both());

    let without_widgets = Listed {
        every: vec![A, B],
        live: vec![B],
        waiting_for_areas: vec![B],
        with_busy_slots: vec![B],
        with_links_to_rewrite: vec![B],
        busy_pools: vec![(B, daves.clone())],
        with_confirmed_channels: vec![B],
        due: vec![B],
        first_due: vec![B],
        holding_alices_code: None,
        holding_daves_code: Some(B),
        a_link_waits: false,
    };
    mark(&store, A, Some(&moved(500, None))).await;
    assert_eq!(
        listed(&store).await,
        without_widgets,
        "the moved project's work is nobody's here, and takes no place of the other project's"
    );
    mark(&store, A, None).await;
    assert_eq!(listed(&store).await, both(), "served here again");

    end(&store, A, Some(&ends(9_000))).await;
    assert_eq!(
        listed(&store).await,
        without_widgets,
        "nor is there any in a project that is to be deleted, long before it is"
    );
    end(&store, A, None).await;
    assert_eq!(listed(&store).await, both(), "kept after all");
}
