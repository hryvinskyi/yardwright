use std::collections::HashMap;
use std::path::PathBuf;

use super::{Config, ConfigError};

/// The configuration of a server whose database is `/data/yw.db`, with these variables besides.
fn parse(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let map: HashMap<&str, &str> = pairs.iter().copied().collect();
    Config::from_lookup(|var| match var {
        "YW_DATABASE" => Some("/data/yw.db".to_owned()),
        _ => map.get(var).map(|value| (*value).to_owned()),
    })
}

#[test]
fn a_file_stands_beside_the_database_unless_it_is_put_elsewhere_or_turned_off() {
    let files = |pairs: &[(&str, &str)]| {
        let config = parse(pairs).unwrap();
        (config.code_database, config.knowledge_database)
    };
    let at = |path: &str| Some(PathBuf::from(path));
    assert_eq!(
        files(&[]),
        (at("/data/yw.db.code"), at("/data/yw.db.knowledge"))
    );
    let elsewhere = files(&[
        ("YW_CODE_DATABASE", " /graphs/code.db "),
        ("YW_KNOWLEDGE_DATABASE", " /notes/index.db "),
    ]);
    assert_eq!(elsewhere, (at("/graphs/code.db"), at("/notes/index.db")));
    let off = files(&[
        ("YW_CODE_DATABASE", "off"),
        ("YW_KNOWLEDGE_DATABASE", "off"),
    ]);
    assert_eq!(off, (None, None));
}

#[test]
fn a_file_takes_no_place_where_something_else_of_the_server_stands() {
    let (code, knowledge) = ("YW_CODE_DATABASE", "YW_KNOWLEDGE_DATABASE");
    for (var, taken) in [
        (code, "/data/yw.db"),
        (code, "/data/yw.db.lock"),
        (code, "/snapshots"),
        (knowledge, "/data/yw.db"),
        (knowledge, "/data/yw.db-wal"),
        (knowledge, "/data/yw.db-shm"),
        (knowledge, "/data/yw.db.code"),
        (knowledge, "/data/yw.db.code-wal"),
        (knowledge, "/data/yw.db.code.lock"),
    ] {
        let refused = parse(&[(var, taken), ("YW_SNAPSHOT_DIR", "/snapshots")]).unwrap_err();
        let told = refused.to_string();
        let begins = format!("{var} is not valid");
        assert!(told.starts_with(&begins), "{taken}: {told}");
    }
    let beside = parse(&[(code, "/data/notes-journal"), (knowledge, "/data/notes")]);
    assert!(beside.is_err());
}
