//! A machine that reads a commit into a graph of its own and publishes it by requests, as a client
//! does: it announces the snapshot, sends the packs it promised and then only the facts that the server
//! asks for.

use std::collections::BTreeMap;
use std::io::{Read, Write};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tempfile::TempDir;

use yw_code_model::digest::Digest;
use yw_code_model::facts::{
    self, DeclarationKind, FactsVersion, FileFacts, FileModule, GrammarVersion, ModuleRef,
    NameGround, ReferenceRole,
};
use yw_code_model::fakes::{FactsBuilder, leads_to, segments};
use yw_code_model::names::{Directory, Ecosystem, Language, RelativePath, RepositoryId};
use yw_code_model::packages::{Dependency, Package, Reach, SourceRoot};
use yw_code_model::publication::{
    Manifest, NewPublication, Pack, PackCursor, PackKind, PackRows, Pointer, Requirements, Target,
    TextPart,
};
use yw_code_model::reader::Page;
use yw_code_model::snapshot::{Layer, Revision, SelectionVersion, Shelf};
use yw_code_store::{
    ExtractError, Extractor, ListedFile, Listing, Purpose, SourceError, Store, Versions, ViewKey,
    ViewName, ViewSource,
};

use crate::support::{Answer, PEER, Person, World};

/// The files of a commit. Each line of one declares the function that is its second word. In the body of
/// it the word `src/total#total` calls a function of another file, and `far::post` one of a package.
pub const FILES: [(&str, &str); 3] = [
    ("src/bill.rs", "fn bill"),
    ("src/cart.rs", "fn checkout"),
    ("src/total.rs", "fn total"),
];

/// The code of the package `far`, which is `api`.
pub const LIBRARY: [(&str, &str); 1] = [("src/lib.rs", "fn post { src/lib#own }\nfn own")];

/// The code of `web`, which is built from `far`.
pub const CONSUMER: [(&str, &str); 1] = [("src/app.rs", "fn ask { far::post }")];

/// A commit that is read.
struct Commit {
    revision: Revision,
    files: BTreeMap<String, String>,
    packages: Vec<Package>,
}

impl ViewSource for Commit {
    fn list(&self) -> Result<Listing, SourceError> {
        let files = self.files.iter().map(|(path, text)| ListedFile {
            path: RelativePath::parse(path).unwrap(),
            stamp: text.clone(),
            language: Language::rust(),
        });
        Ok(Listing {
            revision: self.revision.clone(),
            layer: Layer::Revision,
            at: None,
            selection: SelectionVersion(1),
            files: files.collect(),
            packages: self.packages.clone(),
            gaps: Vec::new(),
            unread: 0,
        })
    }

    fn read(&self, file: &ListedFile) -> Result<Vec<u8>, SourceError> {
        Ok(self.files[file.path.as_str()].clone().into_bytes())
    }

    fn is_still(&self, _: &Listing) -> Result<bool, SourceError> {
        Ok(true)
    }
}

struct Lines;

impl Extractor for Lines {
    fn versions(&self) -> Versions {
        // The one that the builder of the facts names.
        let grammar = GrammarVersion("fake".to_owned());
        Versions {
            facts: FactsVersion::CURRENT,
            grammars: BTreeMap::from([(Language::rust(), grammar)]),
        }
    }

    fn extract(
        &self,
        path: &RelativePath,
        _: &Language,
        bytes: &[u8],
    ) -> Result<FileFacts, ExtractError> {
        let module: Vec<&str> = path.as_str().trim_end_matches(".rs").split('/').collect();
        let text = std::str::from_utf8(bytes)?;
        let own = FileModule::Tree(segments(&module));
        let mut facts = FactsBuilder::new(Language::rust(), own, text);
        for line in text.lines() {
            let name = line.split(' ').nth(1).unwrap();
            facts.declare(DeclarationKind::Function, line, name);
        }
        for word in text.split_whitespace() {
            // The name stands behind the sign, and what is before it may hold it too.
            let (piece, name, module) = if let Some((file, name)) = word.split_once('#') {
                let file: Vec<&str> = file.split('/').collect();
                (format!("#{name}"), name, ModuleRef::Tree(segments(&file)))
            } else if let Some((package, name)) = word.split_once("::") {
                let package = ModuleRef::Absolute(segments(&[package]));
                (format!("::{name}"), name, package)
            } else {
                continue;
            };
            let called = facts::Target::Path(leads_to(module, name, NameGround::Import));
            facts.refer(ReferenceRole::Call, &piece, name, called);
        }
        Ok(facts.build().unwrap())
    }
}

