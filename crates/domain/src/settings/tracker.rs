//! The outside tracker a project writes its items to (`[tracker]`): the board, the repositories
//! issues go to, the member it is read as, when items are published, the columns and fields the
//! board is written with, and when an issue closes.

use thiserror::Error;

use super::document::{
    BoardDocument, CloseDocument, ColumnsDocument, FieldsDocument, PublishDocument, TrackerDocument,
};
use super::{SettingsDocument, SettingsError};
use crate::handle::Handle;
use crate::item::{ExternalRef, Severity, Stage};
use crate::member::ExternalLogin;
use crate::repo::{RemoteUrl, RepoId};
use crate::tracker::{
    BoardFieldName, ColumnName, Publication, TrackerRepo, TrackerValueError, is_github_account,
};

/// The only kind of tracker yw writes to.
const GITHUB: &str = "github";

/// The host of the repositories a GitHub tracker opens issues in.
const GITHUB_HOST: &str = "github.com";

/// Why a `[tracker]` table is refused. Each message names the key at fault.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TrackerSettingsError {
    /// `kind` is not `github`.
    #[error("tracker.kind: '{text}' is not a tracker yw writes to; it writes to 'github'")]
    Kind {
        /// The kind as written.
        text: String,
    },
    /// The board's owner is not a GitHub account name.
    #[error("tracker.board.owner: '{text}' is not a GitHub account name")]
    BoardOwner {
        /// The owner as written.
        text: String,
    },
    /// The board's number is 0.
    #[error("tracker.board.number is the board's number, 1 or more")]
    BoardNumber,
    /// The board's owner type is neither `organization` nor `user`.
    #[error("tracker.board.owner_type: '{text}' is neither 'organization' nor 'user'")]
    BoardOwnerType {
        /// The type as written.
        text: String,
    },
    /// `repos` is empty.
    #[error("tracker.repos names no repository")]
    NoRepos,
    /// A repository is not one the project lists on GitHub.
    #[error(
        "tracker.repos: '{text}' is not a GitHub repository this project lists, written owner/name"
    )]
    Repo {
        /// The repository as written.
        text: String,
    },
    /// A repository is named twice.
    #[error("tracker.repos names '{repo}' twice")]
    DuplicateRepo {
        /// The repository.
        repo: TrackerRepo,
    },
    /// The default repository is not one of `repos`.
    #[error("tracker.default_repo: '{text}' is not one of tracker.repos")]
    DefaultRepo {
        /// The repository as written.
        text: String,
    },
    /// The reader is not a handle.
    #[error("tracker.reader: '{text}' is not a member's handle")]
    Reader {
        /// The reader as written.
        text: String,
    },
    /// `publish.when` is neither value it takes.
    #[error("tracker.publish.when: '{text}' is neither 'claimed_or_severity' nor 'always'")]
    PublishWhen {
        /// The value as written.
        text: String,
    },
    /// `publish.min_severity` is not a severity.
    #[error("tracker.publish.min_severity: '{text}' is not one of S1, S2, S3, S4")]
    MinSeverity {
        /// The value as written.
        text: String,
    },
    /// A column is `Done`.
    #[error(
        "tracker.columns.{key}: yw never writes the column 'Done'; closing an issue moves its row there"
    )]
    DoneColumn {
        /// The stage whose column it is.
        key: &'static str,
    },
    /// A column breaks the shape of a name.
    #[error(
        "tracker.columns.{key}: '{text}' is not 1 to 100 characters with no control characters and no spaces at either end"
    )]
    Column {
        /// The stage whose column it is.
        key: &'static str,
        /// The column as written.
        text: String,
    },
    /// A field breaks the shape of a name.
    #[error(
        "tracker.fields.{key}: '{text}' is not 1 to 100 characters with no control characters and no spaces at either end"
    )]
    Field {
        /// The item field it is written from.
        key: &'static str,
        /// The field as written.
        text: String,
    },
    /// `close.on` is neither value it takes.
    #[error("tracker.close.on: '{text}' is neither 'completion' nor 'evidence'")]
    CloseOn {
        /// The value as written.
        text: String,
    },
}

/// Whether a board belongs to an organization or to a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardOwnerType {
    /// An organization's board.
    Organization,
    /// A user's board.
    User,
}

impl BoardOwnerType {
    const ALL: [Self; 2] = [Self::Organization, Self::User];

    /// The name it is written by.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Organization => "organization",
            Self::User => "user",
        }
    }
}

