//! A project moved from one server to another with the operator's commands: what each command says
//! and how it exits, what the servers on both sides answer their members afterwards, and that
//! nothing printed or logged on the way holds a secret.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use time::OffsetDateTime;

use yw_app::ports::{Store, TokenOwner, TokenSealer};
use yw_domain::ids::ItemId;
use yw_domain::project::ProjectSlug;
use yw_domain::tracker::{ActionOn, ActionPayload, NewAction};
use yw_fake_endpoints::FakeGitHub;
use yw_store_sqlite::SqliteStore;
use yw_token_cipher::{OsNonces, TokenKey, XChaChaSealer};

use crate::support::{Place, Ran, Server, body_of, init, request, run, token_of};

const ALICE_GITHUB: &str = "ghp_madeUpAliceToken0000000000000000006";
const BOB_GITHUB: &str = "ghp_madeUpBobToken000000000000000000002";

/// The key of the server a project leaves, and the key of the one it comes to.
const KEY_HERE: &[u8; 32] = b"KqWzVjXyPfGhTnBmRdLsCkZvQxJwYpFg";
const KEY_THERE: &[u8; 32] = b"nUbRtEoAiSuDyMcNvOeIaHrTwGlPzXqK";

/// Everything the commands and the servers of one test printed and logged, apart from the tokens a
/// command was asked for.
#[derive(Default)]
struct Heard(String);

impl Heard {
    /// Runs the binary on the database of `place` and keeps what it printed.
    fn run(&mut self, place: &Place, args: &[&str], env: &[(&str, &Path)]) -> Ran {
        let ran = run(&place.database(), args, env);
        self.0.push_str(&ran.stdout);
        self.0.push_str(&ran.stderr);
        ran
    }

    /// Stops the server and keeps what it logged.
    fn stop(&mut self, server: Server) {
        self.0.push_str(&server.killed_with_its_log());
    }

