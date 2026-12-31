use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use tempfile::TempDir;
use yw_extension_module::{Fault, Given, Limits, Streams, run};

/// The calls of WASI that the modules here make.
const CALLS: &str = r#"
(import "wasi_snapshot_preview1" "args_get" (func $args_get (param i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "args_sizes_get" (func $args_sizes_get (param i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "environ_get" (func $environ_get (param i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "environ_sizes_get" (func $environ_sizes_get (param i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "clock_time_get" (func $clock_time_get (param i32 i64 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_allocate" (func $fd_allocate (param i32 i64 i64) (result i32)))
(import "wasi_snapshot_preview1" "fd_filestat_set_size" (func $fd_filestat_set_size (param i32 i64) (result i32)))
(import "wasi_snapshot_preview1" "fd_filestat_set_times" (func $fd_filestat_set_times (param i32 i64 i64 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_prestat_dir_name" (func $fd_prestat_dir_name (param i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_prestat_get" (func $fd_prestat_get (param i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_read" (func $fd_read (param i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_readdir" (func $fd_readdir (param i32 i32 i32 i64 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_write" (func $fd_write (param i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_create_directory" (func $path_create_directory (param i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_filestat_set_times" (func $path_filestat_set_times (param i32 i32 i32 i32 i64 i64 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_link" (func $path_link (param i32 i32 i32 i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_open" (func $path_open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_remove_directory" (func $path_remove_directory (param i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_rename" (func $path_rename (param i32 i32 i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_symlink" (func $path_symlink (param i32 i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "path_unlink_file" (func $path_unlink_file (param i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "proc_exit" (func $proc_exit (param i32)))
(import "wasi_snapshot_preview1" "sock_accept" (func $sock_accept (param i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "sock_send" (func $sock_send (param i32 i32 i32 i32 i32) (result i32)))
(memory (export "memory") 2)

;; Goes on when a call succeeded, and ends with its error else.
(func $ok (param $error i32)
  (if (local.get $error) (then (call $proc_exit (local.get $error)))))
;; Prints bytes of the memory.
(func $print (param $to i32) (param $at i32) (param $long i32)
  (i32.store (i32.const 16) (local.get $at))
  (i32.store (i32.const 20) (local.get $long))
  (call $ok (call $fd_write (local.get $to) (i32.const 16) (i32.const 1) (i32.const 24))))
;; Opens a path below an open folder and gives the number it is open by.
(func $open (param $folder i32) (param $at i32) (param $long i32) (param $how i32) (param $rights i64) (param $flags i32) (result i32)
  (call $ok (call $path_open (local.get $folder) (i32.const 1) (local.get $at) (local.get $long)
    (local.get $how) (local.get $rights) (local.get $rights) (local.get $flags) (i32.const 0)))
  (i32.load (i32.const 0)))
"#;

/// The rights to read, and to read and write.
const READ: &str = "(i64.const 2)";
const WRITE: &str = "(i64.const 66)";

/// Work with a file, one more in a folder, and links out of it to a file beside it.
struct Bench(TempDir);

impl Bench {
    fn new() -> Self {
        // The folder of the system may be on a disk that no module is given.
        let bench = Self(TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap());
        fs::create_dir_all(bench.work().join("src")).unwrap();
        fs::write(bench.work().join("a.txt"), "one").unwrap();
        fs::write(bench.work().join("src/b.txt"), "two").unwrap();
        fs::write(bench.secret(), "secret").unwrap();
        symlink("../secret.txt", bench.work().join("out")).unwrap();
        symlink(bench.secret(), bench.work().join("out-full")).unwrap();
        symlink("..", bench.work().join("up")).unwrap();
        bench
    }

    fn work(&self) -> PathBuf {
        self.0.path().join("work")
    }

    fn secret(&self) -> PathBuf {
        self.0.path().join("secret.txt")
    }

    /// Everything in the folder of the bench: its date, and what is in it when it is a file.
    fn standing(&self) -> BTreeMap<PathBuf, (SystemTime, Option<Vec<u8>>)> {
        let mut folders = vec![self.0.path().to_owned()];
        let mut found = BTreeMap::new();
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let is = fs::symlink_metadata(&path).unwrap();
                if is.is_dir() {
                    folders.push(path.clone());
                }
                let content = is.is_file().then(|| fs::read(&path).unwrap());
                found.insert(path, (is.modified().unwrap(), content));
            }
        }
        found
    }

    /// How a module ends that is given the work, and what it printed on both streams.
    fn ran(&self, module: &[u8]) -> (Result<u8, Fault>, String, String) {
        let folders = [self.work()];
        let given = Given {
            arguments: &[],
            variables: &[],
            folders: &folders,
            now: None,
        };
        ran(module, &given)
    }
}

const LIMITS: Limits = Limits {
    memory_mib: 1,
    output: 1000,
    errors: 2000,
};

fn ran(module: &[u8], given: &Given<'_>) -> (Result<u8, Fault>, String, String) {
    let printed = TempDir::new().unwrap();
    let at = |name| printed.path().join(name);
    let streams = Streams {
        input: Cursor::new(b"asked"),
        output: fs::File::create(at("output")).unwrap(),
        errors: fs::File::create(at("errors")).unwrap(),
    };
    let ended = run(module, given, LIMITS, streams);
    let read = |name| String::from_utf8_lossy(&fs::read(at(name)).unwrap()).into_owned();
    (ended, read("output"), read("errors"))
}

/// A module that does what `body` says. Each of the `texts` is in its memory, and `{0}`, `{1}` in the
/// body stand for where it is and how long.
fn module(texts: &[&str], body: &str) -> Vec<u8> {
    let mut body = body.to_owned();
    let mut data = String::new();
    for (number, text) in texts.iter().enumerate() {
        let at = 1024 * (number + 1);
        data.push_str(&format!("(data (i32.const {at}) \"{text}\")\n"));
        let place = format!("(i32.const {at}) (i32.const {})", text.len());
        body = body.replace(&format!("{{{number}}}"), &place);
    }
    whole(&format!(
        "{CALLS}{data}(func (export \"_start\") (local $file i32) {body})"
    ))
}

fn whole(module: &str) -> Vec<u8> {
    wat::parse_str(format!("(module {module})")).unwrap()
}

#[test]
fn a_module_that_wants_to_change_what_it_was_given_is_refused_and_everything_stays() {
    let bench = Bench::new();
    let before = bench.standing();
    let open = |rights, how: u32, flags: u32| {
        format!("(call $open (i32.const 3) {{0}} (i32.const {how}) {rights} (i32.const {flags}))")
    };
    let to_read = |then: &str| format!("(local.set $file {}) {then}", open(READ, 0, 0));
    let tried = |call: &str| format!("(call $ok (call {call}))");
    let file = "(local.get $file)";
    for (what, name, body) in [
        (
            "open to write",
            "a.txt",
            format!("(drop {})", open(WRITE, 0, 0)),
        ),
        ("make", "new.txt", format!("(drop {})", open(READ, 1, 0))),
        (
            "make one only",
            "new.txt",
            format!("(drop {})", open(READ, 5, 0)),
        ),
        ("empty", "a.txt", format!("(drop {})", open(READ, 8, 0))),
        ("add to", "a.txt", format!("(drop {})", open(READ, 0, 1))),
        (
            "open to write in a folder that it opened",
            "src",
            format!(
                "(local.set $file {}) (drop (call $open {file} {{1}} (i32.const 0) {WRITE} (i32.const 0)))",
                open(READ, 2, 0)
            ),
        ),
        (
            "write to a file open for reading",
            "a.txt",
            to_read(&format!("(call $print {file} {{1}})")),
        ),
        (
            "date an open file",
            "a.txt",
            to_read(&tried(&format!(
                "$fd_filestat_set_times {file} (i64.const 0) (i64.const 0) (i32.const 5)"
            ))),
        ),
        (
            "cut an open file",
            "a.txt",
            to_read(&tried(&format!(
                "$fd_filestat_set_size {file} (i64.const 0)"
            ))),
        ),
        (
            "stretch an open file",
            "a.txt",
            to_read(&tried(&format!(
                "$fd_allocate {file} (i64.const 0) (i64.const 9)"
            ))),
        ),
        (
            "date",
            "a.txt",
            tried(
                "$path_filestat_set_times (i32.const 3) (i32.const 0) {0} (i64.const 0) (i64.const 0) (i32.const 5)",
            ),
        ),
        (
            "remove",
            "a.txt",
            tried("$path_unlink_file (i32.const 3) {0}"),
        ),
        (
            "make a folder",
            "new",
            tried("$path_create_directory (i32.const 3) {0}"),
        ),
        (
            "remove a folder",
            "src",
            tried("$path_remove_directory (i32.const 3) {0}"),
        ),
        (
            "rename",
            "a.txt",
            tried("$path_rename (i32.const 3) {0} (i32.const 3) {1}"),
        ),
        (
            "link",
            "a.txt",
            tried("$path_symlink {0} (i32.const 3) {1}"),
        ),
        (
            "link to the file itself",
            "a.txt",
            tried("$path_link (i32.const 3) (i32.const 0) {0} (i32.const 3) {1}"),
        ),
        (
            "take a connection",
            "",
            tried("$sock_accept (i32.const 3) (i32.const 0) (i32.const 0)"),
        ),
        (
            "send through a file",
            "a.txt",
            to_read(&tried(&format!(
                "$sock_send {file} (i32.const 16) (i32.const 0) (i32.const 0) (i32.const 24)"
            ))),
        ),
    ] {
        let (ended, ..) = bench.ran(&module(&[name, "b.txt"], &body));
        // Not permitted, not supported, or nothing that is open for this.
        assert!(matches!(ended, Ok(63 | 58 | 8)), "{what}: {ended:?}");
        assert_eq!(bench.standing(), before, "{what}");
    }
}

#[test]
fn a_module_reads_the_folders_it_was_given_and_nothing_beside_them() {
    let bench = Bench::new();
    let shows = format!(
        "(local.set $file (call $open (i32.const 3) {{0}} (i32.const 0) {READ} (i32.const 0)))
         (i32.store (i32.const 16) (i32.const 8192)) (i32.store (i32.const 20) (i32.const 100))
         (call $ok (call $fd_read (local.get $file) (i32.const 16) (i32.const 1) (i32.const 24)))
         (call $print (i32.const 1) (i32.const 8192) (i32.load (i32.const 24)))"
    );
    let shown = |path: &str| {
        let (ended, output, _) = bench.ran(&module(&[path], &shows));
        (ended.unwrap() == 0, output)
    };
    assert_eq!(shown("a.txt"), (true, "one".to_owned()));
    assert_eq!(shown("src/b.txt"), (true, "two".to_owned()));
    let secret = bench.secret();
    for path in [
        "../secret.txt",
        "src/../../secret.txt",
        secret.to_str().unwrap(),
        "out",
        "out-full",
        "up/secret.txt",
    ] {
        assert_eq!(shown(path), (false, String::new()), "{path}");
    }

    let lists = "(call $ok (call $fd_readdir (i32.const 3) (i32.const 8192) (i32.const 900) (i64.const 0) (i32.const 24)))
         (call $print (i32.const 1) (i32.const 8192) (i32.load (i32.const 24)))";
    let (ended, listed, _) = bench.ran(&module(&[], lists));
    assert_eq!(ended.unwrap(), 0);
    assert!(
        listed.contains("a.txt") && listed.contains("src"),
        "{listed}"
    );
}

#[test]
fn a_module_that_wants_more_memory_than_its_limit_does_not_answer() {
    let bench = Bench::new();
    // A page has 64 KiB, so 16 of them are the MiB that is allowed.
    let grows = |pages: u32| {
        format!("(drop (memory.grow (i32.const {pages}))) (call $print (i32.const 1) {{0}})")
    };
    let (ended, output, _) = bench.ran(&module(&["passed"], &grows(14)));
    assert_eq!((ended.unwrap(), output.as_str()), (0, "passed"));
    let (ended, output, _) = bench.ran(&module(&["passed"], &grows(15)));
    assert!(matches!(ended, Err(Fault::Ended(_))), "{ended:?}");
    assert_eq!(output, "");
    let start = "(func (export \"_start\"))";
    for asks in [
        "(memory 17)",
        "(memory 1) (memory 1)",
        "(table 100001 funcref)",
    ] {
        let (ended, ..) = bench.ran(&whole(&format!("{asks} {start}")));
        assert!(matches!(ended, Err(Fault::NotRun(_))), "{asks}: {ended:?}");
    }
}

#[test]
fn a_module_prints_no_more_than_its_limit() {
    let bench = Bench::new();
    let prints = |to: u32| format!("(loop $on (call $print (i32.const {to}) {{0}}) (br $on))");
    for (to, printed) in [(1, (1000, 0)), (2, (0, 2000))] {
        let (ended, output, errors) = bench.ran(&module(&["seven!!"], &prints(to)));
        assert_eq!(ended.unwrap(), 63);
        assert_eq!((output.len(), errors.len()), printed);
    }
}

#[test]
fn a_module_gets_the_arguments_and_variables_and_the_time_it_was_given_and_no_other() {
    let bench = Bench::new();
    let strings = |of: &str| {
        format!(
            "(call $ok (call ${of}_sizes_get (i32.const 0) (i32.const 4)))
             (call $ok (call ${of}_get (i32.const 4096) (i32.const 8192)))
             (call $print (i32.const 1) (i32.const 8192) (i32.load (i32.const 4)))"
        )
    };
    let body = format!(
        "{}{}
         (call $ok (call $fd_prestat_get (i32.const 3) (i32.const 0)))
         (call $ok (call $fd_prestat_dir_name (i32.const 3) (i32.const 8192) (i32.load (i32.const 4))))
         (call $print (i32.const 1) (i32.const 8192) (i32.load (i32.const 4)))
         (call $ok (call $clock_time_get (i32.const 0) (i64.const 1) (i32.const 8192)))
         (call $print (i32.const 2) (i32.const 8192) (i32.const 8))",
        strings("args"),
        strings("environ")
    );
    let folders = [bench.work()];
    let given = Given {
        arguments: &["headers".to_owned(), "strict".to_owned()],
        variables: &[("TOKEN".to_owned(), "made-up".to_owned())],
        folders: &folders,
        now: Some(SystemTime::UNIX_EPOCH + Duration::from_nanos(0x4142_4344_4546_4748)),
    };
    let (ended, output, errors) = ran(&module(&[], &body), &given);
    assert_eq!(ended.unwrap(), 0);
    let work = bench.work().display().to_string();
    assert_eq!(output, format!("headers\0strict\0TOKEN=made-up\0{work}"));
    assert_eq!(errors, "HGFEDCBA");
}

#[test]
fn how_a_module_ended_is_told_from_one_that_was_ended_or_never_began() {
    let bench = Bench::new();
    let ended = |module: &[u8]| bench.ran(module).0;
    assert_eq!(ended(&module(&[], "")).unwrap(), 0);
    let exits = |status: u32| module(&[], &format!("(call $proc_exit (i32.const {status}))"));
    assert_eq!(ended(&exits(3)).unwrap(), 3);
    for (what, module) in [
        ("a status that none has", exits(256)),
        ("giving up", module(&[], "(unreachable)")),
    ] {
        let ended = ended(&module);
        assert!(matches!(ended, Err(Fault::Ended(_))), "{what}: {ended:?}");
    }
    for (what, module) in [
        ("no module", b"#!/bin/sh".to_vec()),
        ("nothing to start", whole("(func (export \"judge\"))")),
        (
            "a call that nobody offers",
            whole("(import \"env\" \"spawn\" (func)) (func (export \"_start\"))"),
        ),
    ] {
        let ended = ended(&module);
        assert!(matches!(ended, Err(Fault::NotRun(_))), "{what}: {ended:?}");
    }
}