/// The board items are shown on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    /// The account that owns it.
    pub owner: ExternalLogin,
    /// Its number within that account.
    pub number: u64,
    /// The kind of account that owns it.
    pub owner_type: BoardOwnerType,
}

/// A repository issues are opened in, and the listed repository it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedRepo {
    /// The repository on GitHub.
    pub repo: TrackerRepo,
    /// The project's repository whose remote it is.
    pub id: RepoId,
}

/// When items are published.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishWhen {
    /// When claimed, or once at least as severe as the minimum.
    ClaimedOrSeverity,
    /// Every item, as it is created.
    Always,
}

impl PublishWhen {
    const ALL: [Self; 2] = [Self::ClaimedOrSeverity, Self::Always];

    /// The name it is written by.
    pub const fn key(self) -> &'static str {
        match self {
            Self::ClaimedOrSeverity => "claimed_or_severity",
            Self::Always => "always",
        }
    }
}

/// The rule that publishes items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishRule {
    /// When.
    pub when: PublishWhen,
    /// The least severity published before an item is claimed.
    pub min_severity: Severity,
}

/// The board column of each stage an open item can be at; a stage with none leaves the column
/// as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Columns {
    /// The column of an open item.
    pub published: Option<ColumnName>,
    /// The column of a claimed item.
    pub claimed: Option<ColumnName>,
    /// The column of an item in review.
    pub in_review: Option<ColumnName>,
    /// The column of an item ready for QA.
    pub ready_for_qa: Option<ColumnName>,
}

impl Columns {
    /// The column of an item at `stage`, when the project maps one. A closed item has none:
    /// closing its issue moves its row.
    pub const fn of(&self, stage: Stage) -> Option<&ColumnName> {
        match stage {
            Stage::Open => self.published.as_ref(),
            Stage::Claimed => self.claimed.as_ref(),
            Stage::InReview => self.in_review.as_ref(),
            Stage::ReadyForQa => self.ready_for_qa.as_ref(),
            Stage::Closed => None,
        }
    }
}

/// The board field each item field is written to; a field with none is not written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MappedFields {
    /// The field of an item's severity.
    pub severity: Option<BoardFieldName>,
    /// The field of an item's module.
    pub module: Option<BoardFieldName>,
    /// The field of an item's environment.
    pub environment: Option<BoardFieldName>,
    /// The field of an item's work type.
    pub work_type: Option<BoardFieldName>,
}

/// When an item's issue closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseOn {
    /// When its work completes, and when evidence is given.
    Completion,
    /// Only when evidence is given.
    Evidence,
}

impl CloseOn {
    const ALL: [Self; 2] = [Self::Completion, Self::Evidence];

    /// The name it is written by.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Completion => "completion",
            Self::Evidence => "evidence",
        }
    }
}

/// A project's validated `[tracker]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackerSettings {
    board: Board,
    repos: Vec<TrackedRepo>,
    default_repo: TrackerRepo,
    reader: Handle,
    publish: PublishRule,
    columns: Columns,
    fields: MappedFields,
    close_on: CloseOn,
}

/// The least severity published before an item is claimed, unless the table says otherwise.
const DEFAULT_MIN_SEVERITY: Severity = Severity::S3;

impl TrackerSettings {
    /// The `[tracker]` table of `document`, validated against the repositories it lists, without
    /// the checks of the rest of the document: for code that reads settings the project already
    /// stored.
    ///
    /// # Errors
    /// [`SettingsError::Tracker`] naming the key at fault.
    pub fn from_document(document: &SettingsDocument) -> Result<Option<Self>, SettingsError> {
        let listed: Vec<(RepoId, Option<RemoteUrl>)> = document
            .repos
            .iter()
            .filter_map(|repo| {
                let id = RepoId::parse(&repo.id).ok()?;
                Some((id, RemoteUrl::parse(&repo.remote).ok()))
            })
            .collect();
        parse_tracker(document.tracker.as_ref(), &listed).map_err(SettingsError::Tracker)
    }

    /// The board.
    pub const fn board(&self) -> &Board {
        &self.board
    }

    /// The repositories issues are opened in, in the order written.
    pub fn repos(&self) -> &[TrackedRepo] {
        &self.repos
    }

    /// The repository an item that names no tracked one gets its issue in.
    pub const fn default_repo(&self) -> &TrackerRepo {
        &self.default_repo
    }

    /// The member whose token reads the tracker and writes what nobody's change asked for.
    pub const fn reader(&self) -> &Handle {
        &self.reader
    }

