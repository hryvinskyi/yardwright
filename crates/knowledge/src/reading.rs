//! Reading what a note says.

use yw_app::AppError;
use yw_app::ports::StoreError;
use yw_app::use_cases::OpenKnowledge;
use yw_domain::document::Document;

/// What the note says in its latest version; `None`, and a line in the log, when that is damaged. One such note
/// holds up no other.
pub(crate) async fn said(
    open: &mut OpenKnowledge,
    document: &Document,
) -> Result<Option<String>, AppError> {
    match open.text(document).await {
        Ok(text) => Ok(Some(text)),
        Err(AppError::Store(error @ StoreError::Corrupt { .. })) => {
            tracing::error!(project = %open.project(), document = %document.id, error = %error, "a note cannot be read, and is left out of what is found");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}
