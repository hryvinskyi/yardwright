//! The text of the file of the run settings.

use std::fmt;

/// The text of the file. The values of the variables of agents stand in it, and one can be a password: what
/// is printed of it does not show it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct FileText(String);

impl FileText {
    /// The text.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for FileText {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl fmt::Debug for FileText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FileText(hidden)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_printed_of_a_file_does_not_show_what_stands_in_it() {
        let text = FileText::from("environment = { LOG_LEVEL = \"debug\" }".to_owned());
        let printed = format!("{text:?}");
        assert!(!printed.contains("debug"), "{printed}");
    }
}
