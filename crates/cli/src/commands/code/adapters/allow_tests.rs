use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use tempfile::TempDir;
use yw_code_model::adapter::Operation;

use super::super::plays::{executable, interpreter, script};
use super::super::settings::{Entry, parse};
use super::{Place, allow};
use crate::cli::AllowAdapter;
use crate::commands::secret_input::TokenInput;
use crate::failure::Failure;

/// Somebody at a terminal, or nobody.
struct Person<'a> {
    says: Option<&'static str>,
    /// What happens on the machine while they are asked.
    meanwhile: &'a dyn Fn(),
}

impl TokenInput for Person<'_> {
    fn is_terminal(&self) -> bool {
        self.says.is_some()
    }

    fn hidden_line(&mut self, _prompt: &str) -> io::Result<String> {
        panic!("nothing is secret here")
    }

    fn visible_line(&mut self, _prompt: &str) -> io::Result<String> {
        (self.meanwhile)();
        Ok(format!("{}\n", self.says.unwrap_or_default()))
    }

    fn everything(&mut self) -> io::Result<String> {
        panic!("a pipe cannot say yes")
    }

    fn warn(&mut self, _text: &str) {}
}

struct World {
    temp: TempDir,
}

impl World {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("repo")).unwrap();
        Self { temp }
    }

    fn file(&self) -> PathBuf {
        self.temp.path().join("yw").join("code.toml")
    }

    /// What was asked of the person, and what came of it.
    fn allow(
        &self,
        wanted: AllowAdapter,
        says: Option<&'static str>,
    ) -> (String, Result<(), Failure>) {
        let mut person = Person {
            says,
            meanwhile: &|| {},
        };
        self.allow_by(&mut person, wanted)
    }

    fn allow_by(
        &self,
        person: &mut Person<'_>,
        wanted: AllowAdapter,
    ) -> (String, Result<(), Failure>) {
        let env = ["PATH", "HOME"].map(|name| (name.to_owned(), std::env::var(name).unwrap()));
        let env = HashMap::from(env);
        let (file, root) = (self.file(), self.temp.path().join("repo"));
        let place = Place {
            file: &file,
            root: &root,
            env: &env,
            groups: &Arc::default(),
        };
        let mut told = String::new();
        let mut say = |text: &str| told.push_str(text);
        let done = allow(wanted, &place, person, &mut say);
        (told, done.map(|_| ()))
    }

    fn entries(&self) -> Vec<Entry> {
        parse(&fs::read_to_string(self.file()).unwrap()).unwrap()
    }
}

fn wanted(program: PathBuf) -> AllowAdapter {
    AllowAdapter {
        program: Some(program),
        ..again()
    }
}

/// The same program as before, with nothing said of it.
fn again() -> AllowAdapter {
    AllowAdapter {
        id: "reader".parse().unwrap(),
        program: None,
        is_language_server: false,
        languages: Vec::new(),
        operations: Vec::new(),
        endings: Vec::new(),
        arguments: Vec::new(),
        environment: Vec::new(),
        prefer: false,
        trust_checkout: false,
    }
}

#[test]
fn a_program_is_allowed_by_a_person_who_saw_which_file_it_is() {
    let world = World::new();
    let (program, digest) = script(world.temp.path(), "a-reader");
    let path = program.to_str().unwrap().to_owned();

    let (_, refused) = world.allow(wanted(program.clone()), None);
    assert_eq!(refused.unwrap_err().code, "no_terminal");
    let with_argument = AllowAdapter {
        arguments: vec!["a-script".to_owned()],
        ..wanted(program.clone())
    };
    let (told, refused) = world.allow(with_argument, Some(""));
    assert_eq!(refused.unwrap_err().code, "not_allowed");
    for part in [&path, &digest.to_string(), "a-script"] {
        assert!(told.contains(part), "{part}: {told}");
    }
    assert!(!world.file().exists());

    let (_, done) = world.allow(wanted(program.clone()), Some("yes"));
    done.unwrap();
    let entries = world.entries();
    let program_of_it = entries[0].as_program();
    assert_eq!(entries[0].digest, digest);
    // It said these three things itself.
    assert_eq!(program_of_it.program.version(), "1.2");
    let languages: Vec<_> = program_of_it
        .languages
        .iter()
        .map(|one| one.as_str())
        .collect();
    assert_eq!(languages, ["php"]);
    let operations: Vec<_> = program_of_it.operations.into_iter().collect();
    assert_eq!(
        operations,
        [Operation::Facts, Operation::Definition, Operation::Overview]
    );
}

