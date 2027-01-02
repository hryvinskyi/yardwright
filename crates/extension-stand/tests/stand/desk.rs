//! An extension, and the stand on which it is tried.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use tempfile::TempDir;
use yw_extension::Operation;
use yw_extension_host::{Barred, Finder, Host};
use yw_extension_stand::{Amiss, Stand, Stopped, cases_in};

/// How each script begins: `says` answers with a result, and `tree` and `files` are what the request names.
/// It works in its own folder, where it may keep something.
const BEGINS: &str = r#"#!/bin/sh
line=$(cat)
of() { printf '%s' "$line" | sed "s/.*\"$1\":\"\([^\"]*\)\".*/\1/"; }
tree=$(of tree) files=$(of files) commit=$(of commit)
says() { printf '{"jsonrpc":"2.0","id":"case-1","result":%s}\n' "$1"; }
passes() { says '{"outcome":"passed","covered":"all"}'; }
"#;

/// Asks each file of the work for its licence.
pub(crate) const LICENCES: &str = r#"
found=$(tr '\0' '\n' < "$files" | while read -r name; do
  grep -q SPDX "$tree/$name" || printf ',{"file":"%s","line":1,"rule":"licence","text":"No licence"}' "$name"
done)
if [ -z "$found" ]; then passes; else
  says "{\"outcome\":\"violated\",\"covered\":\"all\",\"findings\":[${found#,}]}"
fi
"#;

/// Writes a program that is run at once. Another process does it: a program that another test starts
/// meanwhile would hold a file of this one open for writing, and Linux runs no such file.
fn write_program(at: &Path, script: &str) {
    let writes = "printf %s \"$1\" > \"$2\" && chmod 755 \"$2\"";
    let written = Command::new("/bin/sh")
        .args(["-c", writes, "sh", script])
        .arg(at)
        .status();
    assert!(written.unwrap().success());
}

/// One extension, whose folder is gone with this.
pub(crate) struct Desk {
    root: TempDir,
}

impl Desk {
    /// `example.licences`, which does what the `script` says, and whose manifest says `more`.
    pub(crate) fn new(script: &str, more: &str) -> Self {
        let desk = Self {
            root: TempDir::new().unwrap(),
        };
        let program = desk.root.path().join("judge");
        write_program(&program, &format!("{BEGINS}{script}\n"));
        desk.says(&format!("program = \"judge\"\n{more}"));
        desk
    }

    /// The same as a module, which nothing here can run.
    pub(crate) fn of_module(more: &str) -> Self {
        let desk = Self::new("", "");
        desk.says(&format!("module = \"judge\"\n{more}"));
        desk
    }

    fn says(&self, more: &str) {
        let manifest = format!(
            "contract = 1\nid = \"example.licences\"\nversion = \"1\"\nprotocols = [1]\n\
             operations = [\"check\"]\n{more}"
        );
        fs::write(self.root.path().join("extension.toml"), manifest).unwrap();
    }

    /// What is amiss on the one case with these `lines`, when a person stops nothing.
    pub(crate) fn tried(&self, lines: &str) -> Vec<Amiss> {
        self.tried_until(lines, &AtomicBool::new(false)).unwrap()
    }

    pub(crate) fn tried_until(
        &self,
        lines: &str,
        stop: &AtomicBool,
    ) -> Result<Vec<Amiss>, Stopped> {
        let finder = Finder {
            host: Some(Host {
                program: "/usr/bin/false".into(),
                name: "false",
                command: "",
            }),
            own: "host.",
            built_in: Vec::new(),
        };
        let manifest = self.root.path().join("extension.toml");
        let installed = finder.find(&manifest, &[Operation::Check], &Barred::default());
        let environment = |given: &[(String, String)]| {
            let path = ("PATH".to_owned(), OsString::from("/usr/bin:/bin"));
            let given = given.iter().cloned();
            let given = given.map(|(name, value)| (name, value.into()));
            [path].into_iter().chain(given).collect()
        };
        let stand = Stand {
            installed: &installed.unwrap(),
            environment: &environment,
            context: &BTreeMap::from([("project".to_owned(), "case".to_owned())]),
            grace: Duration::from_millis(200),
            stop,
        };
        let text = format!("contract = 1\n[[cases]]\nname = \"One\"\n{lines}");
        stand.try_case(&cases_in(&text).unwrap()[0])
    }
}

/// The words for what is amiss.
pub(crate) fn names(amiss: &[Amiss]) -> Vec<&'static str> {
    amiss.iter().map(Amiss::name).collect()
}
