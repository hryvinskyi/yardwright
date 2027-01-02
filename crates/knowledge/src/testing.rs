//! Two projects with knowledge bases and an index over both, for the tests of the use cases.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tempfile::TempDir;
use time::OffsetDateTime;

use yw_app::Actor;
use yw_app::fakes::{Fakes, KeywordEmbedder};
use yw_app::ports::{EmbedError, Embedder, ModelId, TextRole, Vector};
use yw_app::records::DocumentAt;
use yw_app::use_cases::{
    Authenticate, CreateMember, CreateMemberInput, InitProject, InitProjectInput, MoveDocument,
    MoveDocumentInput, NewMember, RemoveDocument, RemoveDocumentInput, WriteDocument,
    WriteDocumentInput,
};
use yw_domain::document::{Document, DocumentPath};
use yw_domain::handle::Handle;
use yw_domain::ids::DocumentId;
use yw_domain::item::SendingKey;
use yw_domain::member::{DisplayName, Role};
use yw_domain::project::ProjectSlug;
use yw_note_index::Index;

use crate::{
    CheckLinks, Cosines, Dependencies, FoundNotes, IndexNotes, Meanings, Model, Question,
    SearchNotes, SearchNotesInput, Standing,
};

pub const ON: &str = r#"{"knowledge": {"enabled": true}}"#;

/// The model of [`FakeMeanings`].
pub fn model() -> Model {
    Model {
        id: "tiny-model@1".to_owned(),
        cosines: Cosines {
            answers: 0.5,
            close: 0.5,
        },
    }
}

/// A model for which an apple is an `яблуко`, and a pear a `груша`.
pub struct FakeMeanings {
    embedder: KeywordEmbedder,
    standing: Mutex<Standing>,
    pub is_late: AtomicBool,
    /// How many openings it got each time.
    portions: Mutex<Vec<usize>>,
}

impl FakeMeanings {
    pub fn put(&self, standing: Standing) {
        *self.standing.lock().unwrap() = standing;
    }

    /// The portions since this was asked last.
    pub fn portions(&self) -> Vec<usize> {
        std::mem::take(&mut *self.portions.lock().unwrap())
    }
}

#[async_trait]
impl Meanings for FakeMeanings {
    fn standing(&self) -> Standing {
        self.standing.lock().unwrap().clone()
    }

    async fn load(&self) {
        self.put(Standing::On(model()));
    }

    async fn of_question(&self, question: &str) -> Result<Option<Vector>, EmbedError> {
        if self.is_late.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let asked = [question.to_owned()];
        let made = self.embedder.embed(&asked, TextRole::Query).await?;
        Ok(made.into_iter().next())
    }

    async fn of_openings(&self, openings: &[String]) -> Result<Vec<Vector>, EmbedError> {
        self.portions.lock().unwrap().push(openings.len());
        self.embedder.embed(openings, TextRole::Document).await
    }
}

/// A project, and who is in it.
pub struct Project {
    pub alice: Actor,
    pub robot: Actor,
}

pub struct Bases {
    pub fakes: Fakes,
    pub app: yw_app::Dependencies,
    pub deps: Dependencies,
    pub meanings: Arc<FakeMeanings>,
    pub acme: Project,
    pub globex: Project,
    pub indexing: IndexNotes,
    keys: AtomicU32,
    directory: TempDir,
}

pub fn path(text: &str) -> DocumentPath {
    DocumentPath::parse(text).unwrap()
}

/// A search for these words, for at most ten notes.
pub fn asked(words: &str) -> SearchNotesInput {
    SearchNotesInput {
        question: Question::parse(&[words.to_owned()]).unwrap(),
        role: None,
        folder: None,
        most: 10,
    }
}

/// The paths of the notes that were found.
pub fn paths(found: &FoundNotes) -> Vec<&str> {
    let hits = found.hits.iter();
    hits.map(|hit| hit.document.path.as_str()).collect()
}

fn new_member(name: &str) -> NewMember {
    NewMember {
        handle: Handle::parse(name).unwrap(),
        display_name: DisplayName::parse(name).unwrap(),
        external_login: None,
    }
}

async fn project(app: &yw_app::Dependencies, slug: &str) -> Project {
    let input = InitProjectInput {
        slug: ProjectSlug::parse(slug).unwrap(),
        admin: new_member("alice"),
    };
    let created = InitProject::new(app).execute(input).await.unwrap();
    let authenticate = Authenticate::new(app);
    let alice = authenticate.execute(created.token.expose()).await.unwrap();
    let input = CreateMemberInput {
        member: new_member("robot"),
        role: Role::Importer,
    };
    let robot = CreateMember::new(app).execute(&alice, input).await.unwrap();
    let robot = authenticate.execute(robot.token.expose()).await.unwrap();
    Project { alice, robot }
}

