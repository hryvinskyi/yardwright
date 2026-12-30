//! Names that stand in a file where nothing says what they mean.

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::SourceFile;

/// Whether nothing reads the language of a file, so that only the words in it are known.
pub(crate) fn is_unread(file: &SourceFile) -> bool {
    file.language == Language::text()
}

/// A name that stands in a file that was read, where no reference covers it.
pub(crate) fn uncovered(name: &str, path: RelativePath) -> Gap {
    Gap {
        path: Some(path),
        detail: Some(format!("{name} stands here where no reference covers it")),
        ..Gap::new(GapReason::UnresolvedName)
    }
}

/// A name that stands in a file that nothing reads.
pub(crate) fn unread(name: &str, path: RelativePath) -> Gap {
    Gap {
        path: Some(path),
        detail: Some(format!("{name} stands here, and nothing reads the file")),
        ..Gap::new(GapReason::UnknownLanguage)
    }
}

/// A file that nothing reads, whatever stands in it.
pub(crate) fn unread_file(path: RelativePath) -> Gap {
    Gap {
        path: Some(path),
        detail: Some("nothing reads the file".to_owned()),
        ..Gap::new(GapReason::UnknownLanguage)
    }
}
