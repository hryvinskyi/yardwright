//! `yw extension-host`: one call of a module, or of a check that is built into yw, in a process of its own.
//! yw starts it, not a person. It reads no settings and reaches no server, and nothing but the answer is
//! printed on its standard output.

use std::collections::HashMap;
use std::io;
use std::process::{self, ExitCode};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use yw_extension::LONGEST_ANSWER;
use yw_extension_host::{Hosted, HostedModule, UNKNOWN_CALL};
use yw_extension_kit::serve;
use yw_extension_module::{Given, Limits, Streams, run};

use crate::built_in::judge_of;
use crate::failure::{Failure, sentence};

/// How much a module may print on its standard error, in bytes.
const ERRORS: u64 = 8 * 1024 * 1024;

/// Makes the call that this `word` tells of. What the process ends with.
///
/// # Errors
/// A [`Failure`] when the call was not made, or the module did not come to its end.
pub fn host(word: &str, env: &HashMap<String, String>) -> Result<ExitCode, Failure> {
    let hosted = Hosted::parse(word)
        .map_err(|_| unknown("This version of yw does not know such a call of an extension."))?;
    end_after(hosted.seconds())
        .map_err(|error| not_made(&format!("The call could not be watched: {error}.")))?;
    match hosted {
        Hosted::Module(module) => call(&module, env).map(ExitCode::from),
        Hosted::BuiltIn {
            id,
            version,
            seconds: _,
        } => judge_of(&id, &version).map(serve).ok_or_else(|| {
            unknown(&format!(
                "This version of yw has no check '{id}' of the version {version}."
            ))
        }),
    }
}

/// The one that asked for the call is another version of yw, and tells by the status that this one was put
/// in its place.
fn unknown(why: &str) -> Failure {
    Failure::passed(UNKNOWN_CALL, why)
}

fn not_made(why: &str) -> Failure {
    Failure::refused("extension_not_called", why)
}

/// Ends this process after so many `seconds`. Whoever started it can be gone by then.
fn end_after(seconds: u64) -> io::Result<()> {
    let ends = move || {
        thread::sleep(Duration::from_secs(seconds));
        process::exit(1)
    };
    thread::Builder::new().spawn(ends).map(drop)
}

/// Runs the `module`, which gets the variables of `env` that it was told by name. What it ended with.
fn call(module: &HostedModule, env: &HashMap<String, String>) -> Result<u8, Failure> {
    let file = module.read();
    let file = file.map_err(|why| not_made(&sentence(&why.to_string())))?;
    let variables = module.variables.iter().map(|name| {
        let value = env.get(name).ok_or_else(|| {
            not_made(&format!(
                "The module asks for the variable {name}, which is not there."
            ))
        })?;
        Ok((name.clone(), value.clone()))
    });
    let variables: Vec<_> = variables.collect::<Result<_, Failure>>()?;
    let name = module.file.to_string_lossy().into_owned();
    let arguments: Vec<_> = [name].into_iter().chain(module.arguments.clone()).collect();
    let given = Given {
        arguments: &arguments,
        variables: &variables,
        folders: &module.reads,
        now: module
            .now
            .map(|second| UNIX_EPOCH + Duration::from_secs(second)),
    };
    let limits = Limits {
        memory_mib: module.memory_mib,
        // One byte more shows whoever reads the answer that it is too long.
        output: u64::try_from(LONGEST_ANSWER).map_or(u64::MAX, |longest| longest + 1),
        errors: ERRORS,
    };
    let streams = Streams {
        input: io::stdin(),
        output: io::stdout(),
        errors: io::stderr(),
    };
    let ended = run(&file, &given, limits, streams);
    match ended.map_err(|why| not_made(&sentence(&why.to_string())))? {
        UNKNOWN_CALL => Err(not_made(&format!(
            "The module ended with the status {UNKNOWN_CALL}, by which yw tells of itself."
        ))),
        status => Ok(status),
    }
}
