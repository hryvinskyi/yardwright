use std::collections::BTreeSet;

use crate::isolation::configuration;

const CONFIG: &str = "sandbox_mode = 'read-only'\nweb_search = 'disabled'\n[features]\napps = false\nplugins = false\nhooks = true\n";
const APPROVAL: &str = "\n[hooks.state.fixture]\ntrusted_hash = 'sha256:1111111111111111111111111111111111111111111111111111111111111111'\n";

#[test]
fn isolation_configuration_accepts_only_approved_hooks_and_disabled_extensions() {
    let hooks = BTreeSet::from(["fixture".to_owned()]);
    assert!(configuration(&format!("{CONFIG}{APPROVAL}"), &hooks).is_ok());

    for changed in [
        CONFIG.to_owned(),
        format!("{CONFIG}{APPROVAL}\n[projects.fixture]\ntrust_level = 'trusted'\n"),
        format!("{CONFIG}{APPROVAL}\n[mcp_servers.fixture]\ncommand = 'false'\n"),
        format!("{CONFIG}{APPROVAL}\nenabled = false\n"),
        format!("{CONFIG}{APPROVAL}").replace("plugins = false", "plugins = true"),
        format!("{CONFIG}{APPROVAL}").replace("read-only", "danger-full-access"),
    ] {
        assert!(configuration(&changed, &hooks).is_err());
    }
}