    /// When items are published.
    pub const fn publish(&self) -> &PublishRule {
        &self.publish
    }

    /// The column of each stage.
    pub const fn columns(&self) -> &Columns {
        &self.columns
    }

    /// The board field of each item field.
    pub const fn fields(&self) -> &MappedFields {
        &self.fields
    }

    /// When an issue closes.
    pub const fn close_on(&self) -> CloseOn {
        self.close_on
    }

    /// What an item's reference says about its issue: none, an issue of a tracked repository, or
    /// something yw does not write to.
    pub fn publication(&self, reference: Option<&ExternalRef>) -> Publication {
        match reference {
            None => Publication::Unpublished,
            Some(reference)
                if self
                    .repos
                    .iter()
                    .any(|tracked| tracked.repo.names(reference)) =>
            {
                Publication::Published(reference.clone())
            }
            Some(reference) => Publication::Untracked(reference.clone()),
        }
    }

    /// The table written back as it parses.
    pub(super) fn to_document(&self) -> TrackerDocument {
        let text = |value: &Option<ColumnName>| value.as_ref().map(|name| name.as_str().to_owned());
        let field =
            |value: &Option<BoardFieldName>| value.as_ref().map(|name| name.as_str().to_owned());
        TrackerDocument {
            kind: GITHUB.to_owned(),
            board: BoardDocument {
                owner: self.board.owner.as_str().to_owned(),
                number: self.board.number,
                owner_type: self.board.owner_type.key().to_owned(),
            },
            repos: self
                .repos
                .iter()
                .map(|tracked| tracked.repo.as_str().to_owned())
                .collect(),
            default_repo: self.default_repo.as_str().to_owned(),
            reader: self.reader.as_str().to_owned(),
            publish: PublishDocument {
                when: Some(self.publish.when.key().to_owned()),
                min_severity: Some(self.publish.min_severity.as_str().to_owned()),
            },
            columns: ColumnsDocument {
                published: text(&self.columns.published),
                claimed: text(&self.columns.claimed),
                in_review: text(&self.columns.in_review),
                ready_for_qa: text(&self.columns.ready_for_qa),
            },
            fields: FieldsDocument {
                severity: field(&self.fields.severity),
                module: field(&self.fields.module),
                environment: field(&self.fields.environment),
                work_type: field(&self.fields.work_type),
            },
            close: CloseDocument {
                on: Some(self.close_on.key().to_owned()),
            },
        }
    }
}

/// Validates a `[tracker]` table against the repositories the project lists (their ids and, when
/// they parse, their remotes): `kind` is `github`; the board's owner is a GitHub account name,
/// its number 1 or more, its owner type `organization` or `user`; `repos` names at least one
/// repository, each once, each the remote of a listed repository on github.com; `default_repo` is
/// one of them; `reader` is a handle; `publish.when` is `claimed_or_severity` (the default) or
/// `always`, and `publish.min_severity` a severity (`S3` by default); every column and field is a
/// name, and no column is `Done`; `close.on` is `completion` (the default) or `evidence`.
pub(super) fn parse_tracker(
    document: Option<&TrackerDocument>,
    listed: &[(RepoId, Option<RemoteUrl>)],
) -> Result<Option<TrackerSettings>, TrackerSettingsError> {
    let Some(document) = document else {
        return Ok(None);
    };
    if document.kind != GITHUB {
        return Err(TrackerSettingsError::Kind {
            text: document.kind.clone(),
        });
    }
    let board = parse_board(&document.board)?;
    let repos = parse_repos(&document.repos, listed)?;
    let default_repo = TrackerRepo::parse(&document.default_repo)
        .ok()
        .filter(|repo| repos.iter().any(|tracked| tracked.repo == *repo))
        .ok_or_else(|| TrackerSettingsError::DefaultRepo {
            text: document.default_repo.clone(),
        })?;
    let reader = Handle::parse(&document.reader).map_err(|_| TrackerSettingsError::Reader {
        text: document.reader.clone(),
    })?;
    Ok(Some(TrackerSettings {
        board,
        repos,
        default_repo,
        reader,
        publish: parse_publish(&document.publish)?,
        columns: parse_columns(&document.columns)?,
        fields: parse_fields(&document.fields)?,
        close_on: parse_keyed(document.close.on.as_deref(), &CloseOn::ALL, CloseOn::key)
            .map_err(|text| TrackerSettingsError::CloseOn { text })?
            .unwrap_or(CloseOn::Completion),
    }))
}

