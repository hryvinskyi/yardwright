//! What a request names and is not there, and what is there already.

use thiserror::Error;

use yw_domain::handle::Handle;
use yw_domain::ids::{
    ActionId, ConflictId, FileId, GrantId, InvitationId, ItemId, MessageId, NoteId, ProposalId,
    RunAskId, RunOrderId, SessionId, SetupAskId, ThreadId, VersionId,
};
use yw_domain::item::SendingKey;
use yw_domain::label::LabelName;
use yw_domain::member::ExternalLogin;
use yw_domain::project::ProjectSlug;
use yw_domain::proposal::CandidateStart;
use yw_domain::run::RunKey;
use yw_domain::run::view::PictureDigest;
use yw_domain::saved_text::TextName;

use crate::records::DocumentAt;
use crate::token::TokenPrefix;

/// What a request named that does not exist in the caller's project. A record of another project is
/// reported the same way, so the answer never confirms that it exists.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Missing {
    /// No such work item.
    #[error("there is no work item {0}")]
    Item(ItemId),
    /// No such note on the item asked for.
    #[error("there is no note {0} on the item")]
    Note(NoteId),
    /// No such file on the item asked for, or one the caller is not told of.
    #[error("there is no file {0} on the item")]
    File(FileId),
    /// No current run question owned by the caller.
    #[error("there is no current run question at that turn")]
    RunQuestion,
    /// No run of that key belonging to the caller.
    #[error("there is no run {0} of yours")]
    Run(RunKey),
    /// No such picture of a run, or one the caller is not told of.
    #[error("there is no picture {0} of that run")]
    RunPicture(PictureDigest),
    /// No such picture among those the caller added for the agent of a run of theirs.
    #[error("there is no picture '{0}' for the agent of that run")]
    WordPicture(SendingKey),
    /// No text of that name saved by the caller.
    #[error("you have no saved text '{0}'")]
    SavedText(TextName),
    /// No label of that name in the project.
    #[error("the project has no label '{0}'")]
    Label(LabelName),
    /// Nothing of that id the caller asked of a machine of theirs.
    #[error("there is no run order {0} of yours")]
    RunOrder(RunOrderId),
    /// Nothing of that id the caller asked of the machine of a run of theirs, or no longer.
    #[error(
        "nothing is asked under {0} of the machine of a run of yours; an ask is kept for a minute"
    )]
    RunAsk(RunAskId),
    /// Nothing of that id the caller asked of a checkout of theirs, or no longer.
    #[error(
        "nothing is asked under {0} of the setup of a machine of yours; an ask is kept for a minute"
    )]
    SetupAsk(SetupAskId),
    /// No such thread, or one the caller may not read.
    #[error("there is no thread {0}")]
    Thread(ThreadId),
    /// No such message, or one in a thread the caller may not read.
    #[error("there is no message {0}")]
    Message(MessageId),
    /// No such grant.
    #[error("there is no grant {0}")]
    Grant(GrantId),
    /// No member of that handle.
    #[error("there is no member '{0}'")]
    Member(Handle),
    /// No invitation of that id.
    #[error("there is no invitation {0}")]
    Invitation(InvitationId),
    /// No proposal of that id.
    #[error("there is no proposal {0} of a candidate")]
    Proposal(ProposalId),
    /// No proposal of a candidate that begins in this way.
    #[error("no candidate that begins with {0} was proposed")]
    Candidate(CandidateStart),
    /// No session of that id belonging to the caller.
    #[error("there is no session {0} of yours; register the session first")]
    Session(SessionId),
    /// No token of that prefix.
    #[error("there is no token starting with {0}")]
    Token(TokenPrefix),
    /// No project of that slug.
    #[error("there is no project '{0}'")]
    Project(ProjectSlug),
    /// No repository of that id or remote path.
    #[error("the project lists no repository '{0}'")]
    Repository(String),
    /// No branch of that name.
    #[error("'{0}' is not a branch")]
    Branch(String),
    /// No document of that path or id.
    #[error("there is no document '{0}'")]
    Document(DocumentAt),
    /// No version of that id, of any document.
    #[error("there is no version {0} of a document")]
    DocumentVersion(VersionId),
    /// No conflict of that id, in any document.
    #[error("there is no conflict {0} in a document")]
    DocumentConflict(ConflictId),
    /// No write to the tracker of that id in the project.
    #[error("there is no tracker action {0}")]
    Action(ActionId),
}

/// A record that would duplicate one that exists.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Duplicate {
    /// A project of that slug exists.
    #[error("a project '{0}' already exists")]
    Project(ProjectSlug),
    /// A member of that handle exists in the project.
    #[error("the handle '{0}' is taken in this project")]
    Handle(Handle),
    /// Another member of the project goes by that login in the outside tracker.
    #[error(
        "another member of this project goes by '{0}' in the outside tracker; a login belongs to one member"
    )]
    Login(ExternalLogin),
}
