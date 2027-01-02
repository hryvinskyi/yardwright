//! In which words a document is closed.

use yw_app::AppError;
use yw_app::error::DocumentRefused;
use yw_app::ports::StoreError;
use yw_app::use_cases::LiveRefused;
use yw_joint_text::{ChangeRefused, Left};

use super::RoomTask;
use crate::live::frames::Closing;

impl RoomTask {
    /// Why a document is not open that could not be read.
    pub(super) fn why(&self, error: &AppError) -> Closing {
        if let AppError::Document(refused) = error {
            let refused = &**refused;
            if matches!(refused, DocumentRefused::Off) {
                return Closing::KnowledgeOff;
            }
            if matches!(refused, DocumentRefused::Removed { .. }) {
                return Closing::DocumentRemoved;
            }
            if matches!(refused, DocumentRefused::NotANote { .. }) {
                return Closing::NotANote;
            }
            if matches!(refused, DocumentRefused::Busy) {
                return Closing::Busy;
            }
        }
        if matches!(error, AppError::NotFound(_)) {
            return Closing::NotFound;
        }
        if matches!(
            error,
            AppError::ProjectMoved { .. } | AppError::ProjectEnds { .. }
        ) {
            return Closing::ProjectClosed;
        }
        if matches!(error, AppError::Store(StoreError::Busy)) {
            return Closing::Busy;
        }
        tracing::error!(project = %self.project, document = %self.id, code = error.code(), error = ?error, "a document could not be opened live");
        Closing::Failed
    }
}

pub(super) const fn why_refused(why: LiveRefused) -> Closing {
    match why {
        LiveRefused::SignedOut => Closing::SignedOut,
        LiveRefused::Off => Closing::KnowledgeOff,
        LiveRefused::ProjectClosed => Closing::ProjectClosed,
        LiveRefused::Removed => Closing::DocumentRemoved,
        LiveRefused::BegunAnew => Closing::BegunAnew,
    }
}

/// Why somebody was sent away, who had got the text already when they are `inside`.
pub(super) const fn why_left(why: Left, is_inside: bool) -> Closing {
    match why {
        Left::Refused(ChangeRefused::Malformed) | Left::Malformed => Closing::Malformed,
        Left::Refused(ChangeRefused::NotText) => Closing::NotText,
        Left::Refused(ChangeRefused::Gap) => Closing::Gap,
        // What they bring is somebody else's, who is here and gives it themself.
        Left::WriterTaken if is_inside => Closing::Gap,
        Left::WriterTaken => Closing::WriterTaken,
        Left::Replaced => Closing::Replaced,
        Left::TooLong => Closing::DocumentTooLarge,
        Left::Busy => Closing::Busy,
        Left::MayNotWrite => Closing::SignedOut,
    }
}
