//! One run of a module, from its beginning to its end.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use thiserror::Error;
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
use wasmi_wasi::wasi_common::pipe::{ReadPipe, WritePipe};
use wasmi_wasi::wasi_common::sync::dir::Dir as SyncDir;
use wasmi_wasi::wasi_common::{StringArrayError, Table};
use wasmi_wasi::{Dir, WasiCtx, add_to_linker, ambient_authority, random_ctx, sched_ctx};

use crate::clock::clocks;
use crate::printed::Printed;
use crate::read_only::Folder;

/// How many elements a table of a module may have.
const TABLE: usize = 100_000;

/// The bytes of a MiB.
const MIB: usize = 1024 * 1024;

/// What a module is given.
#[derive(Debug, Clone, Copy)]
pub struct Given<'a> {
    /// What it is started with. The first one is its own name.
    pub arguments: &'a [String],
    /// Its environment, all of it.
    pub variables: &'a [(String, String)],
    /// The folders that it may read, by the paths that they have on the machine.
    pub folders: &'a [PathBuf],
    /// What its calendar says all the time; none for that of the machine.
    pub now: Option<SystemTime>,
}

/// What a module may not go beyond.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The memory it may have, in MiB. That is its own memory: the process that runs it needs more.
    pub memory_mib: u32,
    /// How much it may print on its standard output, in bytes.
    pub output: u64,
    /// The same for its standard error.
    pub errors: u64,
}

/// What a module reads and prints to.
#[derive(Debug)]
pub struct Streams<I, O, E> {
    /// Its standard input.
    pub input: I,
    /// Its standard output.
    pub output: O,
    /// Its standard error.
    pub errors: E,
}

/// Why a module did not come to an end of its own.
#[derive(Debug, Error)]
pub enum Fault {
    /// It is no module, or one that asks for more than it can be given.
    #[error("the module cannot be run: {0}")]
    NotRun(#[source] wasmi::Error),
    /// A folder that it should read is not there.
    #[error("the folder {} cannot be given to the module: {error}", path.display())]
    Folder {
        /// The folder.
        path: PathBuf,
        /// Why not.
        error: io::Error,
    },
    /// A folder that it should read is on a disk that the library does not read.
    #[error("the folder {} is on a disk whose files a module cannot be given", path.display())]
    Disk {
        /// The folder.
        path: PathBuf,
    },
    /// Its arguments or variables are more than a module takes.
    #[error("the arguments and variables cannot be given to the module: {0}")]
    Strings(#[from] StringArrayError),
    /// The engine did not take what it was given.
    #[error("the module could not be given what it reads: {0}")]
    Library(#[from] wasmi_wasi::Error),
    /// It did what it may not do, or gave up.
    #[error("the module was ended: {0}")]
    Ended(#[source] wasmi::Error),
}

struct Held {
    context: WasiCtx,
    limits: StoreLimits,
}

/// Runs the `module` and waits until it ends. The status it ended with, which is 0 when it says none.
///
/// # Errors
/// [`Fault`] when it did not end by itself.
pub fn run<I, O, E>(
    module: &[u8],
    given: &Given<'_>,
    limits: Limits,
    streams: Streams<I, O, E>,
) -> Result<u8, Fault>
where
    I: Read + Send + Sync + 'static,
    O: Write + Send + Sync + 'static,
    E: Write + Send + Sync + 'static,
{
    let mut config = Config::default();
    // The limit of the memory is one for each memory.
    config.wasm_multi_memory(false);
    let engine = Engine::new(&config);
    let module = Module::new(&engine, module).map_err(Fault::NotRun)?;
    let held = Held {
        context: context(given, limits, streams)?,
        limits: held_to(limits),
    };
    let mut store = Store::new(&engine, held);
    store.limiter(|held| &mut held.limits);
    let mut linker = Linker::new(&engine);
    add_to_linker(&mut linker, |held: &mut Held| &mut held.context)?;
    let started = linker
        .instantiate_and_start(&mut store, &module)
        .map_err(Fault::NotRun)?;
    let start = started
        .get_typed_func::<(), ()>(&store, "_start")
        .map_err(Fault::NotRun)?;
    match start.call(&mut store, ()) {
        Ok(()) => Ok(0),
        Err(error) => match error.i32_exit_status().map(u8::try_from) {
            Some(Ok(status)) => Ok(status),
            Some(Err(_)) | None => Err(Fault::Ended(error)),
        },
    }
}

fn held_to(limits: Limits) -> StoreLimits {
    let mib = usize::try_from(limits.memory_mib).unwrap_or(usize::MAX);
    StoreLimitsBuilder::new()
        .memory_size(mib.saturating_mul(MIB))
        .table_elements(TABLE)
        .instances(1)
        .memories(1)
        // A module that was refused memory could go on and answer all the same.
        .trap_on_grow_failure(true)
        .build()
}

fn context<I, O, E>(
    given: &Given<'_>,
    limits: Limits,
    streams: Streams<I, O, E>,
) -> Result<WasiCtx, Fault>
where
    I: Read + Send + Sync + 'static,
    O: Write + Send + Sync + 'static,
    E: Write + Send + Sync + 'static,
{
    let mut context = WasiCtx::new(random_ctx(), clocks(given.now), sched_ctx(), Table::new());
    for argument in given.arguments {
        context.push_arg(argument)?;
    }
    for (name, value) in given.variables {
        context.push_env(name, value)?;
    }
    let output = Printed::new(streams.output, limits.output);
    let errors = Printed::new(streams.errors, limits.errors);
    context.set_stdin(Box::new(ReadPipe::new(streams.input)));
    context.set_stdout(Box::new(WritePipe::new(output)));
    context.set_stderr(Box::new(WritePipe::new(errors)));
    for path in given.folders {
        context.push_preopened_dir(Box::new(folder(path)?), path)?;
    }
    Ok(context)
}

fn folder(path: &Path) -> Result<Folder, Fault> {
    let refused = |error| Fault::Folder {
        path: path.to_owned(),
        error,
    };
    let opened = Dir::open_ambient_dir(path, ambient_authority()).map_err(refused)?;
    // A memory disk of macOS gives every file the device number -1, and the library panics when it
    // looks at such a file.
    let device = fs::metadata(path).map_err(refused)?.rdev();
    if i64::try_from(device).is_err() {
        return Err(Fault::Disk {
            path: path.to_owned(),
        });
    }
    Ok(Folder(SyncDir::from_cap_std(opened)))
}