    /// Asserts that nothing heard holds a yw token, a part of a GitHub token or a part of a key,
    /// the key written as text, in hex or as a list of numbers.
    fn assert_no_secret(&self) {
        let is_secret_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        for (at, marker) in self.0.match_indices("yw_") {
            let rest = &self.0[at + marker.len()..];
            let length = rest.chars().take_while(|c| is_secret_char(*c)).count();
            assert!(length < 32, "a yw token was printed: {}", self.0);
        }
        let key_parts = [KEY_HERE, KEY_THERE].into_iter().flat_map(|key| {
            key.windows(8).flat_map(|part| {
                let hex: String = part.iter().map(|byte| format!("{byte:02x}")).collect();
                let list: Vec<String> = part.iter().map(u8::to_string).collect();
                [
                    String::from_utf8(part.to_vec()).unwrap(),
                    hex,
                    list.join(", "),
                    list.join(","),
                ]
            })
        });
        let token_parts = [ALICE_GITHUB, BOB_GITHUB].into_iter().flat_map(|token| {
            token
                .as_bytes()
                .windows(12)
                .map(|part| String::from_utf8(part.to_vec()).unwrap())
        });
        for part in key_parts.chain(token_parts) {
            assert!(!self.0.contains(&part), "'{part}' in: {}", self.0);
        }
    }
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Asserts that the command did what it was asked and said each of `parts`.
fn assert_said(ran: &Ran, parts: &[&str]) {
    assert_eq!(ran.code, Some(0), "{ran:?}");
    for part in parts {
        assert!(ran.stdout.contains(part), "'{part}' is not in: {ran:?}");
    }
}

/// Asserts that the command exited with `code`, printed no answer and said each of `parts`.
fn assert_refused(ran: &Ran, code: i32, parts: &[&str]) {
    assert_eq!(ran.code, Some(code), "{ran:?}");
    assert_eq!(ran.stdout, "", "{ran:?}");
    for part in parts {
        assert!(ran.stderr.contains(part), "'{part}' is not in: {ran:?}");
    }
}

/// Adds `bob` to the project `widgets` and answers his token.
fn add_bob(place: &Place) -> String {
    token_of(&run(
        &place.database(),
        &[
            "admin",
            "member",
            "add",
            "--project",
            "widgets",
            "bob",
            "--name",
            "Bob",
        ],
        &[],
    ))
}

/// Exports `widgets` with no address to a file in `place` and answers its path.
fn export(heard: &mut Heard, place: &Place) -> PathBuf {
    let file = place.path("widgets.yw");
    let exported = heard.run(
        place,
        &["admin", "project", "export", "widgets", "--to", text(&file)],
        &[],
    );
    assert_eq!(exported.code, Some(0), "{exported:?}");
    file
}

/// Asks for a new item as the member of `token`, and answers the status and the body.
fn create_item(server: &Server, token: &str, title: &str) -> (u16, serde_json::Value) {
    let body = json!({ "title": title }).to_string();
    let (status, answer) = request(server.address, "POST", "/v1/items", token, Some(&body));
    (status, body_of(&answer))
}

/// The ids of the items `phrase` finds, asked for until there is one or the time is up.
fn found(server: &Server, token: &str, phrase: &str) -> Vec<u64> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let path = format!("/v1/search?q={phrase}");
        let (status, answer) = request(server.address, "GET", &path, token, None);
        assert_eq!(status, 200, "{answer}");
        let hits: Vec<u64> = body_of(&answer)["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|hit| hit["id"].as_u64().unwrap())
            .collect();
        if !hits.is_empty() || Instant::now() > deadline {
            return hits;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Writes a key file only its owner may read, and answers its path.
fn key_file(place: &Place, name: &str, bytes: &[u8]) -> PathBuf {
    let path = place.path(name);
    std::fs::write(&path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    path
}

/// The GitHub tokens stored for `widgets` in the database of `place`, each opened for its member
/// under `key`: their handle, and the token when it opens.
async fn github_tokens(place: &Place, key: &[u8]) -> Vec<(String, Option<String>)> {
    let sealer = XChaChaSealer::new(TokenKey::from_bytes(key).unwrap(), Arc::new(OsNonces));
    let store = SqliteStore::open(&place.database()).await.unwrap();
    let mut tx = store.read().await.unwrap();
    let slug = ProjectSlug::parse("widgets").unwrap();
    let project = tx.project_by_slug(&slug).await.unwrap().unwrap().id;
    let stored = tx.tracker_tokens(project).await.unwrap();
    let mut tokens = Vec::new();
    for member in tx.members(project).await.unwrap() {
        let owner = TokenOwner {
            project,
            member: member.id,
        };
        if let Some(token) = stored.iter().find(|token| token.member == member.id) {
            let opened = sealer.open(&token.sealed, owner);
            tokens.push((
                member.handle.to_string(),
                opened.map(|token| token.expose().to_owned()),
            ));
        }
    }
    drop(tx);
    store.close().await;
    tokens.sort();
    tokens
}

#[test]
fn a_moved_project_is_frozen_on_the_server_it_left_and_served_by_the_other_under_its_new_name() {
    let mut heard = Heard::default();
    let (here, there) = (Place::new(), Place::new());
    let alice = init(&here.database());
    let left = Server::spawn(&here.database(), &[]);
    let (status, created) = create_item(&left, &alice, "Export invoices as CSV");
    assert_eq!(status, 201, "{created}");
    let item = created["item"]["id"].as_u64().unwrap();
    let file = here.path("widgets.yw");

    let exported = heard.run(
        &here,
        &[
            "admin",
            "project",
            "export",
            "widgets",
            "--to",
            text(&file),
            "--moved-to",
            "https://yw.example.com",
        ],
        &[],
    );
    assert_said(
        &exported,
        &[
            "'widgets'",
            text(&file),
            "can only be read",
            "https://yw.example.com",
            "conversations",
            "delete",
        ],
    );
    let (status, refused) = create_item(&left, &alice, "Round the totals");
    assert_eq!(status, 409, "{refused}");
    assert_eq!(
        refused["error"]["details"]["moved_to"], "https://yw.example.com",
        "{refused}"
    );
    for args in [
        &[
            "admin",
            "member",
            "add",
            "--project",
            "widgets",
            "bob",
            "--name",
            "Bob",
        ][..],
        &["admin", "token", "rotate", "widgets", "alice"][..],
    ] {
        let sentence = "this project moved to https://yw.example.com; here it can only be read";
        assert_refused(&heard.run(&here, args, &[]), 1, &[sentence]);
    }

    let came = Server::spawn(&there.database(), &[]);
    let imported = heard.run(
        &there,
        &[
            "admin",
            "project",
            "import",
            text(&file),
            "--as",
            "widgets-2",
        ],
        &[],
    );
    assert_said(
        &imported,
        &[
            "'widgets-2'",
            "1 member",
            "1 item",
            ".yw.toml",
            "yw login",
            "yw notify",
            "not coordinated",
        ],
    );
    let (status, answer) = request(came.address, "GET", "/v1/me", &alice, None);
    assert_eq!(status, 200, "her token from the other server: {answer}");
    let me = body_of(&answer);
    assert_eq!(me["member"]["handle"], "alice", "{answer}");
    assert_eq!(me["project"]["slug"], "widgets-2", "{answer}");
    assert_eq!(found(&came, &alice, "invoices"), [item]);

    heard.stop(left);
    heard.stop(came);
    heard.assert_no_secret();
}

#[tokio::test]
async fn github_tokens_move_under_the_key_of_the_new_server_or_their_members_are_named() {
    let mut heard = Heard::default();
    let here = Place::new();
    let alice = init(&here.database());
    let bob = add_bob(&here);
    let github = FakeGitHub::start().unwrap();
    github.user(ALICE_GITHUB, "alice-gh", Some("repo, project"));
    github.user(BOB_GITHUB, "bob-gh", Some("repo, project"));
    let key_here = key_file(&here, "here.key", KEY_HERE);
    let server = Server::spawn(
        &here.database(),
        &[
            ("YW_TOKEN_KEY_FILE", &key_here),
            ("YW_GITHUB_API_URL", Path::new(&github.url())),
        ],
    );
    for (member, token) in [(&alice, ALICE_GITHUB), (&bob, BOB_GITHUB)] {
        let path = "/v1/tracker/token";
        let (status, answer) = request(server.address, "PUT", path, member, Some(token));
        assert_eq!(status, 200, "{answer}");
    }
    heard.stop(server);
    let file = export(&mut heard, &here);

    let there = Place::new();
    let key_there = key_file(&there, "there.key", KEY_THERE);
    let import = ["admin", "project", "import", text(&file)];
    let kept = heard.run(
        &there,
        &[&import[..], &["--source-key", text(&key_here)]].concat(),
        &[("YW_TOKEN_KEY_FILE", &key_there)],
    );
    assert_said(&kept, &["2 members", "2 GitHub tokens"]);
    assert!(!kept.stdout.contains("yw tracker token set"), "{kept:?}");
    assert_eq!(
        github_tokens(&there, KEY_THERE).await,
        [
            ("alice".to_owned(), Some(ALICE_GITHUB.to_owned())),
            ("bob".to_owned(), Some(BOB_GITHUB.to_owned())),
        ]
    );

    let without = Place::new();
    let dropped = heard.run(&without, &import, &[("YW_TOKEN_KEY_FILE", &key_there)]);
    assert_said(
        &dropped,
        &[
            "alice, bob",
            "was not given",
            "--source-key",
            "yw tracker token set",
        ],
    );
    assert_eq!(github_tokens(&without, KEY_THERE).await, []);

    heard.assert_no_secret();
}

#[tokio::test]
async fn a_project_with_unsent_writes_is_not_exported_and_stays_writable() {
    let mut heard = Heard::default();
    let place = Place::new();
    let alice = init(&place.database());
    let server = Server::spawn(&place.database(), &[]);
    let (status, created) = create_item(&server, &alice, "Export invoices as CSV");
    assert_eq!(status, 201, "{created}");
    let item = ItemId(created["item"]["id"].as_u64().unwrap());
    heard.stop(server);
    let store = SqliteStore::open(&place.database()).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let slug = ProjectSlug::parse("widgets").unwrap();
    let project = tx.project_by_slug(&slug).await.unwrap().unwrap().id;
    for held in [false, false, true] {
        let unsent = NewAction {
            on: ActionOn::Item(item),
            key: None,
            author: None,
            payload: ActionPayload::SetFields,
            login: None,
            held,
            at: OffsetDateTime::UNIX_EPOCH,
        };
        tx.insert_tracker_action(project, &unsent).await.unwrap();
    }
    tx.commit().await.unwrap();
    store.close().await;
    let file = place.path("widgets.yw");

    let refused = heard.run(
        &place,
        &["admin", "project", "export", "widgets", "--to", text(&file)],
        &[],
    );

    assert_refused(&refused, 1, &["2 queued", "1 held"]);
    assert!(!file.exists());
    add_bob(&place);
    heard.assert_no_secret();
}

#[test]
fn a_taken_slug_is_refused_with_the_option_that_names_another() {
    let mut heard = Heard::default();
    let (here, there) = (Place::new(), Place::new());
    init(&here.database());
    let file = export(&mut heard, &here);
    init(&there.database());

    let refused = heard.run(&there, &["admin", "project", "import", text(&file)], &[]);

    assert_refused(&refused, 1, &["'widgets'", "--as"]);
    heard.assert_no_secret();
}

#[test]
fn an_import_says_that_it_made_the_database_only_when_there_was_none() {
    let mut heard = Heard::default();
    let (here, there) = (Place::new(), Place::new());
    init(&here.database());
    let file = export(&mut heard, &here);
    let import = ["admin", "project", "import", text(&file)];
    let none_there = format!("no database at {}", text(&there.database()));

    let imported = heard.run(&there, &import, &[]);
    assert_said(&imported, &["'widgets'"]);
    for part in [&none_there, "new one", "YW_DATABASE"] {
        assert!(imported.stderr.contains(part), "'{part}': {imported:?}");
    }

    let again = heard.run(&there, &import, &[]);
    assert_refused(&again, 1, &["already on this server"]);
    assert!(!again.stderr.contains(&none_there), "{again:?}");
    heard.assert_no_secret();
}

#[test]
fn a_file_that_is_missing_or_no_export_is_refused_and_no_database_is_made() {
    let mut heard = Heard::default();
    let place = Place::new();
    let missing = place.path("missing.yw");
    let notes = place.path("notes.txt");
    std::fs::write(&notes, "notes of last week").unwrap();
    for (file, parts) in [
        (&missing, &["there is no file at"][..]),
        (
            &notes,
            &[
                "is not an export",
                "yw-server admin project export",
                "yw-server restore",
            ][..],
        ),
    ] {
        let refused = heard.run(&place, &["admin", "project", "import", text(file)], &[]);
        assert_refused(&refused, 1, &[&[text(file)][..], parts].concat());
        assert!(!place.database().exists(), "{}", file.display());
    }
    heard.assert_no_secret();
}

#[test]
fn a_reopened_project_is_written_again_and_its_file_is_not_to_be_imported_any_more() {
    let mut heard = Heard::default();
    let place = Place::new();
    let alice = init(&place.database());
    let server = Server::spawn(&place.database(), &[]);
    let broken = key_file(&place, "broken.key", b"short");
    let env: &[(&str, &Path)] = &[("YW_TOKEN_KEY_FILE", &broken)];
    let file = place.path("widgets.yw");
    let exported = heard.run(
        &place,
        &["admin", "project", "export", "widgets", "--to", text(&file)],
        env,
    );
    assert_said(&exported, &["--moved-to", "another file"]);
    let (status, refused) = create_item(&server, &alice, "Round the totals");
    assert_eq!(status, 409, "{refused}");

    let delete = heard.run(&place, &["admin", "project", "delete", "widgets"], env);
    assert_said(&delete, &["is to be deleted"]);
    let reopen = ["admin", "project", "reopen", "widgets"];
    let keep = "yw-server admin project keep widgets";
    let reopened = heard.run(&place, &reopen, env);
    let said = [
        "'widgets'",
        "still to be deleted",
        keep,
        "must not be imported any more",
        "Delete them once the project is kept",
    ];
    assert_said(&reopened, &said);
    let (status, refused) = create_item(&server, &alice, "Round the totals");
    assert_eq!(status, 409, "{refused}");
    let kept = heard.run(&place, &["admin", "project", "keep", "widgets"], env);
    assert_said(&kept, &["'widgets'"]);
    let (status, created) = create_item(&server, &alice, "Round the totals");
    assert_eq!(status, 201, "{created}");

    let again = heard.run(&place, &reopen, env);
    assert_refused(&again, 1, &["'widgets' did not move"]);
    heard.stop(server);
    heard.assert_no_secret();
}

#[test]
fn a_key_file_an_import_cannot_use_is_a_refused_configuration_and_no_database_is_made() {
    let mut heard = Heard::default();
    let place = Place::new();
    let short = key_file(&place, "short.key", b"short");
    let usable = key_file(&place, "usable.key", KEY_THERE);
    let import = [
        "admin",
        "project",
        "import",
        "widgets.yw",
        "--source-key",
        text(&short),
    ];
    for (own, named_by) in [(&short, "YW_TOKEN_KEY_FILE"), (&usable, "--source-key")] {
        let refused = heard.run(&place, &import, &[("YW_TOKEN_KEY_FILE", own)]);
        assert_refused(&refused, 2, &[named_by, text(&short), "32 bytes"]);
    }
    assert!(!place.database().exists());
    heard.assert_no_secret();
}

#[test]
fn the_cause_of_a_failed_import_is_in_the_log() {
    let mut heard = Heard::default();
    let (here, there) = (Place::new(), Place::new());
    init(&here.database());
    let file = export(&mut heard, &here);
    let cut = here.path("cut.yw");
    let whole = std::fs::read(&file).unwrap();
    std::fs::write(&cut, &whole[..8192]).unwrap();

    let failed = heard.run(&there, &["admin", "project", "import", text(&cut)], &[]);

    assert_refused(&failed, 1, &[text(&cut), "\"cause\":", "malformed"]);
    heard.assert_no_secret();
}
