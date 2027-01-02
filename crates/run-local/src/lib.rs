//! What a run does on the machine it runs on: it makes a tree, starts agents in it, runs the
//! project's checks on their work, publishes it, and reads the settings that say how. For macOS and Linux: it ends an agent by signals and
//! by the system's list of processes, so the crate is empty elsewhere.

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
#![cfg(unix)]

mod branch_name;
mod candidate;
mod changes;
mod checks;
mod cleaning;
mod commands;
mod commands_file;
mod comparison;
mod empty_place;
mod environment;
mod executors;
mod extensions;
mod gh;
mod given;
mod init_answers;
mod item_files;
mod launch;
mod metrics;
#[cfg(test)]
mod metrics_tests;
mod outputs;
mod pipeline_text;
mod pipelines;
#[cfg(test)]
mod pipelines_tests;
mod private_files;
mod programs;
mod project_files;
mod publish;
mod rounds;
mod run_rows;
mod run_text;
mod settings;
mod setup;
mod tail;
mod template;
mod tool_servers;
mod tools_file;
mod trees;
mod verification;
mod views;
mod way_back;
mod word_pictures;
mod words;

pub use branch_name::branch_for;
pub use candidate::{
    Bounds, Calling, CandidateFault, ChangesCommand, CheckedCandidate, DoneByHand, Follows,
    FoundBase, GaveUp, Leave, ListedChange, Listing, Misplaced, NotCompared, PlacedChanges,
    PlacingError, ReleaseBase, ReleaseCalls, ReleaseError, ReleaseFile, ReleaseProgram,
    ReleaseProgramRefused, ReleasePublication, ReleaseScenario, SaidNow, SourceError, TreeTrials,
    Untold, done_by_hand, left_out, named_changes, place_changes, still_same, title_of,
};
pub use changes::changes;
pub use checks::{CameByHand, CheckByHand, Checked, CheckedOutcome, Checker, ChecksByHand};
pub use cleaning::{NotCleaned, WhyNotCleaned};
pub use commands_file::CommandsFile;
pub use comparison::{
    Acceptance, Beginning, CleansUp, Compared, ComparisonError, ComparisonFile, ConfigurationFault,
    ConfiguredRun, Difference, Judge, Judged, KnownTask, Looked, NotLaid, ProjectFile,
    RepositoryError, Room, Sum, TaskSource, ToJudge,
};
pub use environment::{CANDIDATE_VAR, Environment, Owner, RUN_VAR};
pub use executors::{
    Executors, LentPlace, LentPlaces, StillLent, UnknownExecutor, knows_executors_of,
};
pub use extensions::by_hand::{
    CallByHand, JudgedByHand, NotCalled, SurroundingsByHand, WorkByHand,
};
pub use extensions::looking::{LookByHand, LookSaid, LookedAt, ProjectShown};
pub use extensions::{ExtensionRefused, ExtensionUser, Extensions};
pub use gh::{CheckedPrStatus, CiJob, GhForge, ObservedPull, Rerun};
pub use given::{AgentEnvironments, NoValue, NotGiven};
pub use init_answers::{
    Answers, AnswersUnread, ChoiceRefused, Decided, Line, NotNamed, Offer, Offers, Stands, as_rows,
};
pub use item_files::ItemFiles;
pub use launch::{Agent, Agents, Launched, Outcome, Place};
pub use metrics::{Stage, StageEvent, StageMetric, StageResult};
pub use outputs::{Outputs, StageRecords};
pub use pipeline_text::{described_step, description_digest, drafted_text, text_of_pipeline};
pub use pipelines::{PipelineFileError, read_pipeline};
pub use programs::{ProgramError, Programs, choose, choose_explicit, program_in, version_of};
pub use project_files::{NoLook, ProjectFiles, ProjectLook};
pub use publish::{Publication, PublishError, Publisher, PushEvidence};
pub use rounds::{
    CaptionedView, HOOKS_SEEN, Landed, Progress, PullSaid, Rounds, Worker, before_publication,
    cleaning_records, goes_on_in, led_by_another, opening_records, wishes_done,
};
pub use run_text::ChangeRefused;
pub use settings::{
    AgentEnvironment, CheckCommand, CiComment, CiSettings, ExecutorSettings, ExtensionCheck,
    ExtensionSource, LabelVerifier, LabelledPipeline, PipelineChoice, Pipelines, ProjectCheck,
    PullRequestSettings, RunFile, RunSettings, SettingsError, ToolsError, ViewCommand,
    WorktreeMode,
};
pub use setup::{Catalogue, MachineProgram, SetupFile};
pub use tools_file::{ToolsFile, ToolsUnread};
pub use trees::{
    Assembled, Assembly, Bases, BranchPlace, Closed, Conflicts, CopyError, GoneBack, Known, Leaves,
    LetGo, NewFiles, NotBeside, NotCopied, Obstacle, Obtained, OnlyHere, Parts, Remotes, Saved,
    Standing, StartBranch, TreeError, TreeStart, Trees, Unfit, UsualBase, branch_at, git_version,
    named_files, remakes_merges, usual_base,
};
pub use verification::{
    LabelFacts, VerificationError, run_label_verifier, trusted_verifier, verify_label_proof,
};
pub use views::{Pictures, Side, ViewFiles};
pub use way_back::{NoWayBack, going_back, going_on_back, in_the_way, way_back, way_back_at};
pub use word_pictures::WordPictureFiles;
pub use words::{Heard, Words};
pub use yw_extension_host::Pin as ExtensionPin;