impl Bases {
    pub async fn new() -> Self {
        let fakes = Fakes::new(OffsetDateTime::UNIX_EPOCH);
        let app = fakes.dependencies();
        let directory = tempfile::tempdir().unwrap();
        let (index, _) = Index::open(&directory.path().join("index")).unwrap();
        let meanings = Arc::new(FakeMeanings {
            embedder: KeywordEmbedder::new(
                ModelId::new("tiny-model", "1").unwrap(),
                &[&["apple", "яблуко"], &["pear", "груша"]],
            ),
            standing: Mutex::new(Standing::On(model())),
            is_late: AtomicBool::new(false),
            portions: Mutex::default(),
        });
        let deps = Dependencies::new(&app, index, meanings.clone());
        let bases = Self {
            acme: project(&app, "acme").await,
            globex: project(&app, "globex").await,
            indexing: IndexNotes::new(&deps),
            fakes,
            app,
            deps,
            meanings,
            keys: AtomicU32::new(0),
            directory,
        };
        bases.set(&bases.acme, ON).await;
        bases.set(&bases.globex, ON).await;
        bases
    }

    pub async fn set(&self, project: &Project, settings: &str) {
        let settings = serde_json::from_str(settings).unwrap();
        let mut tx = self.app.store.begin().await.unwrap();
        let stored = tx.put_settings(project.alice.project, &settings);
        stored.await.unwrap();
        tx.commit().await.unwrap();
    }

    pub async fn document(&self, project: &Project, id: DocumentId) -> Document {
        let mut tx = self.app.store.read().await.unwrap();
        let document = tx.document(project.alice.project, id).await.unwrap();
        document.unwrap()
    }

    fn key(&self) -> SendingKey {
        let number = self.keys.fetch_add(1, Ordering::Relaxed);
        SendingKey::parse(&format!("request-{number}")).unwrap()
    }

    /// Writes a new document.
    pub async fn write(&self, project: &Project, at: &str, text: &str) -> DocumentId {
        let input = WriteDocumentInput {
            document: DocumentAt::Path(path(at)),
            from: None,
            key: self.key(),
            accepts_loss: false,
            run: None,
        };
        let write = WriteDocument::new(&self.app);
        let written = write.execute(&project.alice, input, text.as_bytes().to_vec());
        written.await.unwrap().document.id
    }

    /// Writes the document anew.
    pub async fn overwrite(&self, project: &Project, id: DocumentId, text: &str) {
        let input = WriteDocumentInput {
            document: DocumentAt::Id(id),
            from: Some(self.document(project, id).await.head),
            key: self.key(),
            accepts_loss: true,
            run: None,
        };
        let write = WriteDocument::new(&self.app);
        let written = write.execute(&project.alice, input, text.as_bytes().to_vec());
        written.await.unwrap();
    }

    pub async fn put_at(&self, project: &Project, id: DocumentId, to: &str) {
        let input = MoveDocumentInput {
            document: DocumentAt::Id(id),
            to: path(to),
            from: self.document(project, id).await.head,
            run: None,
        };
        let moving = MoveDocument::new(&self.app);
        moving.execute(&project.alice, input).await.unwrap();
    }

    pub async fn remove(&self, project: &Project, id: DocumentId) {
        let input = RemoveDocumentInput {
            document: DocumentAt::Id(id),
            from: self.document(project, id).await.head,
            run: None,
        };
        let removing = RemoveDocument::new(&self.app);
        removing.execute(&project.alice, input).await.unwrap();
    }

    /// Brings the index up to the notes, and answers how many of them it got anew.
    pub async fn read_all(&mut self) -> usize {
        self.indexing.look().await.unwrap();
        let mut notes = 0;
        while let Some(read) = self.indexing.read_next().await {
            notes += read.notes.unwrap();
        }
        notes
    }

    /// The same, and gives each section its vector.
    pub async fn index(&mut self) -> usize {
        let notes = self.read_all().await;
        while self.indexing.describe_next().await.unwrap() {}
        notes
    }

    /// Brings the index up to the notes, and looks at their links.
    pub async fn check_links(&mut self) {
        self.read_all().await;
        let mut links = CheckLinks::new(&self.deps);
        links.look().await.unwrap();
        while let Some((_, checked)) = links.check_next().await {
            checked.unwrap();
        }
    }

    /// Whether these letters stand in the file of the index or in the log beside it.
    pub fn file_holds(&self, word: &str) -> bool {
        let files = ["index", "index-wal"].map(|name| self.directory.path().join(name));
        files.iter().any(|file| {
            let bytes = std::fs::read(file).unwrap_or_default();
            let mut parts = bytes.windows(word.len());
            parts.any(|part| part == word.as_bytes())
        })
    }

    /// Has the service begin anew, over the same index.
    pub fn restart(&mut self) {
        self.deps.progress = Arc::default();
        self.indexing = IndexNotes::new(&self.deps);
    }

    pub async fn find(&self, project: &Project, input: SearchNotesInput) -> FoundNotes {
        let search = SearchNotes::new(&self.deps);
        search.execute(&project.alice, input).await.unwrap()
    }
}
