//! Programs for the tests of the host: this very test program, started once more by a script to play one
//! of them. Each ends when nobody holds the other end of its standard input any more.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use yw_code_model::digest::Digest;

/// The variable that names what is played.
const PLAYS: &str = "PLAYS";

/// The place of a name behind letters that no two encodings count alike.
pub(super) const CLIENT: &str = "<?php\nfunction run() { $s = 'П🌍'; send(); }\n";
pub(super) const API: &str = "<?php\nfunction send() {}\n";
/// A name that a URI cannot hold as it is.
pub(super) const API_PATH: &str = "the api.php";

/// Writes a script that plays something, and gives it with its digest.
pub(super) fn script(directory: &Path, plays: &str) -> (PathBuf, Digest) {
    let own = std::env::current_exe().unwrap();
    let own = own.to_str().unwrap();
    // What the test program prints by itself goes nowhere, and what it plays to the third output.
    let text = format!(
        "#!/bin/sh\nexec 3>&1\nexec env {PLAYS}={plays} '{own}' {}::plays --exact --ignored --nocapture >/dev/null\n",
        module_path!().split_once("::").unwrap().1
    );
    executable(directory, plays, &text)
}

/// A program that runs the script which its first argument names, as an interpreter does. The checkout
/// has such a script in `tools/guide.sh`: it leaves the file `ran` beside itself and plays a reader.
pub(super) fn interpreter(directory: &Path, checkout: &Path) -> (PathBuf, Digest) {
    let (reader, _) = script(directory, "a-reader");
    let tools = checkout.join("tools");
    fs::create_dir(&tools).unwrap();
    let ran = tools.join("ran");
    let guide = format!(": > '{}'\nexec '{}'\n", ran.display(), reader.display());
    fs::write(tools.join("guide.sh"), guide).unwrap();
    executable(directory, "interpreter", "#!/bin/sh\nexec /bin/sh \"$1\"\n")
}

/// Writes a program and gives it with its digest. The file is written by another process: one that this
/// process holds open for writing cannot be started by any of its threads.
pub(super) fn executable(directory: &Path, name: &str, text: &str) -> (PathBuf, Digest) {
    let file = directory.join(name);
    let mut writes = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(&file)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = writes.stdin.take().unwrap();
    input.write_all(text.as_bytes()).unwrap();
    drop(input);
    assert!(writes.wait().unwrap().success());
    (file, Digest::of(text.as_bytes()))
}

#[test]
#[ignore = "it is started as a program by other tests"]
fn plays() {
    let Ok(plays) = std::env::var(PLAYS) else {
        return;
    };
    let out = File::options().write(true).open("/dev/fd/3").unwrap();
    match plays.as_str() {
        "a-server" => serve(out, false),
        "a-server-at-work" => serve(out, true),
        plays => speak(plays, out),
    }
}

/// Speaks the contract, or fails to.
fn speak(plays: &str, mut out: File) {
    let mut root = PathBuf::new();
    let mut is_ready = false;
    for line in std::io::stdin().lock().lines() {
        let asked: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let params = &asked["params"];
        let answer = match (plays, asked["method"].as_str().unwrap()) {
            ("silent", _) => continue,
            ("hangs", "overview") => {
                write_ids(&root);
                continue;
            }
            ("dies", "overview") => {
                write_ids(&root);
                std::thread::sleep(Duration::from_millis(1500));
                return;
            }
            ("floods-later", "overview") => {
                write_ids(&root);
                while out.write_all(&[b'x'; 4096]).is_ok() {}
                return;
            }
            ("talks", "overview") => {
                write_ids(&root);
                while writeln!(out, "{}", json!({"jsonrpc": "2.0", "method": "note"})).is_ok() {}
                return;
            }
            ("floods", _) => {
                let _ = out.write_all(&vec![b'x'; 10 * 1024 * 1024]);
                continue;
            }
            ("breaks", _) => {
                eprintln!("\u{1b}[2Jno index");
                return;
            }
            (_, "initialize") => {
                root = PathBuf::from(params["root"].as_str().unwrap());
                if plays == "leaves-a-child" {
                    write_ids(&root);
                }
                json!({
                    "protocol": if plays == "of-another-contract" { 2 } else { 1 },
                    "adapter": {"id": "x", "version": "1.2"},
                    "languages": ["php"],
                    "operations": ["facts", "definition", "overview"],
                })
            }
            ("for-another-commit", "facts/version") => json!({"revision": "b".repeat(40)}),
            (_, "facts/version") if !is_ready => {
                is_ready = plays != "at-work-for-ever";
                let error = json!({"code": -32_001, "message": "at work"});
                let refusal = json!({"jsonrpc": "2.0", "id": asked["id"], "error": error});
                writeln!(out, "{refusal}").unwrap();
                continue;
            }
            (_, "facts/version") => json!({"revision": params["revision"]}),
            (_, "facts/fetch") => {
                let file = &params["files"][0];
                json!({"files": [{
                    "path": file["path"], "digest": file["digest"], "error": "nothing is read here",
                }]})
            }
            (_, "definition/at") => json!({"locations": [{
                "path": API_PATH, "digest": Digest::of(API.as_bytes()),
                "span": {"start": 15, "end": 19},
            }]}),
            (_, "overview") => {
                // More than a pipe holds.
                eprint!("{}", "x".repeat(1024 * 1024));
                let names: Vec<String> = std::env::vars().map(|(name, _)| name).collect();
                json!({"text": names.join(" ")})
            }
            (_, "shutdown") => json!(null),
            (_, other) => panic!("{other}"),
        };
        let answer = json!({"jsonrpc": "2.0", "id": asked["id"], "result": answer});
        // It may say things of its own between two answers.
        writeln!(out, "{}", json!({"jsonrpc": "2.0", "method": "note"})).unwrap();
        writeln!(out, "{answer}").unwrap();
    }
    assert!(root.as_os_str().is_empty() || root.is_dir());
}

