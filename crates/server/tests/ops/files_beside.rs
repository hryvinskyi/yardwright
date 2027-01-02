//! What a server keeps in files beside its database when it was told nothing of them.

use std::path::Path;

use serde_json::json;

use crate::support::{Place, Server, init, request};

#[test]
fn a_server_keeps_graphs_of_code_in_a_file_beside_its_database_unless_they_are_turned_off() {
    let place = Place::new();
    let token = init(&place.database());
    let catalogue = |env: &[(&str, &Path)]| {
        let server = Server::spawn(&place.database(), env);
        request(server.address, "GET", "/v1/code", &token, None)
    };

    let (status, answer) = catalogue(&[("YW_CODE_DATABASE", "off".as_ref())]);
    assert_eq!(status, 503, "{answer}");
    assert!(!place.path("yw.db.code").exists());

    let (status, answer) = catalogue(&[]);
    assert_eq!(status, 200, "{answer}");
    assert!(place.path("yw.db.code").exists());
}

#[test]
fn a_server_that_tries_the_knowledge_base_keeps_its_index_in_a_file_beside_its_database() {
    let place = Place::new();
    let token = init(&place.database());
    drop(Server::spawn(&place.database(), &[]));
    assert!(!place.path("yw.db.knowledge").exists());

    let server = Server::spawn(&place.database(), &[("YW_TRIAL_KNOWLEDGE", "1".as_ref())]);
    let settings = json!({"knowledge": {"enabled": true}}).to_string();
    let set = Some(&*settings);
    let (status, answer) = request(server.address, "PUT", "/v1/admin/settings", &token, set);
    assert_eq!(status, 200, "{answer}");
    let search = "/v1/knowledge/search?q=plan";
    let (status, answer) = request(server.address, "GET", search, &token, None);
    assert_eq!(status, 200, "{answer}");
    assert!(answer.contains(r#""meaning":"off""#), "{answer}");
    assert!(place.path("yw.db.knowledge").exists());
}

#[test]
fn a_file_of_somebody_else_stays_as_it_is_and_stops_nothing_but_the_search() {
    let place = Place::new();
    let token = init(&place.database());
    let theirs = place.path("letter.txt");
    std::fs::write(&theirs, "Dear Bob").unwrap();
    let server = Server::spawn(
        &place.database(),
        &[
            ("YW_TRIAL_KNOWLEDGE", "1".as_ref()),
            ("YW_KNOWLEDGE_DATABASE", &theirs),
        ],
    );
    let settings = json!({"knowledge": {"enabled": true}}).to_string();
    let set = Some(&*settings);
    let (status, answer) = request(server.address, "PUT", "/v1/admin/settings", &token, set);
    assert_eq!(status, 200, "{answer}");
    let documents = "/v1/knowledge/documents";
    let (status, answer) = request(server.address, "GET", documents, &token, None);
    assert_eq!(status, 200, "{answer}");
    let search = "/v1/knowledge/search?q=plan";
    let (status, answer) = request(server.address, "GET", search, &token, None);
    assert_eq!(status, 503, "{answer}");
    assert!(answer.contains("knowledge_search_unavailable"), "{answer}");
    assert_eq!(std::fs::read(&theirs).unwrap(), b"Dear Bob");
}
