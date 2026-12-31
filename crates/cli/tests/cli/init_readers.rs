//! What `yw init` reads on a real disk, and what it lets an extension read there.

use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::json;
use tempfile::TempDir;

use crate::support::{git, json, status, write};

/// Names the first 9 bytes of the list as a file that tells of a component, whose name is the first 6 bytes of
/// that file. It opens the file in the first folder that it is given, and the list `names` in the second.
const READS_PROJECT: &str = r#"(module
(import "wasi_snapshot_preview1" "fd_read" (func $read (param i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_open" (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
(memory (export "memory") 1)
(data (i32.const 100) "names")
(data (i32.const 200) "{\"jsonrpc\":\"2.0\",\"id\":\"1\",\"result\":{\"components\":[{\"kind\":\"zig\",\"file\":\"")
(data (i32.const 300) "\",\"name\":\"")
(data (i32.const 400) "\"}]}}\n")
(func $print (param $at i32) (param $long i32)
  (i32.store (i32.const 0) (local.get $at))
  (i32.store (i32.const 4) (local.get $long))
  (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8))))
(func $take (param $folder i32) (param $name i32) (param $long i32) (param $to i32) (param $most i32)
  (if (call $open (local.get $folder) (i32.const 0) (local.get $name) (local.get $long) (i32.const 0)
        (i64.const 2) (i64.const 2) (i32.const 0) (i32.const 12))
    (then (unreachable)))
  (i32.store (i32.const 0) (local.get $to))
  (i32.store (i32.const 4) (local.get $most))
  (drop (call $read (i32.load (i32.const 12)) (i32.const 0) (i32.const 1) (i32.const 8))))
(func (export "_start")
  (call $take (i32.const 4) (i32.const 100) (i32.const 5) (i32.const 500) (i32.const 9))
  (call $take (i32.const 3) (i32.const 500) (i32.const 9) (i32.const 600) (i32.const 6))
  (call $print (i32.const 200) (i32.const 72))
  (call $print (i32.const 500) (i32.const 9))
  (call $print (i32.const 300) (i32.const 10))
  (call $print (i32.const 600) (i32.const 6))
  (call $print (i32.const 400) (i32.const 6))))"#;

/// `yw init --look --json` in the `project`, as a person whose home is around it. A shell does what `first`
/// says before.
fn looks(project: &Path, first: &str, more: &[&str]) -> Command {
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", &format!("{first}\nexec \"$0\" \"$@\"")])
        .arg(env!("CARGO_BIN_EXE_yw"))
        .args(["init", "--look", "--json"])
        .args(more)
        .current_dir(project)
        .env_clear()
        .env("HOME", project.parent().unwrap())
        .env("PATH", "/usr/bin:/bin");
    command
}

#[test]
fn a_module_reads_the_list_of_the_project_and_the_files_in_it() {
    // The folder of the system can be on a disk whose files a module is not given.
    let root = TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let (project, plugged) = (
        root.path().join("home/widgets"),
        root.path().join("plugged"),
    );
    write(&project, "build.zig", "engine");
    git(&project, &["init", "--quiet"]);
    let manifest = "contract = 1\nid = \"example.zig\"\nversion = \"1.4.0\"\nprotocols = [1]\n\
                    module = \"look.wasm\"\noperations = [\"discover\"]\n";
    write(&plugged, "extension.toml", manifest);
    let module = wat::parse_str(READS_PROJECT).unwrap();
    fs::write(plugged.join("look.wasm"), module).unwrap();

    let manifest = plugged.join("extension.toml");
    let asking = ["--extension", manifest.to_str().unwrap()];
    // Its own files go to a folder of the system, which a RAM disk can be.
    let looked = looks(&project, "", &asking)
        .env("TMPDIR", root.path())
        .output()
        .unwrap();
    assert_eq!(status(&looked), 0, "{looked:?}");
    let found = json(&looked);
    let component = &found["components"][0];
    assert_eq!(component["file"], json!("build.zig"), "{found}");
    assert_eq!(component["name"], json!("engine"), "{found}");
}

#[test]
fn more_folders_than_a_process_can_have_open_are_all_looked_at() {
    let root = TempDir::new().unwrap();
    let project = root.path().join("widgets");
    for folder in 0..100 {
        write(&project, &format!("part-{folder:02}/package.json"), "{}");
    }
    let looked = looks(&project, "ulimit -n 64", &[]).output().unwrap();
    assert_eq!(status(&looked), 0, "{looked:?}");
    let found = json(&looked);
    assert_eq!(found["files"], json!(100), "{found}");
}
