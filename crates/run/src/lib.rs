//! A run: one attempt to take one work item to a pull request that a person decides on.
//!
//! An agent implements the item in a tree of its own, the project's checks judge the result, another
//! agent reviews it, and the work is published. A run may follow a pipeline that describes another
//! order: more than one step of work, commands that judge one of them, no review, an answer in words
//! that a person approves before the work or that the run ends with. A failed check, a review that asks
//! for changes, or a refusal by the forge's checks on the open pull request sends the work back to the
//! agent while fix rounds remain. A review that a person asks for once the pull request waits for them
//! sends nothing back: what it finds is theirs. This crate holds the rules: the states, the steps
//! between them, the limits, and what an agent's program is asked and answers. It starts nothing and
//! reads no clock; whoever drives a run tells it what happened and what that took, and it answers where
//! the run stands.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod agent;
mod answer;
mod ci;
mod executor_name;
mod forge;
#[cfg(test)]
mod forge_tests;
mod limits;
mod outcome;
mod pipeline;
mod prompts;
mod publication;
mod report;
mod run;
mod state;
mod steps;

pub use agent::{
    AgentIsolation, AgentIsolationError, AgentKind, AgentProfile, AgentProgram, AgentSession,
    Answer, Argument, Exit, Invocation, Order, ProfileError, Said, Takes, Work,
};
pub use answer::{REVIEW_SCHEMA, ReviewUnreadable, read_review};
pub use ci::{CiCheck, CiStanding, judge_ci, mended_on_the_base, refused_for_a_person};
pub use executor_name::{ExecutorName, ExecutorNameError};
pub use forge::{
    Forge, ForgeBranch, ForgeError, HeadRepository, NamedPullError, NamedPullRequest,
    NewPullRequest, OpenPullRequests, PrState, PullRequest, PullRequests, RetargetError,
};
pub use limits::{Limit, Limits, LimitsError, Money, Spent};
pub use outcome::{Check, Checks, ChecksError, Decision, Finding, JudgedBy, Review, ReviewError};
pub use pipeline::{
    Because, Condition, Does, EndsWith, Expect, Foreseen, Judges, Passage, Pipeline, PipelineError,
    PipelineStep, StepCommand, Supposed, SupposedError, WayThrough,
};
pub use prompts::{
    AskedFor, FilesAtHand, Given, HandingOver, ItemBrief, LastAccount, PicturesAtHand, PullBrief,
    Requested, Template, ViewAtHand, WordPicturesAtHand, WorkThere, after_a_cut,
    after_a_cut_in_words, implementer_prompt, requested_review_prompt, reviewer_prompt,
};
pub use publication::{
    Account, Layout, Looks, PublicationAttempt, PublicationPhase, PublicationTarget, SaidView,
    answer_of, commit_message, has_disallowed_commit_text, public_answer, public_questions,
    public_story, publication_text, work_subject, work_title,
};
pub use report::{IMPLEMENT_SCHEMA, NamedView, Report, ReportUnreadable, read_report};
pub use run::{
    AsItIs, BackRequest, Bringing, Conflict, Decided, Exchange, FilesOf, FilesSince, GoesOnIn,
    GoingBack, JudgedBeside, LookOver, LookedOver, NoBackRequest, NoReviewRequest, PutBack,
    ReviewRequest, Run, StartCommit, Step, StepAnswer, StepRefused, TakenUp, UnreadAnswer, Verdict,
    Worked, Workplace,
};
pub use state::{Assignment, Failure, State, Unfinished};
pub use steps::{Silent, StepReader, StepSink, ToldStep};
pub use yw_domain::run::questions::{Question, Questions, QuestionsError};
pub use yw_domain::run::{RunKey, RunKeyError, output, sessions, step, tools};

#[cfg(test)]
mod tests;