/// The graph of one commit on the machine of its publisher.
pub struct Machine {
    store: Store,
    key: ViewKey,
    /// The texts of the files, when they are published too.
    texts: Option<BTreeMap<Digest, String>>,
    _directory: TempDir,
}

/// The revision whose name is this digit forty times.
pub fn revision(digit: char) -> Revision {
    Revision::parse(&digit.to_string().repeat(40)).unwrap()
}

/// The branch `main`.
pub fn main_branch() -> Target {
    Target::Branch("main".to_owned())
}

impl Machine {
    /// Reads the commit [`revision`] of [`FILES`], with `changed` in place of those of these paths.
    pub fn reads(digit: char, changed: &[(&str, &str)]) -> Self {
        let files: Vec<(&str, &str)> = FILES.iter().chain(changed).copied().collect();
        Self::reads_of("api", digit, &files, Vec::new())
    }

    /// Reads the commit [`revision`] of a repository with these files and packages. Of two files at one
    /// path the second counts.
    pub fn reads_of(
        repository: &str,
        digit: char,
        files: &[(&str, &str)],
        packages: Vec<Package>,
    ) -> Self {
        let files = files.iter();
        let files = files.map(|(path, text)| ((*path).to_owned(), (*text).to_owned()));
        let commit = Commit {
            revision: revision(digit),
            files: files.collect(),
            packages,
        };
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(&directory.path().join("graph.db"), Purpose::Machine).unwrap();
        let key = ViewKey {
            shelf: Shelf {
                project: "local".to_owned(),
                repository: RepositoryId::parse(repository).unwrap(),
            },
            name: ViewName::Revision(commit.revision.clone()),
        };
        store.synchronise(&key, None, &commit, &Lines).unwrap();
        Self {
            store,
            key,
            texts: None,
            _directory: directory,
        }
    }

    /// The same graph, published with the texts of these files, which it was read from.
    pub fn with_texts_of(mut self, files: &[(&str, &str)]) -> Self {
        let texts = files.iter();
        let texts = texts.map(|(_, text)| (Digest::of(text.as_bytes()), (*text).to_owned()));
        self.texts = Some(texts.collect());
        self
    }

    /// What the snapshot consists of.
    pub fn manifest(&self) -> Manifest {
        Manifest {
            texts: self.texts.is_some(),
            ..self.store.manifest(&self.key).unwrap()
        }
    }

    /// The announcement of the snapshot as `target`.
    pub fn announces(&self, target: Target, replaces: Option<Pointer>) -> Value {
        self.announces_over(target, None, replaces)
    }

    /// The announcement of the snapshot as `target`, whose revision left the default branch at `base`.
    fn announces_over(
        &self,
        target: Target,
        base: Option<Revision>,
        replaces: Option<Pointer>,
    ) -> Value {
        let new = NewPublication {
            target,
            base,
            replaces,
            out_of_order: false,
            requirements: Requirements::default(),
            manifest: self.manifest(),
        };
        serde_json::to_value(new).unwrap()
    }

    /// The packs that the announcement promises.
    pub fn promised(&self) -> Vec<Pack> {
        let kinds = PackKind::PROMISED.into_iter();
        kinds.flat_map(|kind| self.packs_of(kind)).collect()
    }

    /// Every pack of a kind.
    pub fn packs_of(&self, kind: PackKind) -> Vec<Pack> {
        packs(|after| self.store.packs_of(&self.key, kind, after).unwrap())
    }

    /// The facts of these digests.
    pub fn facts(&self, digests: &[Digest]) -> Vec<Pack> {
        self.store.facts_for(&self.key, digests).unwrap()
    }

