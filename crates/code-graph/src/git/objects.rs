//! The texts of objects, read through processes of Git that stay for as long as they are needed.

#[cfg(test)]
#[path = "objects_tests.rs"]
mod tests;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::{Mutex, PoisonError};

use super::{command, limit};
use crate::error::{Error, Result};

/// The objects of a repository. Each thread that reads at one time has a process of its own.
pub(crate) struct Objects {
    root: PathBuf,
    idle: Mutex<Vec<Batch>>,
}

/// One process that gives an object for each name.
struct Batch {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Objects {
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            idle: Mutex::default(),
        }
    }

    /// The text of an object.
    pub(crate) fn read(&self, object: &str) -> Result<Vec<u8>> {
        let idle = || self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        let waiting = idle().pop();
        let mut batch = match waiting {
            Some(batch) => batch,
            None => Batch::new(&self.root, "--batch")?,
        };
        // After a failure the process may be in the middle of an answer. It ends here.
        let bytes = batch.read(object)?;
        idle().push(batch);
        Ok(bytes)
    }

    /// The first bytes of an object, at most as many. Git is not waited for to give the rest.
    pub(crate) fn beginning(&self, object: &str, most: usize) -> Result<Vec<u8>> {
        let mut child = command(&self.root)
            .args(["cat-file", "blob", object])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut bytes = Vec::new();
        let read = child
            .stdout
            .take()
            .ok_or(Error::Git)?
            .take(limit(most))
            .read_to_end(&mut bytes);
        // There is nobody to tell that a process which is not needed had ended already.
        let _ = child.kill();
        let _ = child.wait();
        read?;
        Ok(bytes)
    }

    /// The sizes of objects, in their order.
    pub(crate) fn sizes(&self, objects: &[&str]) -> Result<Vec<u64>> {
        if objects.is_empty() {
            return Ok(Vec::new());
        }
        let mut batch = Batch::new(&self.root, "--batch-check")?;
        let Batch { input, output, .. } = &mut batch;
        std::thread::scope(|scope| {
            // Git answers while it is asked, and every answer is read, also behind one that is an error.
            // Were one left in the pipe, both sides would wait for the other as soon as it is full.
            let asking = scope.spawn(move || {
                for object in objects {
                    writeln!(input, "{object}")?;
                }
                input.flush()
            });
            let sizes = objects.iter().map(|object| size(output, object));
            let sizes: Vec<_> = sizes.collect();
            asking.join().map_err(|_| Error::Git)??;
            sizes.into_iter().collect()
        })
    }
}

impl Batch {
    fn new(root: &Path, how: &str) -> Result<Self> {
        let mut child = command(root)
            .args(["cat-file", how])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().ok_or(Error::Git)?;
        let output = BufReader::new(child.stdout.take().ok_or(Error::Git)?);
        Ok(Self {
            child,
            input,
            output,
        })
    }

    fn read(&mut self, object: &str) -> Result<Vec<u8>> {
        writeln!(self.input, "{object}")?;
        self.input.flush()?;
        let size = size(&mut self.output, object)?;
        let mut bytes = vec![0; usize::try_from(size).map_err(|_| Error::Git)?];
        self.output.read_exact(&mut bytes)?;
        let mut end = [0];
        self.output.read_exact(&mut end)?;
        if end != *b"\n" {
            return Err(Error::Git);
        }
        Ok(bytes)
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        // There is nobody to tell that a process which is not needed had ended already.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Reads `object kind size`, the line that Git says of an object.
fn size(output: &mut impl BufRead, object: &str) -> Result<u64> {
    let mut line = String::new();
    output.read_line(&mut line)?;
    let fields: Vec<_> = line.split_whitespace().collect();
    match fields.as_slice() {
        [named, "blob", size] if *named == object => size.parse().map_err(|_| Error::Git),
        [named, "missing"] if *named == object => Err(Error::ObjectMissing),
        _ => Err(Error::Git),
    }
}