/// The value of `all` written `text`, `None` when nothing is written, or the text as written when
/// it is none of them.
fn parse_keyed<T: Copy>(
    text: Option<&str>,
    all: &[T],
    key: fn(T) -> &'static str,
) -> Result<Option<T>, String> {
    text.map(|text| {
        all.iter()
            .copied()
            .find(|value| key(*value) == text)
            .ok_or_else(|| text.to_owned())
    })
    .transpose()
}

fn parse_board(document: &BoardDocument) -> Result<Board, TrackerSettingsError> {
    let owner = Some(document.owner.as_str())
        .filter(|text| is_github_account(text))
        .and_then(|text| ExternalLogin::parse(text).ok())
        .ok_or_else(|| TrackerSettingsError::BoardOwner {
            text: document.owner.clone(),
        })?;
    if document.number == 0 {
        return Err(TrackerSettingsError::BoardNumber);
    }
    let owner_type = parse_keyed(
        Some(&document.owner_type),
        &BoardOwnerType::ALL,
        BoardOwnerType::key,
    )
    .map_err(|text| TrackerSettingsError::BoardOwnerType { text })?
    .ok_or_else(|| TrackerSettingsError::BoardOwnerType {
        text: document.owner_type.clone(),
    })?;
    Ok(Board {
        owner,
        number: document.number,
        owner_type,
    })
}

fn parse_repos(
    written: &[String],
    listed: &[(RepoId, Option<RemoteUrl>)],
) -> Result<Vec<TrackedRepo>, TrackerSettingsError> {
    if written.is_empty() {
        return Err(TrackerSettingsError::NoRepos);
    }
    let mut repos: Vec<TrackedRepo> = Vec::with_capacity(written.len());
    for text in written {
        let refused = || TrackerSettingsError::Repo { text: text.clone() };
        let repo = TrackerRepo::parse(text).map_err(|_| refused())?;
        let id = listed
            .iter()
            .find(|(_, remote)| {
                remote.as_ref().is_some_and(|remote| {
                    remote.host() == GITHUB_HOST
                        && remote.path().eq_ignore_ascii_case(repo.as_str())
                })
            })
            .map(|(id, _)| id.clone())
            .ok_or_else(refused)?;
        if repos.iter().any(|tracked| tracked.repo == repo) {
            return Err(TrackerSettingsError::DuplicateRepo { repo });
        }
        repos.push(TrackedRepo { repo, id });
    }
    Ok(repos)
}

fn parse_publish(document: &PublishDocument) -> Result<PublishRule, TrackerSettingsError> {
    let when = parse_keyed(
        document.when.as_deref(),
        &PublishWhen::ALL,
        PublishWhen::key,
    )
    .map_err(|text| TrackerSettingsError::PublishWhen { text })?
    .unwrap_or(PublishWhen::ClaimedOrSeverity);
    let min_severity = document
        .min_severity
        .as_deref()
        .map(|text| {
            Severity::parse(text).map_err(|_| TrackerSettingsError::MinSeverity {
                text: text.to_owned(),
            })
        })
        .transpose()?
        .unwrap_or(DEFAULT_MIN_SEVERITY);
    Ok(PublishRule { when, min_severity })
}

fn parse_columns(document: &ColumnsDocument) -> Result<Columns, TrackerSettingsError> {
    let column = |key: &'static str, text: &Option<String>| {
        text.as_deref()
            .map(|text| {
                ColumnName::parse(text).map_err(|error| {
                    if error == TrackerValueError::DoneColumn {
                        return TrackerSettingsError::DoneColumn { key };
                    }
                    let text = text.to_owned();
                    TrackerSettingsError::Column { key, text }
                })
            })
            .transpose()
    };
    Ok(Columns {
        published: column("published", &document.published)?,
        claimed: column("claimed", &document.claimed)?,
        in_review: column("in_review", &document.in_review)?,
        ready_for_qa: column("ready_for_qa", &document.ready_for_qa)?,
    })
}

fn parse_fields(document: &FieldsDocument) -> Result<MappedFields, TrackerSettingsError> {
    let field = |key: &'static str, text: &Option<String>| {
        text.as_deref()
            .map(|text| {
                BoardFieldName::parse(text).map_err(|_| TrackerSettingsError::Field {
                    key,
                    text: text.to_owned(),
                })
            })
            .transpose()
    };
    Ok(MappedFields {
        severity: field("severity", &document.severity)?,
        module: field("module", &document.module)?,
        environment: field("environment", &document.environment)?,
        work_type: field("work_type", &document.work_type)?,
    })
}
