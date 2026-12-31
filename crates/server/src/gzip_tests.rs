use std::io::Write;

use flate2::Compression;
use flate2::write::GzEncoder;

use crate::gzip::{Refused, unpack};

const MOST: usize = 100;

fn packed(length: usize) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&vec![7; length]).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn a_member_unpacks_to_as_many_bytes_as_it_may_hold_and_to_none_more() {
    assert_eq!(unpack(&packed(MOST), MOST), Ok(vec![7; MOST]));
    assert_eq!(unpack(&packed(MOST + 1), MOST), Err(Refused::TooLarge));
}

#[test]
fn a_member_that_was_cut_off_is_refused() {
    let whole = packed(MOST);
    let cut = whole.split_last().unwrap().1;
    assert_eq!(unpack(cut, MOST), Err(Refused::NoMember));
}