    /// The texts of these digests.
    fn texts_of(&self, digests: &[Digest]) -> Pack {
        let texts = self.texts.as_ref().unwrap();
        let parts = digests.iter();
        let parts = parts.flat_map(|digest| TextPart::cut(texts[digest].as_bytes()));
        Pack {
            place: 0,
            rows: PackRows::Texts(parts.collect()),
        }
    }
}

fn a_package(name: &str) -> Package {
    Package {
        name: name.to_owned(),
        version: None,
        ecosystem: Ecosystem::cargo(),
        directory: Directory::default(),
        manifest: RelativePath::parse("manifest").unwrap(),
        roots: Vec::new(),
        dependencies: Vec::new(),
        features: Default::default(),
    }
}

/// The graph of `api` with these files, as this version of `far`.
pub fn library(digit: char, version: &str, files: &[(&str, &str)]) -> Machine {
    let root = SourceRoot {
        directory: Directory::of(RelativePath::parse("src/lib").unwrap()),
        prefix: vec!["far".to_owned()],
        each_file_alone: false,
        test: false,
        reach: Reach::default(),
    };
    let far = Package {
        version: Some(version.to_owned()),
        roots: vec![root],
        ..a_package("far")
    };
    Machine::reads_of("api", digit, files, vec![far])
}

/// The graph of `web` with these files, whose lock file holds `far` 1.2.0.
pub fn consumer(digit: char, files: &[(&str, &str)]) -> Machine {
    let far = Dependency {
        name: "far".to_owned(),
        imported_as: Vec::new(),
        requirement: Some("^1".to_owned()),
        locked: vec!["1.2.0".to_owned()],
        local: None,
        development: false,
        site: None,
        manifest: RelativePath::parse("manifest").unwrap(),
    };
    let app = Package {
        dependencies: vec![far],
        ..a_package("app")
    };
    Machine::reads_of("web", digit, files, vec![app])
}

/// The packs that `next` gives, each asked for with the place where the last one ended.
fn packs(mut next: impl FnMut(Option<&str>) -> Option<Pack>) -> Vec<Pack> {
    let mut packs = Vec::new();
    let mut after: Option<PackCursor> = None;
    while let Some(pack) = next(after.as_ref().map(ToString::to_string).as_deref()) {
        after = PackCursor::behind(after.as_ref(), &pack);
        packs.push(pack);
        assert!(packs.len() < 99, "the packs have no end");
    }
    packs
}

/// The bytes as one gzip member.
pub fn gzip(content: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(content).unwrap();
    encoder.finish().unwrap()
}

/// What a publication came to.
pub struct Outcome {
    /// The facts of how many files the server asked for.
    pub asked: usize,
    /// The last answer.
    pub answer: Answer,
}

impl Outcome {
    /// Where the target stands now that the snapshot is published.
    pub fn pointer(&self) -> Pointer {
        assert_eq!(self.answer.status, StatusCode::OK, "{}", self.answer.body);
        assert_eq!(self.answer.body["state"], "published");
        serde_json::from_value(self.answer.body["pointer"].clone()).unwrap()
    }
}

/// Somebody who publishes graphs.
pub struct Publisher<'a> {
    pub world: &'a World,
    pub who: &'a Person,
}

