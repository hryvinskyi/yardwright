//! Read-only inspection using the host's supported command and app-server interfaces.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use yw_run::AgentIsolationError;

use super::Snapshot;

const MAX_REPLY: u64 = 512 * 1024;
const MAX_TIME: Duration = Duration::from_secs(8);
const PROBE: AgentIsolationError =
    AgentIsolationError("the isolated host inspection failed or did not finish in time");
const LAYERS: AgentIsolationError =
    AgentIsolationError("the host reports an unsupported effective configuration layer");
const TRUST: AgentIsolationError = AgentIsolationError(
    "the host has not confirmed exactly the required approved yw hooks; review them in /hooks in the isolated profile",
);

pub(super) fn verify(
    snapshot: &Snapshot,
    directory: &Path,
    environment: &[(String, OsString)],
    timeout: Duration,
) -> Result<(), AgentIsolationError> {
    let deadline = Instant::now() + timeout.min(MAX_TIME);
    let command = |directory: &Path, args: &[&str]| {
        let mut command = Command::new(&snapshot.program);
        command
            .args(args)
            .env_clear()
            .envs(environment.iter().cloned())
            .current_dir(directory);
        command
    };
    let (version, _) = one_shot(command(&snapshot.home, &["--version"]), deadline)?;
    if version.trim() != "codex-cli 0.179.0" {
        return Err(AgentIsolationError(
            "the installed Codex CLI version has not been verified for unattended execution",
        ));
    }
    let inspections = inspect(
        command(
            directory,
            &["app-server", "--strict-config", "--listen", "stdio://"],
        ),
        directory,
        deadline,
    )?;
    if !effective_layers(&inspections.config, snapshot)
        || inspections.requirements.get("requirements") != Some(&Value::Null)
        || inspections.home.as_str() != snapshot.profile.to_str()
    {
        return Err(LAYERS);
    }
    if !approved_hooks(&inspections.hooks, snapshot) {
        return Err(TRUST);
    }
    let (mcp, _) = one_shot(command(directory, &["mcp", "list", "--json"]), deadline)?;
    if serde_json::from_str::<Value>(&mcp).ok() != Some(json!([])) {
        return Err(AgentIsolationError(
            "the isolated host still reports MCP servers",
        ));
    }
    let (out, err) = one_shot(command(&snapshot.home, &["login", "status"]), deadline)
        .map_err(|_| AgentIsolationError("sign in with ChatGPT in the isolated Codex profile"))?;
    if ![out.trim(), err.trim()].contains(&"Logged in using ChatGPT") {
        return Err(AgentIsolationError(
            "sign in with ChatGPT in the isolated Codex profile",
        ));
    }
    Ok(())
}

fn effective_layers(reply: &Value, snapshot: &Snapshot) -> bool {
    let Some(layers) = reply["layers"].as_array() else {
        return false;
    };
    let mut matching_user = 0;
    let user_config = snapshot.profile.join("config.toml");
    for layer in layers {
        let accepted = match layer["name"]["type"].as_str() {
            Some("user") if layer["name"]["file"].as_str() == user_config.to_str() => {
                matching_user += 1;
                true
            }
            Some("system") => layer["config"]
                .as_object()
                .is_some_and(serde_json::Map::is_empty),
            Some("project") => layer["disabledReason"]
                .as_str()
                .is_some_and(|reason| !reason.is_empty()),
            _ => false,
        };
        if !accepted {
            return false;
        }
    }
    let config = &reply["config"];
    matching_user == 1
        && config["cli_auth_credentials_store"] == "file"
        && config["projects"].is_null()
        && ["mcp_servers", "plugins", "marketplaces"]
            .into_iter()
            .all(|key| {
                config[key]
                    .as_object()
                    .is_some_and(serde_json::Map::is_empty)
            })
}

fn approved_hooks(reply: &Value, snapshot: &Snapshot) -> bool {
    let Some([group]) = reply["data"].as_array().map(Vec::as_slice) else {
        return false;
    };
    let Some(hooks) = group["hooks"].as_array() else {
        return false;
    };
    let file = snapshot.profile.join("hooks.json");
    let mut seen = BTreeSet::new();
    group["warnings"] == json!([])
        && group["errors"] == json!([])
        && hooks.len() == snapshot.expected.len()
        && hooks.iter().all(|hook| {
            let Some(key) = hook["key"].as_str() else {
                return false;
            };
            snapshot.expected.get(key).is_some_and(|expected| {
                seen.insert(key)
                    && hook["source"] == "user"
                    && hook["sourcePath"].as_str() == file.to_str()
                    && hook["enabled"] == true
                    && hook["isManaged"] == false
                    && hook["command"] == expected.command
                    && hook["currentHash"] == expected.hash
                    && hook["trustStatus"] == "trusted"
            })
        })
}

