//! The outside tracker yw writes its items to: the issues it opens, the board rows it keeps, the
//! comments and closes it posts, the rules that order those writes, the rule that decides when an
//! item gets an issue, and what yw makes of the pull requests it reads there.

mod action;
mod allowance;
mod board;
mod forge;
mod ingest;
mod kinds;
mod pacing;
mod passes;
mod projection;
mod publish;
mod values;

pub use action::{
    Action, ActionKind, ActionOn, ActionPayload, ActionState, ActionTarget, ActionTransitionError,
    AddIssueLabel, Close, Comment, CreateIssue, LabelEvent, MEMBER_REMOVED, NewAction,
};
pub use allowance::{AllowanceLeft, TokenAllowance};
pub use board::{
    BoardMismatch, OfferedField, OptionMatch, STATUS_FIELD, board_mismatch, match_field,
    match_option,
};
pub use forge::{
    CommitStatus, LISTING_OVERLAP, MOST_STATUSES_A_PASS, PullEnd, WorkflowRun, end_to_report,
    finished_run_of, in_listing_window, kept_report, listing_floor, mergeability_to_tell,
    merged_head, status_room, status_to_write, withdrawal_of,
};
pub use ingest::{
    RowSeen, RowVerdict, adopted_stage, comment_note, issue_summary, issue_title, listed_name,
    marked_item, resume_order, row_verdict, shown_severity, written_by_yw,
};
pub use kinds::{
    AddIssueLabelRules, Arrival, CloseRules, CommentRules, CreateIssueRules, KindRules, Needs,
    SetFieldsRules, blockers,
};
pub use pacing::{
    LEDGER_WINDOW, LOWEST_GRAPH_POINTS, LOWEST_READING_ALLOWANCE, MOST_ACTIONS_A_PASS,
    MOST_ATTEMPTS, MOST_WRITES_AN_HOUR, PASS_HOLD, WRITE_SPACING, Waiting, pause_wait, retry_wait,
    take_turns, writes_left,
};
pub use passes::{PassStop, StopReason, TrackerPass};
pub use projection::{Effect, RowProjection, WrittenRow, effects};
pub use publish::{Publication, PublishCase, PublishDecision, decide_publish, issue_repository};
pub(crate) use values::is_github_account;
pub use values::{
    BoardFieldName, CloseReason, ColumnName, CommentBody, CommentKey, CommentMarker, IssueBody,
    IssueLabel, IssueNumber, LabelEventRef, LabelRun, TrackerRepo, TrackerValueError, issue_marker,
    issue_number,
};

#[cfg(test)]
mod action_tests;
#[cfg(test)]
mod allowance_tests;
#[cfg(test)]
mod board_tests;
#[cfg(test)]
mod forge_tests;
#[cfg(test)]
mod ingest_tests;
#[cfg(test)]
mod kinds_tests;
#[cfg(test)]
mod label_tests;
#[cfg(test)]
mod pacing_tests;
#[cfg(test)]
mod projection_tests;
#[cfg(test)]
mod publish_tests;
#[cfg(test)]
mod values_tests;
