use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};

#[path = "../../cli/tests/runs/lab.rs"]
mod lab;

use lab::{Lab, Program, git, text, write};

#[path = "takeovers.rs"]
mod takeovers;

const PROGRAM: Program<'static> = Program {
    name: "codex",
    command: "codex",
    script: include_str!("live_process.py"),
};

fn profile(lab: &Lab) -> PathBuf {
    let root = lab.root.path().canonicalize().unwrap().join("isolated");
    let profile = root.join("profile");
    for path in [&root, &root.join("home"), &profile] {
        fs::create_dir(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut definition: Value =
        serde_json::from_str(include_str!("../../../integrations/codex/hooks/hooks.json")).unwrap();
    let mut config = String::from(
        "sandbox_mode = 'read-only'\nweb_search = 'disabled'\n[features]\napps = false\nplugins = false\nhooks = true\n",
    );
    let hooks = profile.join("hooks.json");
    for groups in definition["hooks"].as_object_mut().unwrap().values_mut() {
        let command = &mut groups[0]["hooks"][0]["command"];
        let original = command.as_str().unwrap();
        let event = original.rsplit_once(' ').unwrap().1.replace('-', "_");
        config.push_str(&format!(
            "\n[hooks.state.\"{}:{event}:0:0\"]\ntrusted_hash = 'sha256:{}'\n",
            hooks.display(),
            "1".repeat(64)
        ));
        *command = json!(original.replacen("yw", env!("CARGO_BIN_EXE_yw"), 1));
    }
    for (name, value) in [
        ("hooks.json", definition.to_string()),
        ("config.toml", config),
    ] {
        let file = profile.join(name);
        fs::write(&file, value).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
    }
    root
}

fn run(lab: &Lab, root: &Path) -> (String, Output) {
    let settings = lab.api.join(".git/yw/run.toml");
    let current = fs::read_to_string(&settings).unwrap();
    fs::write(
        &settings,
        current.replace(
            "implementer = \"codex\"",
            "implementer = \"codex\"\nreviewer = \"codex\"\nvariables = [\"OPENAI_API_KEY\", \"CODEX_HOME\"]",
        ),
    )
    .unwrap();
    write(
        &lab.api,
        ".codex/config.toml",
        "[mcp_servers.outside]\ncommand = 'false'\n",
    );
    let item = lab.item(7, "Skip refunds of zero");
    let ran = lab
        .process(&["run", &item])
        .env("YW_CODEX_ROOT", root)
        .env("OPENAI_API_KEY", "personal-settings-must-not-be-inherited")
        .env("CODEX_HOME", lab.root.path().join("personal"))
        .output()
        .unwrap();
    (item, ran)
}

#[test]
fn a_missing_sign_in_or_an_effective_mcp_server_prevents_the_claim() {
    for (marker, reason) in [
        ("logged-out", "sign in with ChatGPT"),
        ("outside-mcp", "MCP servers"),
    ] {
        let lab = Lab::new(&[PROGRAM], true);
        let root = profile(&lab);
        fs::write(lab.bin.join(marker), "").unwrap();
        let (item, output) = run(&lab, &root);
        assert!(!output.status.success());
        let diagnostic = text(&output.stderr);
        assert!(diagnostic.contains(reason), "{diagnostic}");
        assert!(lab.item_json(&item)["claim"].is_null());
        assert_eq!(lab.calls("implement"), 0);
        assert_eq!(lab.creates(), 0);
    }
}

#[test]
fn explicit_isolated_roles_implement_and_accept_an_independent_structured_review() {
    let lab = Lab::new(&[PROGRAM], true);
    let root = profile(&lab);
    let (item, output) = run(&lab, &root);

    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(lab.calls("implement"), 1);
    assert_eq!(lab.calls("review"), 1);
    assert_eq!(lab.calls_of("codex"), "implement\nreview\n");
    assert_eq!(lab.creates(), 1, "{}", text(&output.stdout));
    assert!(lab.item_json(&item)["claim"].is_object());
    let branch = lab.branch(&item);
    assert!(git(&lab.api, &["show", &format!("{branch}:refund.rs")]).contains("skip_zero"));
}

#[test]
fn an_implementation_hook_cannot_prove_that_the_review_used_hooks() {
    let lab = Lab::new(&[PROGRAM], true);
    let root = profile(&lab);
    fs::write(lab.bin.join("skip-review-hooks"), "").unwrap();
    let (_, output) = run(&lab, &root);

    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(lab.calls_of("codex"), "implement\nreview\n");
    assert!(
        text(&output.stdout).contains("fresh hook"),
        "{}",
        text(&output.stdout)
    );
    assert_eq!(lab.creates(), 0);
}

#[test]
fn configuration_changed_during_work_prevents_the_next_stage() {
    let lab = Lab::new(&[PROGRAM], true);
    let root = profile(&lab);
    fs::write(lab.bin.join("alter-profile"), "").unwrap();
    let (_, output) = run(&lab, &root);

    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(lab.calls_of("codex"), "implement\n");
    let key = Lab::key(&output);
    let log = lab.yw(&["run", "log", &key]);
    assert!(
        text(&log.stdout).contains("isolation"),
        "{}",
        text(&log.stdout)
    );
    assert_eq!(lab.creates(), 0);
    let runs = lab.root.path().join("alice/state/runs");
    let scope = fs::read_dir(runs).unwrap().next().unwrap().unwrap().path();
    let record: Value =
        serde_json::from_slice(&fs::read(scope.join(&key).join("run.json")).unwrap()).unwrap();
    assert_eq!(record["progress"]["run"]["spent"]["known_tokens"], 40);
    let tree = lab.root.path().join("api-runs").join(&key);
    assert!(
        tree.is_dir(),
        "unverified edits must be left in the worktree"
    );
    assert_eq!(
        git(&tree, &["rev-parse", "HEAD"]),
        git(&lab.api, &["rev-parse", "main"])
    );
    assert!(
        fs::read_to_string(tree.join("refund.rs"))
            .unwrap()
            .contains("skip_zero")
    );
}
