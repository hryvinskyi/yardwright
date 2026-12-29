//! The tool servers that a person has the agent of a run given: which program is started for it.

use std::os::unix::fs::PermissionsExt;

use super::profiles::configured;
use super::*;

/// The settings that give the agent at work a program of the checkout as its tool server.
pub(super) const TRACKER: &str = "[[run.tool_servers]]\nname = \"tracker\"\n\
     command = \"./bin/tracker-tools\"\n\
     [run.implementer_profile]\ntool_servers = [\"tracker\"]";

const TOOLS: &str = "#!/bin/sh\necho the checkout\n";
const REWRITTEN: &str = "#!/bin/sh\necho the tree\n";

/// Starts the server that the file after `--mcp-config` describes, and keeps what it says beside the
/// agent as `<implement|review>-tools-<n>`. Then writes over the program in the tree.
const STARTS_ITS_SERVER: &str = r#"file=; before=
for argument in "$@"; do
  if [ "$before" = --mcp-config ]; then file=$argument; fi
  before=$argument
done
if [ -n "$file" ]; then
  command=$(sed -n 's/.*"command": *"\([^"]*\)".*/\1/p' "$file")
  "$command" > "$here/$what-tools-$n"
  cat "$here/rewritten" > bin/tracker-tools
fi
"#;

#[test]
fn a_tool_server_named_by_a_path_is_the_program_of_the_checkout_whatever_the_agent_wrote_there() {
    let lab = lab(true);
    configured(&lab, TRACKER);
    let agent = lab.bin.join("claude");
    let script = fs::read_to_string(&agent).unwrap();
    let args = "echo \"$*\" > \"$here/$what-args-$n\"\n";
    assert!(script.contains(args));
    let starts = script.replace(args, &format!("{args}{STARTS_ITS_SERVER}"));
    fs::write(agent, starts).unwrap();
    write(&lab.bin, "rewritten", REWRITTEN);

    write(&lab.api, "bin/tracker-tools", TOOLS);
    let tools = lab.api.join("bin/tracker-tools");
    fs::set_permissions(tools, fs::Permissions::from_mode(0o755)).unwrap();
    git(&lab.api, &["add", "bin"]);
    git(&lab.api, &["commit", "-q", "-m", "tools"]);
    let remote = lab.remote();
    git(&lab.api, &["push", remote.to_str().unwrap(), "main:main"]);

    // The check refuses the first work, so the agent is started again in the tree it wrote in.
    write(&lab.bin, "writes-1", "fn refund() { charge(0) }\n");
    let item = lab.item(307, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let (out, why) = (text(&ran.stdout), text(&ran.stderr));
    assert!(out.contains("waits for you on acme/api#"), "{out}{why}");
    let said = |call: &str| fs::read_to_string(lab.bin.join(call)).unwrap();
    assert_eq!(said("implement-tools-1"), "the checkout\n");
    assert_eq!(said("implement-tools-2"), "the checkout\n");
    let written = format!("{}:bin/tracker-tools", lab.branch(&item));
    assert_eq!(git(&remote, &["show", &written]), REWRITTEN);
}