struct Inspection {
    home: Value,
    config: Value,
    requirements: Value,
    hooks: Value,
}

fn inspect(
    command: Command,
    directory: &Path,
    deadline: Instant,
) -> Result<Inspection, AgentIsolationError> {
    let directory = directory.to_owned();
    let (mut child, response) = begin(command, move |mut input, output, _error| {
        let mut output = BufReader::new(output.take(MAX_REPLY));
        let initialized = request(
            &mut input,
            &mut output,
            1,
            "initialize",
            json!({
                "clientInfo": { "name": "yw", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?;
        writeln!(input, "{}", json!({"method": "initialized"}))?;
        let config = request(
            &mut input,
            &mut output,
            2,
            "config/read",
            json!({
                "includeLayers": true, "cwd": directory
            }),
        )?;
        let requirements = request(
            &mut input,
            &mut output,
            3,
            "configRequirements/read",
            Value::Null,
        )?;
        let hooks = request(
            &mut input,
            &mut output,
            4,
            "hooks/list",
            json!({"cwds": [directory]}),
        )?;
        Ok(Inspection {
            home: initialized["codexHome"].clone(),
            config,
            requirements,
            hooks,
        })
    })?;
    let result = received(&response, deadline);
    end(&mut child);
    result
}

fn request(
    input: &mut ChildStdin,
    output: &mut impl BufRead,
    id: u64,
    method: &str,
    params: Value,
) -> io::Result<Value> {
    let mut message = json!({"id": id, "method": method});
    if !params.is_null() {
        message["params"] = params;
    }
    writeln!(input, "{message}")?;
    let mut line = String::new();
    while output.read_line(&mut line)? != 0 {
        let mut response: Value = serde_json::from_str(&line)?;
        if response["id"] == id {
            return response
                .as_object_mut()
                .and_then(|object| object.remove("result"))
                .ok_or_else(|| io::Error::other(PROBE.0));
        }
        line.clear();
    }
    Err(io::Error::other(PROBE.0))
}

fn one_shot(command: Command, deadline: Instant) -> Result<(String, String), AgentIsolationError> {
    let (mut child, response) = begin(command, |input, output, error| {
        drop(input);
        let read = |mut pipe: io::Take<Box<dyn Read>>| {
            let mut text = String::new();
            pipe.read_to_string(&mut text).map(|_| text)
        };
        let output: Box<dyn Read> = Box::new(output);
        let error: Box<dyn Read> = Box::new(error);
        Ok((read(output.take(MAX_REPLY))?, read(error.take(MAX_REPLY))?))
    })?;
    let result = received(&response, deadline).and_then(|output| {
        let status = wait(&mut child, deadline)?;
        if status.success() {
            Ok(output)
        } else {
            Err(PROBE)
        }
    });
    end(&mut child);
    result
}

fn begin<T: Send + 'static>(
    mut command: Command,
    consume: impl FnOnce(ChildStdin, ChildStdout, ChildStderr) -> io::Result<T> + Send + 'static,
) -> Result<(Child, mpsc::Receiver<io::Result<T>>), AgentIsolationError> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| PROBE)?;
    let (Some(input), Some(output), Some(error)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        end(&mut child);
        return Err(PROBE);
    };
    let (answer, response) = mpsc::sync_channel(1);
    if thread::Builder::new()
        .spawn(move || {
            let _ = answer.send(consume(input, output, error));
        })
        .is_err()
    {
        end(&mut child);
        return Err(PROBE);
    }
    Ok((child, response))
}

fn received<T>(
    response: &mpsc::Receiver<io::Result<T>>,
    deadline: Instant,
) -> Result<T, AgentIsolationError> {
    response
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| PROBE)?
        .map_err(|_| PROBE)
}

fn wait(child: &mut Child, deadline: Instant) -> Result<ExitStatus, AgentIsolationError> {
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait().map_err(|_| PROBE)? {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(PROBE)
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}
