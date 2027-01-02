use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use tempfile::TempDir;
use yw_extension::{CheckAnswer, CheckRequest, Protocol, Settings, Verdict};

use super::*;
use crate::call::{Call, Called, Fault};
use crate::hosted::{Hosted, HostedModule, NotTheModule, UNKNOWN_CALL};
use crate::outside::FileRefused;

const MODULE: &str = "contract = 1\nid = \"example.licences\"\nversion = \"1.4.0\"\nprotocols = [1]\n\
                      module = \"licences.wasm\"\narguments = [\"--strict\"]\n\
                      operations = [\"check\"]\nvariables = [\"REGION\"]\nlimits = { memory_mib = 64 }\n";

fn id(text: &str) -> ExtensionId {
    text.to_owned().try_into().unwrap()
}

fn version(text: &str) -> ExtensionVersion {
    text.to_owned().try_into().unwrap()
}

/// Writes a program that is run at once. Another process does it: a program that another test starts
/// meanwhile would hold a file of this one open for writing, and Linux runs no such file.
fn write_program(at: &Path, script: &str) {
    let written = Command::new("/bin/sh")
        .args([
            "-c",
            "printf %s \"$1\" > \"$2\" && chmod 755 \"$2\"",
            "sh",
            script,
        ])
        .arg(at)
        .status();
    assert!(written.unwrap().success());
}

/// A host that keeps what it is told and lets all work pass, the folder `work`, and a module in `plugged`.
struct Hosting {
    root: TempDir,
    finder: Finder,
}

impl Hosting {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        for folder in ["work", "plugged", "records", "files"] {
            fs::create_dir_all(root.path().join(folder)).unwrap();
        }
        let program = root.path().join("host");
        let records = root.path().join("records");
        let script = format!(
            "#!/bin/sh\ncd '{}'\necho \"$1\" > command\nprintf %s \"$2\" > word\n\
             echo '{{\"jsonrpc\":\"2.0\",\"id\":\"1\",\"result\":{{\"outcome\":\"passed\",\"covered\":\"all\"}}}}'\n",
            records.display()
        );
        write_program(&program, &script);
        fs::write(root.path().join("plugged/extension.toml"), MODULE).unwrap();
        fs::write(root.path().join("plugged/licences.wasm"), "a module").unwrap();
        let finder = Finder {
            host: Some(Host {
                program,
                name: "host",
                command: "run-it",
            }),
            own: "host.",
            built_in: vec![BuiltIn {
                id: id("host.headers"),
                version: version("2"),
                settings: SettingsSchema::default(),
            }],
        };
        Self { root, finder }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.path().join(path)
    }

    fn barred(&self) -> Barred {
        Barred::of([self.at("work")]).unwrap()
    }

    fn find(&self, manifest: &str) -> Result<Installed, NotInstalled> {
        let manifest = self.at(manifest);
        self.finder
            .find(&manifest, &[Operation::Check], &self.barred())
    }

    /// What the host was told by a call of this one that had 30 seconds.
    fn told(&self, installed: &Installed) -> Hosted {
        let called = self.call(installed);
        assert!(
            matches!(
                &called,
                Called::Answered(CheckAnswer {
                    verdict: Verdict::Passed { .. }
                })
            ),
            "{called:?}"
        );
        let command = fs::read_to_string(self.at("records/command")).unwrap();
        assert_eq!(command, "run-it\n");
        Hosted::parse(&fs::read_to_string(self.at("records/word")).unwrap()).unwrap()
    }

    fn call(&self, installed: &Installed) -> Called<CheckAnswer> {
        let [request, answer, errors] =
            ["request", "answer", "errors"].map(|name| self.at("records").join(name));
        for file in [&request, &answer, &errors] {
            File::create(file).unwrap();
        }
        let asked = CheckRequest {
            protocol: Protocol::SPOKEN[0],
            check: "licences".into(),
            tree: self.at("work").to_str().unwrap().to_owned().into(),
            commit: "0c3b287".into(),
            files: self.at("files/names").to_str().unwrap().to_owned().into(),
            settings: Cow::Owned(Settings::new()),
            seconds_left: 30,
            context: Cow::Owned(BTreeMap::new()),
        };
        let call = Call {
            environment: &[],
            barred: &self.barred(),
            request: &request,
            passes: false,
            answer: &answer,
            errors: &errors,
            time: Duration::from_secs(30),
            grace: Duration::from_millis(200),
            stop: &AtomicBool::new(false),
        };
        installed.ask("1", &asked, call)
    }

    fn built_in(&self, named: &str) -> Result<Installed, NotInstalled> {
        self.finder.built_in(&id(named), &self.barred())
    }
}

