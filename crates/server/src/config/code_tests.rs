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
fn the_graphs_stand_beside_the_database_unless_they_are_put_elsewhere_or_turned_off() {
    let file = |pairs: &[(&str, &str)]| parse(pairs).unwrap().code_database;
    assert_eq!(file(&[]), Some(PathBuf::from("/data/yw.db.code")));
    assert_eq!(
        file(&[("YW_CODE_DATABASE", " /graphs/code.db ")]),
        Some(PathBuf::from("/graphs/code.db"))
    );
    assert_eq!(file(&[("YW_CODE_DATABASE", "off")]), None);
}

#[test]
fn the_graphs_take_no_place_where_something_else_of_the_server_stands() {
    for taken in ["/data/yw.db", "/data/yw.db.lock", "/snapshots"] {
        let refused = parse(&[
            ("YW_CODE_DATABASE", taken),
            ("YW_SNAPSHOT_DIR", "/snapshots"),
        ])
        .unwrap_err();
        let told = refused.to_string();
        assert!(told.starts_with("YW_CODE_DATABASE is not valid"), "{told}");
    }
}
