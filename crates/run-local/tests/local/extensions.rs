//! Whether the programs that are plugged in can judge the work of a checkout.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use yw_run_local::{Extensions, RunFile, RunSettings};

use crate::trees::{Bench, branch, git, key};

/// What a manifest holds beside the operations, the variables and the settings.
const LICENCES: &str = "contract = 1\nid = \"example.licences\"\nversion = \"1.4.0\"\nprotocols = [1]\n\
     program = \"judge\"\n";

/// Plugs in a program that does what the `script` says, in the `folder`, and answers its manifest, which
/// says `more` of it.
pub(crate) fn plugged_in(folder: &Path, more: &str, script: &str) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    let program = folder.join("judge");
    fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let manifest = folder.join("extension.toml");
    fs::write(
        &manifest,
        format!("{LICENCES}operations = [\"check\"]\n{more}"),
    )
    .unwrap();
    manifest
}

/// Settings with the check "licences" made by the extension `id`, set to what `settings` say, and a table
/// for each manifest, whose program gets `variables`.
pub(crate) fn licences(
    id: &str,
    settings: &str,
    manifests: &[&Path],
    variables: &str,
) -> RunSettings {
    let sources = manifests.iter().map(|manifest| {
        let manifest = manifest.display();
        format!("[[run.extensions]]\nmanifest = \"{manifest}\"\nvariables = [{variables}]\n")
    });
    let sources: String = sources.collect();
    let checks = format!(
        "[[run.checks]]\nname = \"licences\"\nextension = \"{id}\"\nsettings = {{ {settings} }}\n"
    );
    RunFile::parse(&format!("{sources}{checks}"))
        .unwrap()
        .settings
}

#[test]
fn a_program_that_cannot_judge_the_work_is_refused_and_the_refusal_says_what_is_in_the_way() {
    let bench = Bench::new();
    let at = |folder: &str| bench.dir.path().join(folder);
    let asks = "variables = [\"LICENCES_TOKEN\"]\n";
    let limited = "[settings]\nlimit = { type = \"integer\" }\n";
    let usual = plugged_in(&at("plugged"), "", "");
    let second = plugged_in(&at("second"), "", "");
    let asking = plugged_in(&at("asking"), asks, "");
    let settable = plugged_in(&at("settable"), limited, "");
    let id = "example.licences";
    let by = |manifests: &[&Path], variables| licences(id, "", manifests, variables);
    let given = "\"LICENCES_TOKEN\"";
    let empty = Some("");
    for (settings, token, why) in [
        (
            licences("example.style", "", &[&usual], ""),
            None,
            "the check 'licences' names the extension 'example.style', and no manifest",
        ),
        (by(&[&usual, &second], ""), None, "two manifests"),
        (by(&[&usual, &at("none")], ""), None, "none cannot be used"),
        (
            licences(id, "limit = \"ten\"", &[&settable], ""),
            None,
            "does not take the settings of the check 'licences'",
        ),
        (by(&[&asking], ""), Some("t-1"), "name it in variables"),
        (by(&[&usual], given), Some("t-1"), "does not ask for"),
        (by(&[&asking], given), None, "has none or an empty one"),
        (by(&[&asking], given), empty, "has none or an empty one"),
    ] {
        let terminal = |name: &str| {
            let token = token.filter(|_| name == "LICENCES_TOKEN");
            token.map(OsString::from)
        };
        let refused = Extensions::find(&settings, &bench.trees, &[], &terminal).unwrap_err();
        assert!(refused.to_string().contains(why), "{refused}");
        let leaves = refused.diagnostic();
        let place = bench.dir.path().display().to_string();
        for kept in [&*place, "LICENCES_TOKEN", "limit", "licences", "style"] {
            assert!(!leaves.contains(kept), "{leaves}");
        }
    }
}

#[test]
fn a_program_among_the_work_does_not_judge_it() {
    let bench = Bench::new();
    let place = bench
        .trees
        .make(&key("r-1"), &branch(), "origin/main")
        .unwrap();
    let elsewhere = bench.dir.path().join("elsewhere");
    let path = elsewhere.to_str().unwrap();
    git(
        &bench.checkout,
        &["worktree", "add", "-q", "--detach", path],
    );
    let runs = place.tree.parent().unwrap();
    for folder in [&*bench.checkout, runs, &*elsewhere] {
        let manifest = plugged_in(&folder.join("tools"), "", "");
        let settings = licences("example.licences", "", &[&manifest], "");
        let refused = Extensions::find(&settings, &bench.trees, &[], &|_| None).unwrap_err();
        let refused = refused.to_string();
        let place = manifest.display().to_string();
        assert!(refused.contains(&place), "{refused}");
    }
}

#[test]
fn no_manifest_is_looked_at_while_no_check_names_a_program() {
    let bench = Bench::new();
    let settings = RunFile::parse(
        "[[run.extensions]]\nmanifest = \"/opt/none/extension.toml\"\n\
         [[run.checks]]\nname = \"tests\"\ncommand = \"true\"\n",
    );
    let found = Extensions::find(&settings.unwrap().settings, &bench.trees, &[], &|_| None);
    assert_eq!(found.unwrap(), Extensions::default());
}
