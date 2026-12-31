use super::{MOST_PART_BYTES, Pack, PackRows, PartText, TextPart};
use crate::digest::Digest;

#[test]
fn a_text_is_never_cut_inside_a_letter() {
    // Every letter but the first has two bytes, so the longest part would end inside one.
    let text = format!("a{}", "я".repeat(MOST_PART_BYTES));
    let parts = TextPart::cut(text.as_bytes());
    assert_eq!(parts[0].text.as_bytes().len(), MOST_PART_BYTES - 1);
    assert_eq!(
        TextPart::join(&parts),
        Ok((Digest::of(text.as_bytes()), text.into_bytes()))
    );
}

#[test]
fn an_empty_text_travels_too() {
    let parts = TextPart::cut(b"");
    assert_eq!(parts.len(), 1);
    assert_eq!(TextPart::join(&parts), Ok((Digest::of(b""), Vec::new())));
}

#[test]
fn a_part_fits_into_a_pack_whatever_its_letters_are() {
    // JSON writes this letter with six.
    let parts = TextPart::cut("\u{1}".repeat(MOST_PART_BYTES).as_bytes());
    let pack = Pack {
        place: 0,
        rows: PackRows::Texts(parts),
    };
    assert!(pack.encode().is_ok());
}

#[test]
fn a_text_in_another_encoding_travels_byte_by_byte() {
    // In Latin-1 this is a word with an accent, and the byte begins no letter of UTF-8.
    let mut text = b"caf\xe9 ".repeat(MOST_PART_BYTES / 4);
    text.truncate(MOST_PART_BYTES + 5);
    let parts = TextPart::cut(&text);
    assert_eq!(parts.len(), 2);
    let joined = TextPart::join(&parts);
    assert!(joined == Ok((Digest::of(&text), text)), "another text");
    let pack = Pack {
        place: 0,
        rows: PackRows::Texts(TextPart::cut(b"caf\xe9")),
    };
    let sent = pack.encode().unwrap();
    assert!(
        sent.ends_with("\"part\":0,\"parts\":1,\"bytes\":\"Y2Fm6Q\"}\n"),
        "{sent}"
    );
    assert_eq!(Pack::decode(&sent), Ok(pack));
    // What is UTF-8 stays readable on its way.
    let [part] = &TextPart::cut("café".as_bytes())[..] else {
        panic!("one part")
    };
    assert_eq!(part.text, PartText::Text("café".into()));
}
