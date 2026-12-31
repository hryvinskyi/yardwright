//! Names that stand in a file where nothing says what they mean.

use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::{GraphReader, SourceFile};

use crate::error::EngineError;
use crate::lookups::Lookups;

/// Whether nothing reads the language of a file, so that only the words in it are known.
pub(crate) fn is_unread(file: &SourceFile) -> bool {
    file.language == Language::text()
}

/// Why nobody knows what a name means that stands in a file of a language that is read, where no
/// reference covers it. A program outside may have failed to read that very file.
pub(crate) fn unexplained<R: GraphReader + ?Sized>(
    lookups: &Lookups<'_, R>,
    name: &str,
    path: RelativePath,
) -> Result<Gap, EngineError> {
    let hiding = lookups.hiding_gaps(Some(&path))?;
    let failed = |gap: &Gap| gap.reason == GapReason::AdapterFailed;
    Ok(match hiding.into_iter().find(failed) {
        Some(gap) => Gap {
            path: Some(path),
            ..gap
        },
        None => uncovered(name, path),
    })
}

/// A name that stands in a file that was read, where no reference covers it.
pub(crate) fn uncovered(name: &str, path: RelativePath) -> Gap {
    Gap {
        path: Some(path),
        detail: Some(format!("{name} stands here where no reference covers it")),
        ..Gap::new(GapReason::UnresolvedName)
    }
}

/// A name that stands in a file whose language nothing reads.
pub(crate) fn unread<R: GraphReader + ?Sized>(
    lookups: &Lookups<'_, R>,
    name: &str,
    path: RelativePath,
) -> Result<Gap, EngineError> {
    let read = what_is_read(lookups, &path)?;
    Ok(Gap {
        path: Some(path),
        detail: Some(format!("{name} stands here, and {read}")),
        ..Gap::new(GapReason::UnknownLanguage)
    })
}

/// That files may hold any name, because their words are not known here; none when all are known.
pub(crate) fn unknown_words<R: GraphReader + ?Sized>(
    lookups: &Lookups<'_, R>,
) -> Result<Option<Gap>, EngineError> {
    let detail = match lookups.wordless()? {
        0 => return Ok(None),
        1 => "nothing was read of 1 file but its words, and they are known only where it was read"
            .to_owned(),
        files => format!(
            "nothing was read of {files} files but their words, and they are known only where the files \
             were read"
        ),
    };
    Ok(Some(Gap {
        detail: Some(detail),
        ..Gap::new(GapReason::TextUnavailable)
    }))
}

/// A file whose language nothing reads, whatever stands in it.
pub(crate) fn unread_file<R: GraphReader + ?Sized>(
    lookups: &Lookups<'_, R>,
    path: RelativePath,
) -> Result<Gap, EngineError> {
    let read = what_is_read(lookups, &path)?;
    Ok(Gap {
        path: Some(path),
        detail: Some(read.to_owned()),
        ..Gap::new(GapReason::UnknownLanguage)
    })
}

/// What is known of a file whose language nothing reads. It may be a document of an interface.
fn what_is_read<R: GraphReader + ?Sized>(
    lookups: &Lookups<'_, R>,
    path: &RelativePath,
) -> Result<&'static str, EngineError> {
    let is_document =
        lookups.describes_operations(path)? || lookups.unread_documents()?.contains_key(path);
    Ok(if is_document {
        "of this document only the operations are read"
    } else {
        "nothing reads the file"
    })
}
