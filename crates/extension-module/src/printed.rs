//! What a module prints, up to a limit.

use std::io::{self, Write};

/// Takes no more than a number of bytes. A module cannot fill the disk by what it prints.
pub(crate) struct Printed<W> {
    into: W,
    left: u64,
}

impl<W> Printed<W> {
    pub(crate) const fn new(into: W, most: u64) -> Self {
        Self { into, left: most }
    }
}

impl<W: Write> Write for Printed<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let fits = usize::try_from(self.left).map_or(bytes.len(), |left| left.min(bytes.len()));
        if fits == 0 && !bytes.is_empty() {
            // Of the few errors that a module is told as they are, this is the nearest one.
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let written = self.into.write(bytes.get(..fits).unwrap_or(bytes))?;
        self.left = self
            .left
            .saturating_sub(u64::try_from(written).unwrap_or(u64::MAX));
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.into.flush()
    }
}
