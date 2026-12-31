//! Words for the command lines that a person is shown and pastes into a shell.

/// `text` as one word of a POSIX shell: in single quotes unless it holds only characters no shell
/// reads specially.
pub fn quoted(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:#@".contains(c));
    if plain && !text.starts_with('#') {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}
