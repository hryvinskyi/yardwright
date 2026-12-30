use super::{MOST_PART_BYTES, Pack, PackRows, TextPart};
use crate::digest::Digest;

#[test]
fn a_text_is_never_cut_inside_a_letter() {
    // Every letter but the first has two bytes, so the longest part would end inside one.
    let text = format!("a{}", "я".repeat(MOST_PART_BYTES));
    let parts = TextPart::cut(&text);
    assert_eq!(parts[0].text.len(), MOST_PART_BYTES - 1);
    assert_eq!(
        TextPart::join(&parts),
        Ok((Digest::of(text.as_bytes()), text))
    );
}

#[test]
fn an_empty_text_travels_too() {
    let parts = TextPart::cut("");
    assert_eq!(parts.len(), 1);
    assert_eq!(TextPart::join(&parts), Ok((Digest::of(b""), String::new())));
}

#[test]
fn a_part_fits_into_a_pack_whatever_its_letters_are() {
    // JSON writes this letter with six.
    let parts = TextPart::cut(&"\u{1}".repeat(MOST_PART_BYTES));
    let pack = Pack {
        place: 0,
        rows: PackRows::Texts(parts),
    };
    assert!(pack.encode().is_ok());
}
