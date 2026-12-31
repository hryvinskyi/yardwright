use std::collections::BTreeMap;

use yw_domain::run::setup::RunRole;

use super::*;
use crate::settings::RunFile;

#[test]
fn what_an_agent_is_given_wins_over_the_terminal_and_what_yw_sets_over_both() {
    let file = RunFile::parse(
        "[run.implementer_profile]\n\
         environment = { LOG_LEVEL = \"profile\", PROVIDER_URL = \"profile\" }\n\
         [[run.checks]]\nname = \"tests\"\ncommand = \"true\"\n",
    );
    let file = file.unwrap();
    let given = file.environment(None, RunRole::Implementer).unwrap();
    let own = |_: &str| Some(OsString::from("terminal"));
    let also = ["LOG_LEVEL", "REGION", "GIT_TERMINAL_PROMPT"].map(str::to_owned);
    let run = RunKey::parse("r-1").unwrap();
    // The program itself needs one of them.
    let whole = Environment::new(&own, &also).of_agent(Owner::run(&run), &["PROVIDER_URL"], given);
    // The last of two that have one name is the one a command gets.
    let whole: BTreeMap<String, OsString> = whole.into_iter().collect();
    for (name, value) in [
        ("REGION", "terminal"),
        ("LOG_LEVEL", "profile"),
        ("PROVIDER_URL", "profile"),
        ("GIT_TERMINAL_PROMPT", "0"),
        (RUN_VAR, "r-1"),
    ] {
        assert_eq!(whole[name], value, "{name}");
    }
}
