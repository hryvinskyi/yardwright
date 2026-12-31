//! The graphs of code as a server keeps them that was told nothing of them.

use crate::support::{Place, Server, init, request};

#[test]
fn a_server_keeps_graphs_of_code_in_a_file_beside_its_database_unless_they_are_turned_off() {
    let place = Place::new();
    let token = init(&place.database());
    let catalogue = |env: &[(&str, &std::path::Path)]| {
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
