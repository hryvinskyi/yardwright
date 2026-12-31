use std::ffi::OsString;

use yw_client::ClientOptions;
use yw_run_local::RunFile;

use super::*;
use crate::output::Printer;

#[test]
fn nothing_of_the_persons_own_yw_reaches_an_attempt() {
    let folder = tempfile::tempdir().unwrap();
    let env = [
        ("YW_TOKEN", "secret"),
        ("DIBS_TOKEN", "secret"),
        ("YW_RUN", "r-0123456789ab"),
        ("YW_CONFIG_DIR", "/home/alice/config"),
        ("ACME_REGION", "north"),
        (OPTED_IN_BY, "/home/alice/apart"),
    ];
    let env = env.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let ctx = Context::new(
        env.into(),
        "/home/alice/api".into(),
        Printer::new(false, false),
        ClientOptions::default(),
    );
    let settings = RunFile::parse(&format!(
        "[run]\nbase = \"release\"\nvariables = [\"YW_TOKEN\", \"DIBS_TOKEN\", \"ACME_REGION\", \"{OPTED_IN_BY}\"]\n\
         copy = [\".yw.toml\", \"web/.dibs.toml\", \"config/local.toml\"]\n\
         checks = [{{ name = \"tests\", command = \"true\" }}]\n"
    ));
    let settings = in_an_attempt(&settings.unwrap().settings);
    let around = surroundings(&ctx, Path::new("/home/alice/made"), folder.path()).unwrap();

    let mut has: Vec<&str> = around.env().keys().map(String::as_str).collect();
    has.sort_unstable();
    let mut wanted = ["ACME_REGION", OPTED_IN_BY, "YW_CONFIG_DIR", "YW_STATE_DIR"];
    wanted.sort_unstable();
    assert_eq!(has, wanted);
    let own = |name: &str| OsString::from(around.var(name).unwrap());
    assert_eq!(own("YW_CONFIG_DIR"), folder.path().join("config"));
    assert_eq!(own("YW_STATE_DIR"), folder.path().join("state"));
    // What the settings name goes on to the agents.
    assert_eq!(settings.variables, ["ACME_REGION"]);
    let copied: Vec<_> = settings.copy.iter().map(ToString::to_string).collect();
    assert_eq!(copied, ["config/local.toml"]);
}
