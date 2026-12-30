//! Why a command on a project was refused, with what the operator can do about it.

use std::error::Error;

use yw_app::AppError;
use yw_app::error::ProjectRefused;
use yw_app::ports::ArchiveError;
use yw_app::use_cases::{ExportError, ImportError, ReopenError, TokensDropped};
use yw_domain::project::Ends;

use crate::commands::Failed;

/// A reason a use case gives, with what the operator can do about it on this command line.
pub(super) trait Advised: Error + 'static {
    /// The commands, options and variables that help; `None` when the reason says all there is.
    fn advice(&self) -> Option<String>;

    /// The reason, followed by the advice when there is some.
    fn sentence(&self) -> String {
        match self.advice() {
            Some(advice) => format!("{self}; {advice}"),
            None => self.to_string(),
        }
    }
}

impl Advised for AppError {
    fn advice(&self) -> Option<String> {
        if let Self::Project(ProjectRefused::InUse { slug }) = self {
            return Some(format!(
                "run yw-server admin project delete {slug} first, which leaves {} days to keep it",
                Ends::LASTS.whole_days()
            ));
        }
        None
    }
}

impl Advised for ArchiveError {
    fn advice(&self) -> Option<String> {
        match self {
            Self::NotAnExport(_) => Some(
                "yw-server admin project export writes one, and a snapshot is restored with yw-server restore"
                    .to_owned(),
            ),
            Self::TargetExists(_)
            | Self::NoFile(_)
            | Self::Newer(_)
            | Self::Unclassified { .. }
            | Self::Io(..)
            | Self::Store(..) => None,
        }
    }
}

impl Advised for ExportError {
    fn advice(&self) -> Option<String> {
        match self {
            Self::Archive(error) => error.advice(),
            Self::StillMoved { slug, .. } => {
                Some(format!("run yw-server admin project reopen {slug}"))
            }
            // Another server may serve it, from a file of an earlier export.
            Self::MovedBefore { slug, .. } => Some(format!(
                "export it again, or, only when no server imported any file of it, make it writable with yw-server admin project reopen {slug}"
            )),
            Self::Ends(slug) => Some(format!("yw-server admin project keep {slug} takes it back")),
            Self::NoProject(_)
            | Self::BeingErased(_)
            | Self::Unsent { .. }
            | Self::PassRunning { .. }
            | Self::Overtaken
            | Self::Store(_) => None,
        }
    }
}

impl Advised for ImportError {
    fn advice(&self) -> Option<String> {
        match self {
            Self::Archive(error) => error.advice(),
            Self::SlugTaken { .. } => Some("import it under another name with --as".to_owned()),
            Self::WrongKey => Some(
                "give --source-key the key file that server used, or, when its key was changed after the tokens were stored, leave --source-key out and have the members store their tokens again"
                    .to_owned(),
            ),
            Self::AlreadyHere { .. } | Self::Seal(_) | Self::Store(_) => None,
        }
    }
}

impl Advised for ReopenError {
    fn advice(&self) -> Option<String> {
        match self {
            Self::BeingErased(_) => Some(
                "keep the file it was exported to, which is the only whole copy unless another server imported it"
                    .to_owned(),
            ),
            Self::NoProject(_) | Self::NotMoved(_) | Self::Store(_) => None,
        }
    }
}

impl Advised for TokensDropped {
    fn advice(&self) -> Option<String> {
        let named_by = match self {
            Self::NoSourceKey | Self::OtherKey => "--source-key names the file of that key",
            Self::NoKeyHere => "YW_TOKEN_KEY_FILE names the file of its key",
            Self::NoKeys => {
                "--source-key names the file of the first, and YW_TOKEN_KEY_FILE that of the second"
            }
        };
        Some(named_by.to_owned())
    }
}

/// The refusal of a command: its sentence for the operator. One that another failure lies under
/// is logged as `failed` with all of its causes, since the sentence does not name each of them.
pub(super) fn refused(error: &impl Advised, failed: &str) -> Failed {
    if error.source().is_some() {
        tracing::error!(cause = ?error, "{failed}");
    }
    Failed::Refused(error.sentence())
}

#[cfg(test)]
mod tests {
    use std::io;

    use yw_app::ports::StoreError;
    use yw_domain::project::ProjectSlug;

    use super::*;

    /// What standard error says of a command refused with `error`.
    fn said(error: &impl Advised) -> String {
        match refused(error, "the command failed") {
            Failed::Refused(sentence) | Failed::Config(sentence) => sentence,
        }
    }

    fn assert_names(sentence: &str, parts: &[&str]) {
        for part in parts {
            assert!(sentence.contains(part), "'{part}' is not in: {sentence}");
        }
    }

    #[test]
    fn a_failed_export_of_a_project_left_frozen_names_the_command_that_reopens_it() {
        let slug = ProjectSlug::parse("widgets").unwrap();
        let failed = || {
            let full = io::Error::other("no space left on device");
            Box::new(ExportError::Archive(ArchiveError::Io(
                "widgets.yw".into(),
                full,
            )))
        };
        let reopen = "yw-server admin project reopen widgets";
        let froze = ExportError::StillMoved {
            slug: slug.clone(),
            failed: failed(),
            kept: StoreError::Backend("the disk is full".into()),
        };
        assert_names(&said(&froze), &[reopen]);
        let before = ExportError::MovedBefore {
            slug,
            failed: failed(),
        };
        assert_names(
            &said(&before),
            &["export it again", "only when no server imported", reopen],
        );
    }

    #[test]
    fn a_project_being_erased_is_not_reopened_and_the_file_of_its_export_is_to_be_kept() {
        let slug = ProjectSlug::parse("widgets").unwrap();
        assert_names(
            &said(&ReopenError::BeingErased(slug)),
            &[
                "'widgets' is being erased",
                "keep the file it was exported to",
            ],
        );
    }

    #[test]
    fn a_key_that_opens_no_token_is_refused_with_the_option_that_gives_another() {
        assert_names(
            &said(&ImportError::WrongKey),
            &["give --source-key", "leave --source-key out"],
        );
    }

    #[test]
    fn tokens_dropped_for_want_of_a_key_here_are_said_to_be_with_the_variable_that_names_it() {
        assert_names(&TokensDropped::NoKeyHere.sentence(), &["YW_TOKEN_KEY_FILE"]);
        assert_names(
            &TokensDropped::NoKeys.sentence(),
            &["--source-key", "YW_TOKEN_KEY_FILE"],
        );
    }
}
