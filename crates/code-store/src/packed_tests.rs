use super::packed::{pack, unpack};

#[test]
fn a_text_is_unpacked_only_when_it_is_whole_and_no_longer_than_it_may_be() {
    let text = "send ".repeat(1000);
    let packed = pack(text.as_bytes()).unwrap();
    assert!(packed.len() * 10 < text.len());
    assert_eq!(unpack(&packed, text.len()).unwrap(), text);
    assert!(unpack(&packed, text.len() - 1).is_err());
    let (half, _) = packed.split_at(packed.len() / 2);
    assert!(unpack(half, text.len()).is_err());
}
