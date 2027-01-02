//! Whether the extensions of a project can judge the work of a checkout.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use yw_extension::{SettingKind, SettingRule};
use yw_extension_host::{BuiltIn, Finder, Host};
use yw_run_local::{ExtensionPin, Extensions, RunFile, RunSettings};

use crate::programs::write_program;
use crate::trees::{Bench, branch, git, key};

/// What a manifest holds beside the operations, the variables and the settings.
const LICENCES: &str = "contract = 1\nid = \"example.licences\"\nversion = \"1.4.0\"\nprotocols = [1]\n\
     program = \"judge\"\n";

/// What finds extensions where a host has the check `host.headers` of this `version`, which needs the
/// setting `allow`.
pub(crate) fn finder(version: &str) -> Finder {
    let allow = SettingRule {
        r#type: SettingKind::Texts,
        required: true,
    };
    Finder {
        host: Some(Host {
            program: "/opt/host/host".into(),
            name: "host",
            command: "run-it",
        }),
        own: "host.",
        built_in: vec![BuiltIn {
            id: "host.headers".to_owned().try_into().unwrap(),
            version: version.to_owned().try_into().unwrap(),
            settings: [("allow", allow)].into_iter().collect(),
        }],
    }
}

/// Plugs in a program that does what the `script` says, in the `folder`, and answers its manifest, which
/// says `more` of it.
pub(crate) fn plugged_in(folder: &Path, more: &str, script: &str) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    let program = folder.join("judge");
    write_program(&program, script);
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
        (
            licences("host.nothing", "", &[], ""),
            None,
            "no such check is built in; there are: host.headers",
        ),
        (
            licences("host.headers", "", &[], ""),
            None,
            "does not take the settings of the check 'licences'",
        ),
    ] {
        let terminal = |name: &str| {
            let token = token.filter(|_| name == "LICENCES_TOKEN");
            token.map(OsString::from)
        };
        let refused =
            Extensions::find(&settings, &bench.trees, &finder("1"), &[], &terminal).unwrap_err();
        assert!(refused.to_string().contains(why), "{refused}");
        let leaves = refused.diagnostic();
        let place = bench.dir.path().display().to_string();
        for kept in [&*place, "LICENCES_TOKEN", "limit", "licences", "style"] {
            assert!(!leaves.contains(kept), "{leaves}");
        }
    }
}

#[test]
fn what_is_built_in_and_lends_nothing_is_no_executor_and_the_refusal_says_that_it_does_something_else()
 {
    let bench = Bench::new();
    let text = "[[run.checks]]\nname = \"tests\"\ncommand = \"true\"\n\
                [[run.executors]]\nname = \"php\"\nextension = \"host.headers\"\n";
    let settings = RunFile::parse(text).unwrap().settings;
    let refused = Extensions::find(&settings, &bench.trees, &finder("1"), &[], &|_| None);
    let leaves = refused.unwrap_err().diagnostic().into_owned();
    assert!(
        leaves.contains("an executor") && leaves.contains("does something else"),
        "{leaves}"
    );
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
        let refused =
            Extensions::find(&settings, &bench.trees, &finder("1"), &[], &|_| None).unwrap_err();
        let refused = refused.to_string();
        let place = manifest.display().to_string();
        assert!(refused.contains(&place), "{refused}");
    }

    let mut among = finder("1");
    among.host.as_mut().unwrap().program = elsewhere.join("host");
    let settings = licences("host.headers", "allow = [\"MIT\"]", &[], "");
    let refused = Extensions::find(&settings, &bench.trees, &among, &[], &|_| None).unwrap_err();
    assert!(refused.to_string().contains(path), "{refused}");
    let leaves = refused.diagnostic();
    assert!(leaves.contains("lies where the work is done"), "{leaves}");
}

#[test]
fn no_manifest_is_looked_at_while_no_check_names_a_program() {
    let bench = Bench::new();
    let settings = RunFile::parse(
        "[[run.extensions]]\nmanifest = \"/opt/none/extension.toml\"\n\
         [[run.checks]]\nname = \"tests\"\ncommand = \"true\"\n",
    );
    let settings = settings.unwrap().settings;
    let found = Extensions::find(&settings, &bench.trees, &finder("1"), &[], &|_| None);
    assert_eq!(found.unwrap(), Extensions::default());
}

#[test]
fn a_run_goes_on_with_the_built_in_check_that_it_began_with_and_with_no_other_version_of_it() {
    let bench = Bench::new();
    let settings = licences("host.headers", "allow = [\"MIT\"]", &[], "");
    let find = |version, pins: &[ExtensionPin]| {
        Extensions::find(&settings, &bench.trees, &finder(version), pins, &|_| None)
    };
    let pins = find("1", &[]).unwrap().pins();
    assert_eq!(find("1", &pins).unwrap().pins(), pins);
    let changed = find("2", &pins).unwrap_err();
    for told in [changed.to_string(), changed.diagnostic().into_owned()] {
        assert!(told.contains("yw was updated"), "{told}");
        assert!(told.contains("not the version 1 any more"), "{told}");
    }
}
