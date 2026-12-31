//! Searching a project's items over the SQLite store on a real file: the indexer keeps the index
//! up to date from what members change, a search ranks the text and the meaning lists together,
//! and the similar items of an item or a text come from the same index. The embedder is a fake
//! whose vectors the test chooses: a text lies on the axis of the first phrase it contains.

#[cfg(test)]
mod index_and_search {
    use std::sync::Arc;

    use tempfile::TempDir;
    use time::OffsetDateTime;

    use yw_app::fakes::{Fakes, KeywordEmbedder};
    use yw_app::ports::{ItemScope, ItemSimilarity, Meaning, ModelId, SimilarTo, Store};
    use yw_app::use_cases::{
        AddNoteInput, CreateItemInput, DropItemInput, EditItemInput, InitProjectInput,
        LinkItemsInput, NewMember, UseCases,
    };
    use yw_app::{Actor, Dependencies};
    use yw_domain::handle::Handle;
    use yw_domain::ids::{ItemId, NoteId};
    use yw_domain::item::{
        ChangeReason, DropReason, ItemStatus, LinkKind, NoteFiles, NoteText, Stage, Summary, Title,
    };
    use yw_domain::member::DisplayName;
    use yw_domain::project::ProjectSlug;
    use yw_search::{Indexer, MeaningUsed, SearchItems, StoredSimilarity};
    use yw_store_sqlite::SqliteStore;

    /// What the fake embedder places close: refunds are one meaning, exports another.
    const AXES: &[&[&str]] = &[&["refund", "money back"], &["export", "download"]];

    fn model(version: &str) -> ModelId {
        ModelId::new("tiny-model", version).unwrap()
    }

    fn embedder(version: &str) -> Arc<KeywordEmbedder> {
        Arc::new(KeywordEmbedder::new(model(version), AXES))
    }

    /// A project on a fresh database file with alice its admin.
    struct World {
        store: Arc<SqliteStore>,
        app: UseCases,
        alice: Actor,
        _dir: TempDir,
    }

    impl World {
        async fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Arc::new(SqliteStore::open(&dir.path().join("yw.db")).await.unwrap());
            let fakes = Fakes::new(OffsetDateTime::UNIX_EPOCH);
            let deps = Dependencies {
                store: store.clone(),
                ..fakes.dependencies()
            };
            let app = UseCases::new(&deps);
            let created = app
                .init_project
                .execute(InitProjectInput {
                    slug: ProjectSlug::parse("widgets").unwrap(),
                    admin: NewMember {
                        handle: Handle::parse("alice").unwrap(),
                        display_name: DisplayName::parse("Alice").unwrap(),
                        external_login: None,
                    },
                })
                .await
                .unwrap();
            let alice = app
                .authenticate
                .execute(created.token.expose())
                .await
                .unwrap();
            Self {
                store,
                app,
                alice,
                _dir: dir,
            }
        }

        fn store(&self) -> Arc<dyn Store> {
            self.store.clone()
        }

        async fn item(&self, title: &str, summary: &str) -> ItemId {
            let mut input = CreateItemInput::new(None, Title::parse(title).unwrap());
            input.summary = Summary::parse(summary).unwrap();
            self.app
                .create_item
                .execute(&self.alice, input)
                .await
                .unwrap()
                .item
                .item
                .id
        }

        async fn edit(&self, item: ItemId, title: Option<&str>, summary: Option<&str>) {
            let mut input = EditItemInput::new(item, ChangeReason::parse("clearer").unwrap());
            input.title = title.map(|title| Title::parse(title).unwrap());
            input.summary = summary.map(|summary| Summary::parse(summary).unwrap());
            self.app
                .edit_item
                .execute(&self.alice, input)
                .await
                .unwrap();
        }

        async fn note(&self, item: ItemId, text: &str) -> NoteId {
            self.app
                .add_note
                .execute(
                    &self.alice,
                    AddNoteInput {
                        item,
                        text: NoteText::parse(text).unwrap(),
                        publish: false,
                        source_key: None,
                        files: NoteFiles::default(),
                    },
                )
                .await
                .unwrap()
                .note
                .id
        }

        async fn drop_item(&self, item: ItemId) {
            self.app
                .drop_item
                .execute(
                    &self.alice,
                    DropItemInput {
                        item,
                        reason: DropReason::parse("not needed").unwrap(),
                    },
                )
                .await
                .unwrap();
        }

        async fn differs(&self, from: ItemId, to: ItemId) {
            self.app
                .link_items
                .execute(
                    &self.alice,
                    LinkItemsInput {
                        from,
                        to,
                        kind: LinkKind::Differs,
                    },
                )
                .await
                .unwrap();
        }

        async fn index(&self, meaning: Meaning) {
            let report = Indexer::new(self.store(), meaning).execute().await.unwrap();
            assert!(report.failed.is_empty(), "{:?}", report.failed);
        }

