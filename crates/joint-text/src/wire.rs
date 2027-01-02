//! How numbers, texts and pieces of bytes lie in a message of Yjs.

/// The bytes end too early, or are none that Yjs writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the bytes are no message of a joint text")]
pub struct Malformed;

/// The greatest number that a program in JavaScript counts exactly: 2^53 − 1.
pub(crate) const MOST: u64 = (1 << 53) - 1;

/// What is left to read of a message.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reader<'b>(&'b [u8]);

impl<'b> Reader<'b> {
    pub(crate) const fn new(bytes: &'b [u8]) -> Self {
        Self(bytes)
    }

    pub(crate) const fn left(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn byte(&mut self) -> Result<u8, Malformed> {
        let (first, rest) = self.0.split_first().ok_or(Malformed)?;
        self.0 = rest;
        Ok(*first)
    }

    /// A number in groups of seven bits, the lowest first.
    pub(crate) fn number(&mut self) -> Result<u64, Malformed> {
        let mut number = 0_u64;
        for shift in (0..=49).step_by(7) {
            let byte = self.byte()?;
            number |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return if number <= MOST {
                    Ok(number)
                } else {
                    Err(Malformed)
                };
            }
        }
        Err(Malformed)
    }

    pub(crate) fn short(&mut self) -> Result<u32, Malformed> {
        u32::try_from(self.number()?).map_err(|_| Malformed)
    }

    /// How many things follow, each of which takes `least` bytes or more.
    pub(crate) fn count(&mut self, least: usize) -> Result<usize, Malformed> {
        let count = usize::try_from(self.number()?).map_err(|_| Malformed)?;
        if count > self.left() / least.max(1) {
            return Err(Malformed);
        }
        Ok(count)
    }

    /// A piece of bytes with its length before it.
    pub(crate) fn piece(&mut self) -> Result<&'b [u8], Malformed> {
        let length = self.count(1)?;
        let (piece, rest) = self.0.split_at_checked(length).ok_or(Malformed)?;
        self.0 = rest;
        Ok(piece)
    }

    pub(crate) fn text(&mut self) -> Result<&'b str, Malformed> {
        std::str::from_utf8(self.piece()?).map_err(|_| Malformed)
    }
}

/// A message that is being written.
#[derive(Debug, Default)]
pub(crate) struct Writing(Vec<u8>);

impl Writing {
    pub(crate) fn number(mut self, mut number: u64) -> Self {
        loop {
            let [low, ..] = number.to_le_bytes();
            number >>= 7;
            if number == 0 {
                self.0.push(low & 0x7f);
                return self;
            }
            self.0.push(low | 0x80);
        }
    }

    pub(crate) fn piece(self, piece: &[u8]) -> Self {
        let mut longer = self.number(u64::try_from(piece.len()).unwrap_or(u64::MAX));
        longer.0.extend_from_slice(piece);
        longer
    }

    pub(crate) fn bytes(self) -> Vec<u8> {
        self.0
    }
}