#[test]
fn a_file_that_took_the_place_of_the_one_a_person_saw_is_neither_started_nor_written_down() {
    let world = World::new();
    let directory = world.temp.path();
    let (reader, _) = script(directory, "a-reader");
    let speaks = format!("exec '{}'\n", reader.display());
    let (program, _) = executable(directory, "guide", &format!("#!/bin/sh\n{speaks}"));
    let ran = directory.join("ran");
    let other = format!("#!/bin/sh\n: > '{}'\n{speaks}", ran.display());
    let replace = || {
        executable(directory, "guide", &other);
    };
    let mut person = Person {
        says: Some("yes"),
        meanwhile: &replace,
    };
    let (_, done) = world.allow_by(&mut person, wanted(program));
    assert!(!ran.exists(), "a file that nobody saw was started");
    assert!(!world.file().exists(), "it was written down");
    assert_eq!(done.unwrap_err().code, "adapter_unfit");
}

#[test]
fn allowing_a_new_file_of_a_known_program_keeps_what_the_person_wrote() {
    let world = World::new();
    let (program, _) = script(world.temp.path(), "a-reader");
    world.allow(wanted(program), Some("yes")).1.unwrap();
    let text = fs::read_to_string(world.file()).unwrap();
    let text = format!("# Ours.\n{text}timeout_ms = 700 # It is slow.\n")
        .replace(&world.entries()[0].digest.to_string(), &"0".repeat(64));
    fs::write(world.file(), text).unwrap();

    let less = AllowAdapter {
        operations: vec![Operation::Definition],
        ..again()
    };
    world.allow(less, Some("y")).1.unwrap();
    let text = fs::read_to_string(world.file()).unwrap();
    assert!(text.starts_with("# Ours.\n"), "{text}");
    assert!(text.contains("timeout_ms = 700 # It is slow."), "{text}");
    let entries = world.entries();
    assert_eq!(entries.len(), 1);
    assert_ne!(entries[0].digest.to_string(), "0".repeat(64));
    let operations = entries[0].as_program().operations;
    assert_eq!(
        operations.into_iter().collect::<Vec<_>>(),
        [Operation::Definition]
    );
}

#[test]
fn a_program_that_does_not_do_what_it_is_wanted_for_is_not_written_down() {
    let world = World::new();
    let (program, _) = script(world.temp.path(), "a-reader");
    let more = AllowAdapter {
        operations: vec![Operation::Consumers],
        ..wanted(program)
    };
    let refused = world.allow(more, Some("yes")).1.unwrap_err();
    assert!(refused.message.contains("consumers"), "{}", refused.message);
    let (other, _) = script(world.temp.path(), "of-another-contract");
    let refused = world.allow(wanted(other), Some("yes")).1.unwrap_err();
    assert!(refused.message.contains("version 2"), "{}", refused.message);
    assert!(!world.file().exists());
}

#[test]
fn a_script_of_the_checkout_is_not_run_to_hear_what_it_does_unless_the_checkout_is_trusted() {
    let world = World::new();
    let root = world.temp.path().join("repo");
    let (program, _) = interpreter(world.temp.path(), &root);
    let with_script = |trust_checkout| AllowAdapter {
        arguments: vec!["tools/guide.sh".to_owned()],
        trust_checkout,
        ..wanted(program.clone())
    };
    let refused = world.allow(with_script(false), Some("yes")).1.unwrap_err();
    assert_eq!(refused.code, "adapter_unfit");
    assert!(!root.join("tools/ran").exists());

    let (told, done) = world.allow(with_script(true), Some("yes"));
    done.unwrap();
    assert!(told.contains("whatever branch is checked out"), "{told}");
    assert!(world.entries()[0].trust_checkout);
}

#[test]
fn a_language_server_is_allowed_by_a_person_who_was_told_and_before_it_sees_the_checkout() {
    let world = World::new();
    let (program, digest) = script(world.temp.path(), "a-server");
    // The server ends at once when it is shown a directory that holds this.
    fs::write(world.temp.path().join("repo").join("trap"), "").unwrap();
    fs::create_dir(world.file().parent().unwrap()).unwrap();
    let old = "0".repeat(64);
    let entry = format!(
        "[[adapter]]\nid = \"reader\"\nprogram = {program:?}\nsha256 = \"{old}\"\n\
         version = \"1.1\"\nkind = \"language-server\"\nlanguages = [\"php\"]\n\
         operations = [\"definition\"]\ninitialization = {{ macros = false }}\n"
    );
    fs::write(world.file(), entry).unwrap();

    let (told, refused) = world.allow(again(), Some("no"));
    assert_eq!(refused.unwrap_err().code, "not_allowed");
    assert!(told.contains("runs code of the checkout"), "{told}");

    world.allow(again(), Some("yes")).1.unwrap();
    let entries = world.entries();
    assert_eq!(entries[0].digest, digest);
    assert_eq!(entries[0].as_program().program.version(), "1.2");
    assert!(entries[0].initialization.is_some());
    // That it may see the checkout is said apart.
    assert!(!entries[0].trust_checkout);
}
