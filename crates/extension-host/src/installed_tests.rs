use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::PathBuf;

use tempfile::TempDir;

use super::*;

/// A folder with the work, `work`, and one beside it with a program, `plugged`.
struct Machine {
    root: TempDir,
}

impl Machine {
    fn new() -> Self {
        let root = TempDir::new().unwrap();
        fs::create_dir_all(root.path().join("work/bin")).unwrap();
        fs::create_dir_all(root.path().join("plugged/bin")).unwrap();
        let machine = Self { root };
        machine.manifest("plugged/extension.toml", "bin/licences", "check", 1);
        machine.program("plugged/bin/licences", "exit 0");
        machine
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.path().join(path)
    }

    fn manifest(&self, at: &str, program: &str, operation: &str, protocol: u32) {
        let text = format!(
            "contract = 1\nid = \"example.licences\"\nversion = \"1.4.0\"\n\
             protocols = [{protocol}]\nprogram = \"{program}\"\noperations = [\"{operation}\"]\n"
        );
        fs::write(self.at(at), text).unwrap();
    }

    fn program(&self, at: &str, does: &str) {
        fs::write(self.at(at), format!("#!/bin/sh\n{does}\n")).unwrap();
        fs::set_permissions(self.at(at), fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn find(&self, manifest: &str) -> Result<Installed, NotInstalled> {
        self.find_for(manifest, &[Operation::Check])
    }

    fn find_for(
        &self,
        manifest: &str,
        operations: &[Operation],
    ) -> Result<Installed, NotInstalled> {
        let barred = Barred::of([self.at("work"), self.at("not-made-yet")]).unwrap();
        Installed::found(&self.at(manifest), operations, &barred, None)
    }
}

/// The digests of the manifest and of the program.
fn made_of(pin: &Pin) -> (String, String) {
    let MadeOf::Program { manifest, program } = pin.made_of.clone() else {
        panic!("{pin:?}")
    };
    (manifest, program)
}

#[test]
fn a_program_is_the_same_until_its_file_or_its_manifest_changes() {
    let machine = Machine::new();
    let pin = || machine.find("plugged/extension.toml").unwrap().pin();
    let first = pin();
    assert_eq!(
        (first.id.as_str(), first.version.as_str()),
        ("example.licences", "1.4.0")
    );
    assert_eq!(first.protocol, 1);
    assert_eq!(pin(), first);

    machine.program("plugged/bin/licences", "exit 1");
    let other_program = pin();
    let (one, other) = (made_of(&first), made_of(&other_program));
    assert_ne!(other.1, one.1);
    assert_eq!(other.0, one.0);

    machine.manifest("plugged/extension.toml", "./bin/licences", "check", 1);
    assert!(machine.find("plugged/extension.toml").is_err());
    let text = fs::read_to_string(machine.at("plugged/extension.toml")).unwrap();
    let text = text.replace("./bin", "bin") + "arguments = [\"--strict\"]\n";
    fs::write(machine.at("plugged/extension.toml"), text).unwrap();
    assert_ne!(made_of(&pin()).0, one.0);
}

#[test]
fn a_program_that_the_work_could_change_is_refused_whatever_path_leads_to_it() {
    let machine = Machine::new();
    machine.manifest("work/extension.toml", "bin/licences", "check", 1);
    machine.program("work/bin/licences", "exit 0");
    symlink(
        machine.at("work/extension.toml"),
        machine.at("plugged/linked.toml"),
    )
    .unwrap();
    symlink(machine.at("work"), machine.at("plugged/there")).unwrap();
    symlink(
        machine.at("work/bin/licences"),
        machine.at("plugged/bin/linked"),
    )
    .unwrap();
    machine.manifest("plugged/by-link.toml", "bin/linked", "check", 1);
    machine.manifest("plugged/by-folder.toml", "there/bin/licences", "check", 1);

    for manifest in [
        "work/extension.toml",
        "plugged/linked.toml",
        "plugged/there/extension.toml",
        "plugged/../work/extension.toml",
    ] {
        let refused = machine.find(manifest).map(|found| found.pin());
        assert!(
            matches!(
                &refused,
                Err(NotInstalled::Manifest(FileRefused::WithTheWork { .. }))
            ),
            "{manifest}: {refused:?}"
        );
    }
    for manifest in ["plugged/by-link.toml", "plugged/by-folder.toml"] {
        let refused = machine.find(manifest).map(|found| found.pin());
        assert!(
            matches!(
                &refused,
                Err(NotInstalled::Program(FileRefused::WithTheWork { .. }))
            ),
            "{manifest}: {refused:?}"
        );
    }

    let leads_on = |to: &str, from: &str| symlink(machine.at(to), machine.at(from)).unwrap();
    fs::create_dir_all(machine.at("outside/bin")).unwrap();
    machine.manifest("outside/extension.toml", "bin/licences", "check", 1);
    machine.program("outside/bin/licences", "exit 0");
    leads_on("outside", "work/out");
    leads_on("work/out", "plugged/through");
    leads_on("outside", "plugged/past");
    machine.manifest("plugged/through.toml", "through/bin/licences", "check", 1);
    let refused = machine.find("plugged/through/extension.toml");
    let refused = refused.map(|found| found.pin());
    assert!(
        matches!(
            &refused,
            Err(NotInstalled::Manifest(FileRefused::ByWayOfTheWork { .. }))
        ),
        "{refused:?}"
    );
    let refused = machine
        .find("plugged/through.toml")
        .map(|found| found.pin());
    assert!(
        matches!(
            &refused,
            Err(NotInstalled::Program(FileRefused::ByWayOfTheWork { .. }))
        ),
        "{refused:?}"
    );
    machine.find("plugged/past/extension.toml").unwrap();
}

#[test]
fn a_program_that_could_not_be_called_is_told_before_it_is() {
    let machine = Machine::new();
    let barred = Barred::default();
    let beside = Installed::found(
        Path::new("extension.toml"),
        &[Operation::Check],
        &barred,
        None,
    );
    assert!(
        matches!(beside, Err(NotInstalled::NotAFullPath)),
        "{beside:?}"
    );

    let refused = |manifest: &str| machine.find(manifest).unwrap_err();
    let missing = refused("plugged/none.toml");
    assert!(
        matches!(missing, NotInstalled::Manifest(FileRefused::NotThere(_))),
        "{missing}"
    );
    let folder = refused("plugged");
    assert!(
        matches!(folder, NotInstalled::Manifest(FileRefused::NotAFile(_))),
        "{folder}"
    );
    fs::write(machine.at("plugged/long.toml"), "#".repeat(64 * 1024 + 1)).unwrap();
    assert!(matches!(
        refused("plugged/long.toml"),
        NotInstalled::TooLong
    ));
    fs::write(machine.at("plugged/bytes.toml"), b"\xff").unwrap();
    assert!(matches!(
        refused("plugged/bytes.toml"),
        NotInstalled::NotText
    ));

    machine.manifest("plugged/other.toml", "bin/licences", "report", 1);
    assert!(matches!(
        refused("plugged/other.toml"),
        NotInstalled::DoesNot(Operation::Check)
    ));
    machine.manifest("plugged/later.toml", "bin/licences", "check", 7);
    let later = refused("plugged/later.toml");
    assert_eq!(
        later.to_string(),
        "it understands the protocols 7, and only 1 is spoken here"
    );

    symlink(
        machine.at("plugged/bin/licences"),
        machine.at("plugged/bin/other-name"),
    )
    .unwrap();
    machine.manifest("plugged/named.toml", "bin/other-name", "check", 1);
    assert!(matches!(
        refused("plugged/named.toml"),
        NotInstalled::Linked
    ));
    machine.manifest("plugged/gone.toml", "bin/gone", "check", 1);
    let gone = refused("plugged/gone.toml");
    assert!(
        matches!(gone, NotInstalled::Program(FileRefused::NotThere(_))),
        "{gone}"
    );
    fs::write(machine.at("plugged/bin/text"), "exit 0").unwrap();
    machine.manifest("plugged/text.toml", "bin/text", "check", 1);
    let text = refused("plugged/text.toml");
    assert!(
        matches!(text, NotInstalled::Program(FileRefused::NotExecutable(_))),
        "{text}"
    );
}

#[test]
fn a_program_that_lacks_one_of_the_operations_it_is_wanted_for_is_told_with_the_first_it_lacks() {
    let machine = Machine::new();
    for (does, lacks) in [("check", "publish"), ("publish", "published")] {
        machine.manifest("plugged/extension.toml", "bin/licences", does, 1);
        let wanted = [Operation::Publish, Operation::Published];
        let refused = machine.find_for("plugged/extension.toml", &wanted);
        let refused = refused.map(|found| found.pin()).unwrap_err();
        assert!(
            matches!(&refused, NotInstalled::DoesNot(operation) if operation.name() == lacks),
            "{does}: {refused:?}"
        );
        assert!(refused.to_string().contains(&format!("'{lacks}'")));
    }
}