#[test]
fn a_module_is_run_by_the_host_which_is_told_all_that_the_module_may_have() {
    let hosting = Hosting::new();
    let installed = hosting.find("plugged/extension.toml").unwrap();
    let Hosted::Module(module) = hosting.told(&installed) else {
        panic!("it is a module")
    };
    let file = hosting.at("plugged/licences.wasm");
    let expected = HostedModule {
        file: file.canonicalize().unwrap(),
        sha256: module.sha256.clone(),
        arguments: vec!["--strict".to_owned()],
        reads: vec![hosting.at("work"), hosting.at("files")],
        variables: vec!["REGION".to_owned()],
        memory_mib: 64,
        now: None,
        seconds: 35,
    };
    assert_eq!(module, expected);

    assert_eq!(module.read().unwrap(), b"a module");
    fs::write(&file, "another").unwrap();
    let changed = module.read();
    assert!(matches!(changed, Err(NotTheModule::Changed)), "{changed:?}");
    assert_ne!(
        hosting.find("plugged/extension.toml").unwrap().pin(),
        installed.pin()
    );
}

#[test]
fn a_check_of_the_host_needs_no_manifest_and_no_manifest_can_take_its_place() {
    let hosting = Hosting::new();
    let told = hosting.told(&hosting.built_in("host.headers").unwrap());
    let expected = Hosted::BuiltIn {
        id: id("host.headers"),
        version: version("2"),
        seconds: 35,
    };
    assert_eq!(told, expected);

    let refused = hosting.built_in("host.nothing").unwrap_err().to_string();
    assert!(refused.ends_with("there are: host.headers"), "{refused}");
    for (named, is_refused) in [("host.other", true), ("hosts.other", false)] {
        let manifest = MODULE.replace("example.licences", named);
        fs::write(hosting.at("plugged/named.toml"), manifest).unwrap();
        let found = hosting.find("plugged/named.toml");
        let own = matches!(found, Err(NotInstalled::OwnId("host.")));
        assert_eq!(own, is_refused, "{named}: {found:?}");
    }
}

#[test]
fn a_module_that_cannot_be_run_is_told_before_it_is() {
    let hosting = Hosting::new();
    let refused = |file: &str| {
        let manifest = MODULE.replace("licences.wasm", file);
        fs::write(hosting.at("plugged/other.toml"), manifest).unwrap();
        hosting.find("plugged/other.toml").unwrap_err()
    };
    let gone = refused("gone.wasm");
    assert!(
        matches!(gone, NotInstalled::Module(FileRefused::NotThere(_))),
        "{gone}"
    );
    fs::write(hosting.at("work/licences.wasm"), "a module").unwrap();
    symlink(hosting.at("work"), hosting.at("plugged/there")).unwrap();
    let among = refused("there/licences.wasm");
    assert!(
        matches!(among, NotInstalled::Module(FileRefused::WithTheWork { .. })),
        "{among}"
    );
    symlink(
        hosting.at("plugged/licences.wasm"),
        hosting.at("plugged/a.wasm"),
    )
    .unwrap();
    let linked = refused("a.wasm");
    assert!(matches!(linked, NotInstalled::ModuleLinked), "{linked}");

    let manifest = hosting.at("plugged/extension.toml");
    let nowhere = Installed::found(&manifest, &[Operation::Check], &hosting.barred(), None);
    assert!(matches!(nowhere, Err(NotInstalled::NoHost)), "{nowhere:?}");
}

#[test]
fn a_host_that_the_work_could_change_runs_nothing() {
    let mut hosting = Hosting::new();
    let program = hosting.at("host");
    fs::copy(&program, hosting.at("work/host")).unwrap();
    symlink(hosting.at("work/host"), hosting.at("leads-inside")).unwrap();
    symlink(&program, hosting.at("work/leads-outside")).unwrap();
    symlink(
        hosting.at("work/leads-outside"),
        hosting.at("leads-through"),
    )
    .unwrap();
    symlink(&program, hosting.at("leads-past")).unwrap();
    for (name, is_taken) in [
        ("host", true),
        ("work/host", false),
        ("leads-inside", false),
        ("work/leads-outside", false),
        ("leads-through", false),
        ("leads-past", true),
    ] {
        let program = hosting.at(name);
        hosting.finder.host.as_mut().unwrap().program = program;
        for found in [
            hosting.find("plugged/extension.toml"),
            hosting.built_in("host.headers"),
        ] {
            assert_eq!(found.is_ok(), is_taken, "{name}: {found:?}");
            assert!(
                matches!(
                    found,
                    Ok(_)
                        | Err(NotInstalled::Host(
                            FileRefused::WithTheWork { .. } | FileRefused::ByWayOfTheWork { .. }
                        ))
                ),
                "{name}: {found:?}"
            );
        }
    }
}

#[test]
fn a_host_that_is_another_version_by_now_is_told_from_a_check_that_failed() {
    let hosting = Hosting::new();
    let found = hosting.built_in("host.headers").unwrap();
    for (status, is_other) in [(UNKNOWN_CALL, true), (1, false)] {
        fs::write(hosting.at("host"), format!("#!/bin/sh\nexit {status}\n")).unwrap();
        let called = hosting.call(&found);
        let Called::Failed(fault) = called else {
            panic!("{called:?}")
        };
        assert_eq!(matches!(fault, Fault::UnknownCall), is_other, "{fault}");
    }
}
