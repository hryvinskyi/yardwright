//! A program that publishes candidates, in a folder that also keeps what it was asked and what it did.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::programs::write_program;

/// What the program begins with. It writes down each call, and what it did for which key.
const ASKED: &str = r#"request=$(cat)
of() { printf %s "$request" | sed "s/.*\"$1\":\"\([^\"]*\)\".*/\1/"; }
answer() { printf '{"jsonrpc":"2.0","id":"%s","result":%s}\n' "$(of id)" "$1"; }
cd "$(dirname "$0")" || exit 9
until_there() { tries=0; until [ -e "$1" ] || [ $tries -gt 600 ]; do tries=$((tries+1)); sleep 0.05; done; }
does() { of key >> deploys; echo >> deploys; }
is_done() { [ -e deploys ] && grep -q "$(of key)" deploys; }
is_live() { answer "{\"outcome\":\"live\",\"version\":\"1.4.2\",\"commit\":\"$(of commit)\"}"; }
taken() { answer '{"outcome":"taken","reference":"deploys/41"}'; }
absent() { answer '{"outcome":"absent"}'; }
of method >> calls; echo >> calls
"#;

/// Such a program and its folder.
pub struct Publisher {
    folder: PathBuf,
}

impl Publisher {
    /// All that a program that publishes has to be able to do, as its manifest lists it.
    pub const BOTH: &str = "\"publish\", \"published\"";

    /// The one in `folder`, where nothing is put yet.
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
        }
    }

    /// Puts a program there that can do the `operations`, as a manifest lists them, and fails at each.
    /// Answers its manifest.
    ///
    /// # Errors
    ///
    /// When a file cannot be written.
    pub fn install(&self, operations: &str) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.folder)?;
        write_program(&self.program(), "exit 1")?;
        let manifest = self.beside("extension.toml");
        let known = format!(
            "contract = 1\nid = \"example.deploy\"\nversion = \"2.1.0\"\nprotocols = [1]\n\
             program = \"deploy\"\noperations = [{operations}]\n"
        );
        fs::write(&manifest, known)?;
        Ok(manifest)
    }

    /// Has the program do what the `script` says. For that a shell knows `of <key>`, a text of the request;
    /// `does` and `is_done`, that something is done for the key of the publication; `until_there <file>`; and
    /// the answers `taken`, `absent`, `is_live` and `answer <result>`.
    ///
    /// # Errors
    ///
    /// When the program cannot be written.
    pub fn does(&self, script: &str) -> io::Result<()> {
        write_program(&self.program(), &format!("{ASKED}{script}"))
    }

    fn program(&self) -> PathBuf {
        self.beside("deploy")
    }

    /// The file `name` beside the program.
    pub fn beside(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// Lets the program go on, or do something else, that looks for the file `name`.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn put(&self, name: &str) -> io::Result<()> {
        fs::write(self.beside(name), "")
    }

    /// How many times the program was asked to do `method`.
    pub fn calls(&self, method: &str) -> usize {
        let calls = fs::read_to_string(self.beside("calls")).unwrap_or_default();
        calls.lines().filter(|line| *line == method).count()
    }

    /// For which keys the program did something, once for each time.
    pub fn deploys(&self) -> Vec<String> {
        let deploys = fs::read_to_string(self.beside("deploys")).unwrap_or_default();
        let keys = deploys.lines().filter(|line| !line.is_empty());
        keys.map(str::to_owned).collect()
    }
}
