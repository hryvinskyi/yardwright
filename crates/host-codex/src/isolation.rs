//! Verifying an explicitly provisioned profile before accepting unattended orders.

mod probe;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use nix::unistd::geteuid;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use yw_run::{AgentIsolation, AgentIsolationError};

use crate::Codex;
use crate::event::{EVENTS, HookEvent, Moment};

const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
const UNVERIFIED: AgentIsolationError =
    AgentIsolationError("the isolated host root, files and executable must be private and trusted");
const CONFIGURATION: AgentIsolationError = AgentIsolationError(
    "the isolated config.toml contains an unsupported setting or hook approval",
);
const HOOKS: AgentIsolationError = AgentIsolationError(
    "the isolated hooks.json must contain exactly the installed yw hook commands",
);

type Lookup<'a> = &'a dyn Fn(&str) -> Option<OsString>;

pub(super) fn verified(
    directory: &Path,
    lookup: Lookup<'_>,
    timeout: Duration,
) -> Result<AgentIsolation, AgentIsolationError> {
    let root =
        lookup(Codex::ISOLATED_ROOT).ok_or(AgentIsolationError(Codex::UNATTENDED_BLOCKER))?;
    let path = lookup("PATH").ok_or(UNVERIFIED)?;
    let candidate = std::env::split_paths(&path)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join("codex"))
        .find(|candidate| candidate.is_file())
        .ok_or(UNVERIFIED)?;
    let root = PathBuf::from(root);
    let directory = directory.canonicalize().map_err(|_| UNVERIFIED)?;
    let snapshot = Snapshot::read(&root, &directory, &candidate)?;
    let environment = snapshot.environment(&directory, lookup)?;
    probe::verify(&snapshot, &directory, &environment, timeout)?;

    // The configuration is checked again after the probes and after the agent exits.
    let program = snapshot.program.clone();
    let identity = snapshot.identity();
    let unchanged = Box::new(move || {
        let current = Snapshot::read(&root, &directory, &candidate)?;
        if current == snapshot {
            Ok(())
        } else {
            Err(AgentIsolationError(
                "the isolated profile changed during the invocation",
            ))
        }
    });
    unchanged()?;
    // The probes do not need the run key. The launcher gives it only to the actual invocation.
    Ok(AgentIsolation {
        program,
        identity,
        environment,
        unchanged,
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    home: PathBuf,
    profile: PathBuf,
    program: PathBuf,
    binary: FileIdentity,
    hook_binary: FileIdentity,
    config: String,
    hooks: String,
    expected: BTreeMap<String, HookApproval>,
}

#[derive(Debug, PartialEq, Eq)]
struct HookApproval {
    command: String,
    hash: String,
}

impl Snapshot {
    fn identity(&self) -> String {
        let executables = format!("{:?}", (&self.program, &self.binary, &self.hook_binary));
        profile_identity(
            &self.profile,
            &[
                self.config.as_bytes(),
                self.hooks.as_bytes(),
                executables.as_bytes(),
            ],
        )
    }

    fn read(root: &Path, directory: &Path, candidate: &Path) -> Result<Self, AgentIsolationError> {
        let root = private_directory(root)?;
        let home = private_directory(&root.join("home"))?;
        let profile = private_directory(&root.join("profile"))?;
        if root.starts_with(directory) || directory.starts_with(&root) {
            return Err(UNVERIFIED);
        }
        deny_local_layers(&home, &profile)?;
        let (program, binary) = executable(candidate, directory, &root)?;
        let config = private_text(&profile.join("config.toml"))?;
        let hook_file = profile.join("hooks.json");
        let hooks = private_text(&hook_file)?;
        let (commands, hook_binary) = hook_commands(&hooks, &hook_file, directory, &root)?;
        let keys = commands.keys().cloned().collect();
        let mut approvals = configuration(&config, &keys)?;
        let expected = commands
            .into_iter()
            .map(|(key, command)| {
                let hash = approvals.remove(&key).ok_or(CONFIGURATION)?;
                Ok((key, HookApproval { command, hash }))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            home,
            profile,
            program,
            binary,
            hook_binary,
            config,
            hooks,
            expected,
        })
    }

    fn environment(
        &self,
        directory: &Path,
        lookup: Lookup<'_>,
    ) -> Result<Vec<(String, OsString)>, AgentIsolationError> {
        let mut environment = vec![
            ("HOME".to_owned(), self.home.as_os_str().to_owned()),
            ("CODEX_HOME".to_owned(), self.profile.as_os_str().to_owned()),
            ("PATH".to_owned(), SYSTEM_PATH.into()),
        ];
        for name in ["USER", "LOGNAME", "YW_CONFIG_DIR", "YW_STATE_DIR"] {
            if let Some(value) = lookup(name) {
                environment.push((name.to_owned(), value));
            }
        }
        for name in ["YW_CONFIG_DIR", "YW_STATE_DIR"] {
            let path = lookup(name).map(PathBuf::from).ok_or(AgentIsolationError(
                "the yw hooks need absolute YW_CONFIG_DIR and YW_STATE_DIR paths",
            ))?;
            if !path.is_absolute()
                || path.components().any(|part| part == Component::ParentDir)
                || path
                    .ancestors()
                    .find_map(|ancestor| ancestor.canonicalize().ok())
                    .is_none_or(|ancestor| ancestor.starts_with(directory))
            {
                return Err(UNVERIFIED);
            }
        }
        Ok(environment)
    }
}

pub(super) fn profile_identity(profile: &Path, parts: &[&[u8]]) -> String {
    let mut digest = Sha256::new();
    for part in std::iter::once(profile.as_os_str().as_encoded_bytes()).chain(parts.iter().copied())
    {
        digest.update((part.len() as u64).to_be_bytes());
        digest.update(part);
    }
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn private_directory(path: &Path) -> Result<PathBuf, AgentIsolationError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| UNVERIFIED)?;
    let canonical = path.canonicalize().map_err(|_| UNVERIFIED)?;
    if path == canonical && metadata.is_dir() && private(&metadata) && protected_parents(path) {
        Ok(canonical)
    } else {
        Err(UNVERIFIED)
    }
}

