//! Numbers in few bytes: seven bits to a byte, the lowest first, the highest bit set in all bytes of a
//! number but its last.

use yw_code_model::facts::LocalId;

/// Writes a number behind the bytes.
pub(crate) fn write(mut number: u32, bytes: &mut Vec<u8>) {
    loop {
        let [low, ..] = number.to_le_bytes();
        number >>= 7;
        if number == 0 {
            bytes.push(low & 0x7f);
            return;
        }
        bytes.push(low | 0x80);
    }
}

/// The number that the bytes begin with, and the bytes behind it; none when they begin with no number.
pub(crate) fn read(bytes: &[u8]) -> Option<(u32, &[u8])> {
    let mut number = 0_u32;
    let mut rest = bytes;
    for shift in (0..u32::BITS).step_by(7) {
        let (byte, behind) = rest.split_first()?;
        rest = behind;
        let bits = u32::from(byte & 0x7f);
        // Bits that do not fit are none of a number.
        number |= bits.checked_shl(shift).filter(|set| set >> shift == bits)?;
        if byte & 0x80 == 0 {
            return Some((number, rest));
        }
    }
    None
}

/// Ascending ids, each as its distance from the one before it.
pub(crate) fn of_ids(ids: &[LocalId]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(ids.len());
    let mut last = 0;
    for LocalId(id) in ids {
        write(id.saturating_sub(last), &mut bytes);
        last = *id;
    }
    bytes
}

/// The ids again; none when the bytes are no ids.
pub(crate) fn ids(mut bytes: &[u8]) -> Option<Vec<LocalId>> {
    let mut ids = Vec::with_capacity(bytes.len());
    let mut last = 0_u32;
    while !bytes.is_empty() {
        let (distance, rest) = read(bytes)?;
        last = last.checked_add(distance)?;
        ids.push(LocalId(last));
        bytes = rest;
    }
    Some(ids)
}
