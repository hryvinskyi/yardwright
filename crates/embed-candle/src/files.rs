//! The model's three files: what they are called, how a directory's copies are checked against
//! their digests, and the version those digests give the model.

use std::io;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::error::{FileFault, LoadError};

/// The model's configuration: its sizes and its activation.
pub(crate) const CONFIG_FILE: &str = "config.json";

/// How a text is split into the model's tokens.
pub(crate) const TOKENIZER_FILE: &str = "tokenizer.json";

/// The model's weights.
pub(crate) const WEIGHTS_FILE: &str = "model.safetensors";

/// How the vector of a text is made from the model's output: the output for the first token,
/// scaled to length one. It is part of the model's version, as vectors pooled another way are not
/// comparable with these.
pub(crate) const POOLING: &str = "cls-l2";

/// A file the model is built from, with the SHA-256 of its bytes in lowercase hexadecimal.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ModelFile<'a> {
    pub(crate) name: &'static str,
    pub(crate) sha256: &'a str,
}

/// The bytes of the three files, each checked.
pub(crate) struct ModelBytes {
    pub(crate) config: Vec<u8>,
    pub(crate) tokenizer: Vec<u8>,
    pub(crate) weights: Vec<u8>,
}

/// The bytes of `files` in `dir`, each the file its digest names.
///
/// # Errors
/// [`LoadError::Files`] naming every file that is missing, unreadable or holds other bytes.
pub(crate) fn read_files(dir: &Path, files: [ModelFile<'_>; 3]) -> Result<ModelBytes, LoadError> {
    match files.map(|file| read_file(dir, file)) {
        [Ok(config), Ok(tokenizer), Ok(weights)] => Ok(ModelBytes {
            config,
            tokenizer,
            weights,
        }),
        read => Err(LoadError::Files(
            read.into_iter().filter_map(Result::err).collect(),
        )),
    }
}

/// The SHA-256 of a file in `dir`; none when it cannot be read.
pub(crate) fn digest_in(dir: &Path, name: &str) -> Option<String> {
    let bytes = std::fs::read(dir.join(name)).ok()?;
    Some(hex(&Sha256::digest(&bytes)))
}

fn read_file(dir: &Path, file: ModelFile<'_>) -> Result<Vec<u8>, FileFault> {
    match std::fs::read(dir.join(file.name)) {
        Ok(bytes) if hex(&Sha256::digest(&bytes)) == file.sha256 => Ok(bytes),
        Ok(_) => Err(FileFault::Mismatch(file.name)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(FileFault::Missing(file.name)),
        Err(source) => Err(FileFault::Unreadable {
            file: file.name,
            source,
        }),
    }
}

/// The version of a model built from `files` and pooled as [`POOLING`] says: it changes whenever
/// a file's digest or the pooling does, so vectors made from other files are never compared with
/// these.
pub(crate) fn model_version(files: &[ModelFile<'_>]) -> String {
    let mut hasher = Sha256::new();
    for file in files {
        hasher.update(file.name.as_bytes());
        hasher.update(b"=");
        hasher.update(file.sha256.as_bytes());
        hasher.update(b"\n");
    }
    let digest = hex(&hasher.finalize());
    format!("{POOLING}-{}", digest.get(..16).unwrap_or(&digest))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