impl Publisher<'_> {
    /// Announces the snapshot to its repository and answers the path of the publication.
    pub async fn announce(&self, body: Value) -> String {
        let repository = body["manifest"]["inputs"]["repository"].as_str().unwrap();
        let publications = format!("/v1/code/{repository}/publications");
        let begun = self.world.post(self.who, &publications, body).await;
        assert_eq!(begun.status, StatusCode::OK, "{}", begun.body);
        let id = begun.body["id"].as_str().unwrap();
        format!("{publications}/{id}")
    }

    /// Sends these bytes as the pack of this digest.
    pub async fn put(&self, publication: &str, digest: &Digest, sent: Vec<u8>) -> Answer {
        let request = Request::builder()
            .method(Method::PUT)
            .uri(format!("{publication}/packs/{digest}"))
            .header(header::AUTHORIZATION, format!("Bearer {}", self.who.token))
            .header(header::CONTENT_TYPE, "application/gzip")
            .header(header::CONTENT_LENGTH, sent.len())
            .body(Body::from(sent))
            .unwrap();
        self.world.send(request, PEER).await
    }

    /// Sends a pack, and answers whether the server had all of it.
    pub async fn send(&self, publication: &str, pack: &Pack) -> bool {
        let text = pack.encode().unwrap();
        let digest = Digest::of(text.as_bytes());
        let taken = self.put(publication, &digest, gzip(text.as_bytes())).await;
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
        taken.body["was_there"].as_bool().unwrap()
    }

    /// The facts that the server still asks for.
    pub async fn missing(&self, publication: &str) -> Vec<Digest> {
        self.missing_of(publication, "facts").await
    }

    async fn missing_of(&self, publication: &str, kind: &str) -> Vec<Digest> {
        let path = format!("{publication}/missing?kind={kind}");
        let missing = self.world.get(self.who, &path).await;
        assert_eq!(missing.status, StatusCode::OK, "{}", missing.body);
        let page: Page<Digest> = serde_json::from_value(missing.body).unwrap();
        assert!(!page.more);
        page.rows
    }

    /// Asks for the snapshot to be published.
    pub async fn finish(&self, publication: &str) -> Answer {
        let path = format!("{publication}/publish");
        self.world.post(self.who, &path, json!({})).await
    }

    /// Publishes the graph of a machine on `main`.
    pub async fn publish(&self, machine: &Machine, replaces: Option<Pointer>) -> Outcome {
        let new = machine.announces(main_branch(), replaces);
        self.publish_as(machine, new).await
    }

    /// Publishes the graph of a machine on a new branch of this name, which left `main` at `base`.
    pub async fn publish_branch(&self, machine: &Machine, name: &str, base: Revision) -> Pointer {
        self.move_branch(machine, name, base, None).await
    }

    /// Publishes the graph of a machine on the branch of this name, in place of what it pointed to.
    pub async fn move_branch(
        &self,
        machine: &Machine,
        name: &str,
        base: Revision,
        replaces: Option<Pointer>,
    ) -> Pointer {
        let target = Target::Branch(name.to_owned());
        let new = machine.announces_over(target, Some(base), replaces);
        self.publish_as(machine, new).await.pointer()
    }

    async fn publish_as(&self, machine: &Machine, new: Value) -> Outcome {
        let publication = self.announce(new).await;
        for pack in machine.promised() {
            self.send(&publication, &pack).await;
        }
        let missing = self.missing(&publication).await;
        for pack in machine.facts(&missing) {
            self.send(&publication, &pack).await;
        }
        if machine.texts.is_some() {
            let asked = self.missing_of(&publication, "texts").await;
            self.send(&publication, &machine.texts_of(&asked)).await;
        }
        Outcome {
            asked: missing.len(),
            answer: self.finish(&publication).await,
        }
    }

    /// Every pack of a kind that the server gives out of a snapshot.
    pub async fn restore(&self, snapshot: &str, kind: PackKind) -> Vec<Pack> {
        let mut found = Vec::new();
        let mut after: Option<PackCursor> = None;
        loop {
            let from = after.as_ref().map(ToString::to_string);
            let query = from.map_or(String::new(), |from| format!("?after={from}"));
            let path = format!("{snapshot}/packs/{}{query}", kind.name());
            let request = Request::builder()
                .uri(path)
                .header(header::AUTHORIZATION, format!("Bearer {}", self.who.token))
                .body(Body::empty())
                .unwrap();
            let answer = self.world.open(request).await;
            if answer.status() == StatusCode::NO_CONTENT {
                return found;
            }
            assert_eq!(answer.status(), StatusCode::OK);
            assert_eq!(answer.headers()[header::CONTENT_TYPE], "application/gzip");
            let sent = answer.into_body().collect().await.unwrap().to_bytes();
            let mut text = String::new();
            GzDecoder::new(&*sent).read_to_string(&mut text).unwrap();
            let pack = Pack::decode(&text).unwrap();
            after = PackCursor::behind(after.as_ref(), &pack);
            found.push(pack);
            assert!(found.len() < 99, "the packs have no end");
        }
    }
}
