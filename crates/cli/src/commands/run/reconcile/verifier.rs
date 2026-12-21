//! Check the executable pinned by the run before asking it for evidence.

use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;

use sha2::{Digest, Sha256};
use yw_domain::tracker::LabelEventRef;
use yw_run_local::{LabelFacts, LabelVerifier, run_label_verifier};

use super::Record;

pub(super) fn proof(
    record: &Record,
    verifier: &LabelVerifier,
    facts: &LabelFacts,
) -> Result<LabelEventRef, String> {
    let deadline = verifier.deadline().map_err(|error| error.to_string())?;
    let program = trusted_program(record, verifier).map_err(|error| error.to_string())?;
    run_label_verifier(&program, facts, deadline).map_err(|error| error.to_string())
}

fn trusted_program(record: &Record, verifier: &LabelVerifier) -> io::Result<PathBuf> {
    let path = verifier.program.canonicalize()?;
    let tree = record
        .progress
        .run
        .workplace()
        .map(|place| place.tree.as_path());
    for checkout in std::iter::once(record.checkout.as_path()).chain(tree) {
        match checkout.canonicalize() {
            Ok(checkout) if path.starts_with(&checkout) => {
                return Err(io::Error::other("the verifier is inside a worktree"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    if !path.is_file() {
        return Err(io::Error::other("the verifier must be a regular file"));
    }
    let mut file = File::open(&path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 8192];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    let digest: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if digest != verifier.sha256.as_str() {
        return Err(io::Error::other(
            "the verifier file differs from its pinned digest",
        ));
    }
    Ok(path)
}
