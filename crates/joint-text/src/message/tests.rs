use super::*;

#[test]
fn a_message_lies_as_the_libraries_of_yjs_write_it() {
    for (message, bytes) in [
        (Message::AskMissing(vec![5]), vec![0xac, 2, 0, 0, 1, 5]),
        (Message::Missing(vec![5, 6]), vec![0xac, 2, 0, 1, 2, 5, 6]),
        (Message::Change(vec![]), vec![0xac, 2, 0, 2, 0]),
        (Message::Presence(vec![7]), vec![0xac, 2, 1, 1, 7]),
        (Message::AskPresence, vec![0xac, 2, 3]),
    ] {
        assert_eq!(message.bytes(300), bytes);
        assert_eq!(Message::read(&bytes), Ok((300, message)));
    }
}

#[test]
fn what_is_no_message_is_refused() {
    for bytes in [
        &[][..],
        &[1],
        &[1, 2, 1, 7],
        &[1, 0, 3, 0],
        &[1, 0, 2, 9, 1],
        &[1, 3, 0],
        &[0xff, 0xff, 0xff, 0xff, 0x7f, 3],
    ] {
        assert_eq!(Message::read(bytes), Err(Malformed), "{bytes:?}");
    }
}