        async fn found(&self, meaning: Meaning, phrase: &str) -> Vec<ItemId> {
            SearchItems::new(self.store(), meaning)
                .execute(&self.alice, phrase, 10)
                .await
                .unwrap()
                .hits
                .into_iter()
                .map(|hit| hit.item)
                .collect()
        }
    }

    #[tokio::test]
    async fn a_search_ranks_by_text_and_meaning_and_finds_an_item_sharing_no_word_with_the_phrase()
    {
        let world = World::new().await;
        let both = world.item("Money back guarantee page", "").await;
        let refund = world
            .item(
                "Refund the duplicate card charge",
                "Customers were billed twice",
            )
            .await;
        let button = world.item("Back button loses the cart", "").await;
        let export = world.item("Export invoices as CSV", "").await;
        world.drop_item(button).await;
        let meaning = embedder("1");
        world.index(Meaning::On(meaning.clone())).await;

        let answer = SearchItems::new(world.store(), Meaning::On(meaning))
            .execute(&world.alice, "money back", 10)
            .await
            .unwrap();

        assert_eq!(answer.meaning, MeaningUsed::On);
        let found: Vec<ItemId> = answer.hits.iter().map(|hit| hit.item).collect();
        assert_eq!(found.first(), Some(&both));
        assert!(found.contains(&refund), "{found:?}");
        assert!(found.contains(&button), "{found:?}");
        assert!(!found.contains(&export), "{found:?}");
        let refund_hit = answer.hits.iter().find(|hit| hit.item == refund).unwrap();
        assert_eq!(refund_hit.summary.as_str(), "Customers were billed twice");
        assert_eq!(
            (refund_hit.status, refund_hit.stage),
            (ItemStatus::Open, Stage::Open)
        );
        let button_hit = answer.hits.iter().find(|hit| hit.item == button).unwrap();
        assert_eq!(
            (button_hit.status, button_hit.stage),
            (ItemStatus::Dropped, Stage::Closed)
        );
    }

    #[tokio::test]
    async fn a_search_answers_at_most_ten_items() {
        let world = World::new().await;
        for n in 0..12 {
            world.item(&format!("Back office report {n}"), "").await;
        }
        world.index(Meaning::Off).await;

        let answer = SearchItems::new(world.store(), Meaning::Off)
            .execute(&world.alice, "office", 50)
            .await
            .unwrap();

        assert_eq!(answer.hits.len(), 10);
    }

    #[tokio::test]
    async fn without_a_model_a_search_matches_by_text_alone_and_says_meaning_is_off() {
        let world = World::new().await;
        let refund = world.item("Refund the duplicate card charge", "").await;
        let button = world.item("Back button loses the cart", "").await;
        world.index(Meaning::Off).await;

        let answer = SearchItems::new(world.store(), Meaning::Off)
            .execute(&world.alice, "money back", 10)
            .await
            .unwrap();

        assert_eq!(answer.meaning, MeaningUsed::Off);
        let found: Vec<ItemId> = answer.hits.iter().map(|hit| hit.item).collect();
        assert_eq!(found, vec![button]);
        assert!(!found.contains(&refund));
    }

    #[tokio::test]
    async fn a_changed_title_or_summary_is_found_by_its_new_words_and_meaning_once_indexed() {
        let world = World::new().await;
        let item = world.item("Export invoices as CSV", "").await;
        let meaning = embedder("1");
        world.index(Meaning::On(meaning.clone())).await;

        world
            .edit(item, Some("Ledger drifts after a refund"), None)
            .await;
        world.index(Meaning::On(meaning.clone())).await;
        assert_eq!(world.found(Meaning::Off, "ledger").await, vec![item]);
        assert_eq!(world.found(Meaning::Off, "csv").await, vec![]);
        assert_eq!(
            world
                .found(Meaning::On(meaning.clone()), "money back")
                .await,
            vec![item]
        );

        world
            .edit(item, None, Some("Quarterly totals are off"))
            .await;
        world.index(Meaning::On(meaning.clone())).await;
        assert_eq!(world.found(Meaning::Off, "quarterly").await, vec![item]);
    }

    #[tokio::test]
    async fn words_far_down_a_long_summary_are_found_by_a_search_and_make_no_item_similar() {
        let world = World::new().await;
        let plan = format!("{} refund totals rounding", "step ".repeat(200));
        let item = world.item("Quarterly plan", &plan).await;
        world.index(Meaning::Off).await;
        let similarity = StoredSimilarity::new(world.store(), Meaning::Off);
        let similar = async |title: &str| {
            let to = SimilarTo::Text(title.to_owned());
            let found = similarity.similar(world.alice.project, &to, ItemScope::Open, 5);
            let found = found.await.unwrap();
            found.iter().map(|one| one.item).collect::<Vec<_>>()
        };

        assert_eq!(world.found(Meaning::Off, "rounding").await, [item]);
        assert_eq!(similar("Refund totals").await, []);
        assert_eq!(similar("Plan each step").await, [item]);
    }

    #[tokio::test]
    async fn a_note_is_found_by_its_words_until_it_is_deleted_and_embeds_nothing_again() {
        let world = World::new().await;
        let item = world.item("Export invoices as CSV", "").await;
        let meaning = embedder("1");
        world.index(Meaning::On(meaning.clone())).await;
        let embedded = meaning.embedded().len();

        let note = world.note(item, "flaky on the staging host").await;
        world.index(Meaning::On(meaning.clone())).await;

        assert_eq!(world.found(Meaning::Off, "flaky").await, vec![item]);

        let removed = world.app.remove_note.execute(&world.alice, item, note);
        assert!(removed.await.unwrap());
        world.index(Meaning::On(meaning.clone())).await;

        assert_eq!(world.found(Meaning::Off, "flaky").await, vec![]);
        assert_eq!(meaning.embedded().len(), embedded);
    }

    #[tokio::test]
    async fn a_new_model_version_embeds_every_item_again_and_each_row_records_its_version() {
        let world = World::new().await;
        let items = vec![
            world.item("Export invoices as CSV", "").await,
            world.item("Refund the duplicate card charge", "").await,
            world.item("Back button loses the cart", "").await,
        ];
        world.index(Meaning::On(embedder("1"))).await;

        let newer = embedder("2");
        world.index(Meaning::On(newer.clone())).await;

        assert_eq!(newer.embedded().len(), items.len());
        let mut tx = world.store.read().await.unwrap();
        let project = world.alice.project;
        assert_eq!(
            tx.unindexed_items(project, Some(&model("2")), 10)
                .await
                .unwrap(),
            vec![]
        );
        assert_eq!(
            tx.unindexed_items(project, Some(&model("1")), 10)
                .await
                .unwrap(),
            items
        );
        drop(tx);
        world.index(Meaning::On(newer.clone())).await;
        assert_eq!(newer.embedded().len(), items.len());
    }

    #[tokio::test]
    async fn an_item_whose_creation_the_log_no_longer_holds_is_indexed() {
        let world = World::new().await;
        let item = world.item("Export invoices as CSV", "").await;
        let project = world.alice.project;
        let mut tx = world.store.begin().await.unwrap();
        let latest = tx.latest_event(project).await.unwrap().unwrap();
        tx.set_index_cursor(project, latest).await.unwrap();
        tx.commit().await.unwrap();

        world.index(Meaning::Off).await;

        assert_eq!(world.found(Meaning::Off, "invoices").await, vec![item]);
    }

    #[tokio::test]
    async fn an_items_similar_items_come_from_its_stored_vector_leaving_out_itself_and_differs_answers()
     {
        let world = World::new().await;
        let probe = world.item("Refund the duplicate card charge", "").await;
        let open = world.item("Customers ask for their money back", "").await;
        let closed = world.item("Refund arrives a week late", "").await;
        let differs = world.item("Refund policy wording", "").await;
        world.item("Export invoices as CSV", "").await;
        world.drop_item(closed).await;
        world.differs(differs, probe).await;
        let meaning = embedder("1");
        world.index(Meaning::On(meaning.clone())).await;
        let embedded = meaning.embedded().len();
        let similarity = StoredSimilarity::new(world.store(), Meaning::On(meaning.clone()));
        let project = world.alice.project;

        let similar_open = similarity
            .similar(project, &SimilarTo::Item(probe), ItemScope::Open, 5)
            .await
            .unwrap();
        let similar_closed = similarity
            .similar(project, &SimilarTo::Item(probe), ItemScope::Closed, 5)
            .await
            .unwrap();

        let ids = |found: &[yw_app::ports::SimilarItem]| -> Vec<ItemId> {
            found.iter().map(|similar| similar.item).collect()
        };
        assert_eq!(ids(&similar_open), vec![open]);
        assert_eq!(ids(&similar_closed), vec![closed]);
        assert_eq!(meaning.embedded().len(), embedded);
    }

    #[tokio::test]
    async fn a_texts_similar_items_are_at_most_five_found_by_its_meaning() {
        let world = World::new().await;
        let mut refunds = Vec::new();
        for n in 0..7 {
            refunds.push(world.item(&format!("Refund case {n}"), "").await);
        }
        world.item("Export invoices as CSV", "").await;
        let meaning = embedder("1");
        world.index(Meaning::On(meaning.clone())).await;
        let similarity = StoredSimilarity::new(world.store(), Meaning::On(meaning.clone()));

        let similar = similarity
            .similar(
                world.alice.project,
                &SimilarTo::Text("give the money back".to_owned()),
                ItemScope::Open,
                10,
            )
            .await
            .unwrap();

        assert_eq!(similar.len(), 5);
        assert!(similar.iter().all(|found| refunds.contains(&found.item)));
        assert_eq!(
            meaning.embedded().last().map(String::as_str),
            Some("give the money back")
        );
    }
}
