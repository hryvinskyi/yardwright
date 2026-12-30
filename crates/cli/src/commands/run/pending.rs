//! Structured publication diagnostics with read compatibility for older journals.

use serde::{Deserialize, Serialize};
use yw_run::ForgeError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(in crate::commands::run) enum PublicationPending {
    Notice(PendingNotice),
    Legacy(String),
}

impl PublicationPending {
    pub(in crate::commands::run) fn from_message(message: &str) -> Self {
        Self::Notice(PendingNotice::from_message(message))
    }

    pub(in crate::commands::run) fn notice(&self) -> PendingNotice {
        match self {
            Self::Notice(notice) => *notice,
            Self::Legacy(message) => PendingNotice::from_message(message),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::commands::run) enum PendingCode {
    PublicationIncomplete,
    StatusRead,
    ForgeRetry,
    ForgeRefused,
    CreateUncertain,
    HandoffInterrupted,
    MergeReportPending,
    SettlementIncomplete,
    LegacyEvidenceMissing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::commands::run) struct PendingNotice {
    pub code: PendingCode,
    pub http_status: Option<u16>,
    pub retry_after_seconds: Option<u64>,
}

impl PendingNotice {
    pub(in crate::commands::run) const fn new(code: PendingCode) -> Self {
        Self {
            code,
            http_status: None,
            retry_after_seconds: None,
        }
    }

    pub(in crate::commands::run) fn forge(error: &ForgeError, fallback: PendingCode) -> Self {
        match error {
            ForgeError::RetryAfter { status, seconds } => Self {
                code: PendingCode::ForgeRetry,
                http_status: *status,
                retry_after_seconds: Some(*seconds),
            },
            ForgeError::CreateRefused {
                status,
                retry_after,
            } => Self {
                code: PendingCode::ForgeRefused,
                http_status: Some(*status),
                retry_after_seconds: *retry_after,
            },
            ForgeError::Refused { said, .. } => {
                let mut notice = Self::from_message(said);
                if notice.code == PendingCode::PublicationIncomplete {
                    notice.code = fallback;
                }
                notice
            }
            ForgeError::NotRun { .. }
            | ForgeError::OutOfTime(_)
            | ForgeError::NotDispatched(_)
            | ForgeError::Retargeted { .. }
            | ForgeError::Unreadable { .. } => Self::new(fallback),
        }
    }

    fn from_message(message: &str) -> Self {
        if message == "the pull request status could not be read" {
            return Self::new(PendingCode::StatusRead);
        }
        if let Some((_, seconds)) = message.split_once("retry after at least ")
            && let Some(seconds) = seconds
                .strip_suffix(" seconds")
                .and_then(|seconds| seconds.parse().ok())
        {
            return Self {
                code: PendingCode::ForgeRetry,
                http_status: None,
                retry_after_seconds: Some(seconds),
            };
        }
        if let Some((_, reply)) = message.split_once("GitHub returned HTTP ")
            && let Some((status, _)) = reply.split_at_checked(3)
            && let Some(status) = status
                .parse()
                .ok()
                .filter(|status| (400..=599).contains(status))
        {
            return Self {
                code: PendingCode::ForgeRefused,
                http_status: Some(status),
                retry_after_seconds: None,
            };
        }
        if message.starts_with("creation is uncertain") {
            return Self::new(PendingCode::CreateUncertain);
        }
        Self::new(PendingCode::PublicationIncomplete)
    }
}