fn private(metadata: &Metadata) -> bool {
    metadata.uid() == geteuid().as_raw() && metadata.mode() & 0o077 == 0
}

fn private_text(path: &Path) -> Result<String, AgentIsolationError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| UNVERIFIED)?;
    if !metadata.is_file() || !private(&metadata) || metadata.len() > 64 * 1024 {
        return Err(UNVERIFIED);
    }
    fs::read_to_string(path).map_err(|_| UNVERIFIED)
}

fn protected_parents(path: &Path) -> bool {
    path.ancestors().skip(1).all(|parent| {
        fs::metadata(parent).is_ok_and(|metadata| {
            metadata.is_dir()
                && (metadata.uid() == 0 || metadata.uid() == geteuid().as_raw())
                && (metadata.mode() & 0o022 == 0 || metadata.mode() & 0o1000 != 0)
        })
    })
}

fn deny_local_layers(home: &Path, profile: &Path) -> Result<(), AgentIsolationError> {
    let disallowed = [
        home.join(".codex"),
        home.join(".agents"),
        home.join(".config"),
        home.join(".zshenv"),
        home.join(".zprofile"),
        home.join(".zshrc"),
        home.join(".profile"),
        home.join(".bash_profile"),
        home.join(".bashrc"),
        profile.join("AGENTS.md"),
        profile.join("AGENTS.override.md"),
        profile.join("agents"),
        profile.join("rules"),
        profile.join("plugins"),
    ];
    if disallowed.iter().any(|path| !matches!(fs::symlink_metadata(path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)) {
        return Err(CONFIGURATION);
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
struct FileIdentity {
    device: u64,
    inode: u64,
    length: u64,
    modified: (i64, i64),
}

fn executable(
    path: &Path,
    directory: &Path,
    root: &Path,
) -> Result<(PathBuf, FileIdentity), AgentIsolationError> {
    let canonical = path.canonicalize().map_err(|_| UNVERIFIED)?;
    let file = fs::metadata(&canonical).map_err(|_| UNVERIFIED)?;
    if !path.is_absolute()
        || canonical.starts_with(directory)
        || canonical.starts_with(root)
        || !protected_parents(&canonical)
        || !file.is_file()
        || !matches!(file.uid(), 0) && file.uid() != geteuid().as_raw()
        || file.mode() & 0o022 != 0
        || file.mode() & 0o111 == 0
    {
        return Err(UNVERIFIED);
    }
    let identity = FileIdentity {
        device: file.dev(),
        inode: file.ino(),
        length: file.len(),
        modified: (file.mtime(), file.mtime_nsec()),
    };
    Ok((canonical, identity))
}

fn hook_commands(
    raw: &str,
    hook_file: &Path,
    directory: &Path,
    root: &Path,
) -> Result<(BTreeMap<String, String>, FileIdentity), AgentIsolationError> {
    let mut definition: BTreeMap<String, Value> = serde_json::from_str(raw).map_err(|_| HOOKS)?;
    if definition
        .remove("description")
        .is_some_and(|description| !description.is_string())
    {
        return Err(HOOKS);
    }
    let handlers = definition.remove("hooks").ok_or(HOOKS)?;
    if !definition.is_empty()
        || handlers.as_object().map(serde_json::Map::len) != Some(EVENTS.len())
    {
        return Err(HOOKS);
    }
    let anchor = &EVENTS[0];
    let command = handlers[anchor.name][0]["hooks"][0]["command"]
        .as_str()
        .ok_or(HOOKS)?;
    let binary = command
        .strip_suffix(" hook codex session-start")
        .ok_or(HOOKS)?;
    if !binary
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
        || Path::new(binary).file_name() != Some(OsStr::new("yw"))
    {
        return Err(HOOKS);
    }
    let (_, identity) = executable(Path::new(binary), directory, root)?;
    let mut commands = BTreeMap::new();
    for event in EVENTS {
        let command = format!("{binary} hook codex {}", event.argument);
        if handlers[event.name] != hook_group(event, &command) {
            return Err(HOOKS);
        }
        commands.insert(
            format!(
                "{}:{}:0:0",
                hook_file.display(),
                event.argument.replace('-', "_")
            ),
            command,
        );
    }
    Ok((commands, identity))
}

fn hook_group(event: HookEvent, command: &str) -> Value {
    let timeout = if event.moment == Moment::SessionEnded {
        3
    } else {
        5
    };
    let mut group = json!({"hooks": [{"type": "command", "command": command, "timeout": timeout}]});
    if event.moment == Moment::BeforeTool {
        group["matcher"] = json!("Bash|apply_patch");
    }
    json!([group])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    sandbox_mode: String,
    web_search: String,
    features: Features,
    hooks: HookState,
    #[serde(rename = "tui")]
    _tui: Option<Tui>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Features {
    apps: bool,
    plugins: bool,
    hooks: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tui {
    #[serde(rename = "screen_reader_detection_done")]
    _screen_reader_detection_done: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HookState {
    state: BTreeMap<String, Trusted>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trusted {
    trusted_hash: String,
}

pub(super) fn configuration(
    raw: &str,
    expected: &BTreeSet<String>,
) -> Result<BTreeMap<String, String>, AgentIsolationError> {
    let config: Config = toml::from_str(raw).map_err(|_| CONFIGURATION)?;
    if config.sandbox_mode != "read-only"
        || config.web_search != "disabled"
        || config.features.apps
        || config.features.plugins
        || !config.features.hooks
        || !config.hooks.state.keys().eq(expected)
    {
        return Err(CONFIGURATION);
    }
    config
        .hooks
        .state
        .into_iter()
        .map(|(key, trust)| {
            let valid = trust
                .trusted_hash
                .strip_prefix("sha256:")
                .is_some_and(|hex| {
                    hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                });
            if valid {
                Ok((key, trust.trusted_hash))
            } else {
                Err(CONFIGURATION)
            }
        })
        .collect()
}