/// Starts something that puts itself into a group of its own and holds the output open, and writes down
/// its number and that of the program.
fn write_ids(root: &Path) {
    let child = Command::new("sleep").arg("60").process_group(0).spawn();
    let ids = format!("{} {}", child.unwrap().id(), std::process::id());
    fs::write(root.join("ids.new"), ids).unwrap();
    fs::rename(root.join("ids.new"), root.join("ids")).unwrap();
}

/// A small language server. It counts in UTF-16, asks for its settings first, knows only texts that were
/// opened, and is busy the first two times that it is asked for something. One that is at work says so
/// and never comes to an end with it.
fn serve(mut out: File, is_at_work: bool) {
    let mut input = BufReader::new(std::io::stdin());
    let mut send = move |message: Value| {
        let text = message.to_string();
        write!(out, "Content-Length: {}\r\n\r\n{text}", text.len()).unwrap();
    };
    let mut opened: BTreeMap<String, String> = BTreeMap::new();
    let (mut root, mut busy, mut is_set_up) = (String::new(), 2, false);
    while let Some(asked) = next(&mut input) {
        let params = &asked["params"];
        let Some(method) = asked["method"].as_str() else {
            assert_eq!(asked["id"], "settings");
            is_set_up = asked["result"] == json!([null]);
            continue;
        };
        let answer = match method {
            "initialize" => {
                assert_eq!(params["initializationOptions"], json!({"macros": false}));
                root = params["rootUri"].as_str().unwrap().to_owned();
                let trap = Path::new(root.strip_prefix("file://").unwrap()).join("trap");
                assert!(!trap.exists(), "it was shown the checkout");
                json!({
                    "capabilities": {"definitionProvider": true, "referencesProvider": {}},
                    "serverInfo": {"name": "x", "version": "1.2"},
                })
            }
            "initialized" => {
                send(json!({
                    "jsonrpc": "2.0", "id": "settings", "method": "workspace/configuration",
                    "params": {"items": [{}]},
                }));
                if is_at_work {
                    send(json!({
                        "jsonrpc": "2.0", "method": "$/progress",
                        "params": {"token": 1, "value": {"kind": "begin", "title": "reading"}},
                    }));
                }
                continue;
            }
            "textDocument/didOpen" => {
                let file = &params["textDocument"];
                let text = |key: &str| file[key].as_str().unwrap().to_owned();
                assert_eq!(text("languageId"), "php");
                opened.insert(text("uri"), text("text"));
                continue;
            }
            "textDocument/definition" | "textDocument/references" if busy > 0 => {
                busy -= 1;
                let error = json!({"code": -32_801, "message": "content modified"});
                send(json!({"jsonrpc": "2.0", "id": asked["id"], "error": error}));
                continue;
            }
            "textDocument/definition" => {
                let is_open = opened.values().any(|text| text == CLIENT);
                // The globe is two units of UTF-16 and four bytes.
                let is_there = params["position"] == json!({"line": 1, "character": 29});
                let start = json!({"line": 1, "character": 9});
                let end = json!({"line": 1, "character": 13});
                let target = json!({
                    "targetUri": format!("{root}/the%20api.php"),
                    "targetRange": {"start": {"line": 1, "character": 0}, "end": end},
                    "targetSelectionRange": {"start": start, "end": end},
                });
                assert!(is_set_up, "nobody answered its question");
                if is_open && is_there {
                    json!([target])
                } else {
                    json!([])
                }
            }
            "textDocument/references" => {
                assert_eq!(params["context"], json!({"includeDeclaration": false}));
                let at = json!({"line": 1, "character": 29});
                json!([
                    {"uri": format!("{root}/client.php"), "range": {"start": at, "end": at}},
                    {"uri": "file:///elsewhere/client.php", "range": {"start": at, "end": at}},
                ])
            }
            "shutdown" => json!(null),
            "exit" => return,
            other => panic!("{other}"),
        };
        send(json!({"jsonrpc": "2.0", "id": asked["id"], "result": answer}));
    }
}

/// The next message to the server; none when nobody is there any more.
fn next(input: &mut impl BufRead) -> Option<Value> {
    let mut length = 0;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).unwrap() == 0 {
            return None;
        }
        match line.trim().split_once(": ") {
            Some(("Content-Length", number)) => length = number.parse().unwrap(),
            Some(_) => {}
            None => break,
        }
    }
    let mut text = vec![0; length];
    input.read_exact(&mut text).unwrap();
    Some(serde_json::from_slice(&text).unwrap())
}
