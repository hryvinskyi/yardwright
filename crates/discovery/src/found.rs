//! What a look at a project finds.

/// Where a project says something.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Source {
    /// The file, from the top of the project.
    pub file: String,
    /// The line, where it is known.
    pub line: Option<usize>,
}

/// A part of the project that is built and judged by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Component {
    /// Its folder from the top of the project; empty for the top itself.
    pub root: String,
    pub kind: String,
    /// What it calls itself.
    pub name: Option<String>,
    /// The file that tells of it.
    pub file: Option<String>,
    pub holds: Holds,
    /// Whether anything here knows how such a component is judged.
    pub is_known: bool,
    /// The other reader that told of it; none when the look found it.
    pub by: Option<String>,
}

/// What a component has inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holds {
    /// So many packages below its own.
    Packages(usize),
    /// So many documents.
    Documents(usize),
}

/// When a command is run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    /// Before work begins, to make a tree ready.
    Prepare,
    /// After the work, to judge it.
    Check,
}

/// How a command is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Certainty {
    /// The project names it.
    Named,
    /// Components of the kind usually have it.
    Usual,
    /// What the project says does not decide between several.
    Unclear,
}

/// A command line for a shell, from the top of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub text: String,
    /// The program that it starts, when that is one of the machine and not of the project, and when the line
    /// is so plain that it can be told.
    pub program: Option<String>,
}

/// The beginning of what a script of the project does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runs {
    pub text: String,
    /// How many characters are left out after it.
    pub more: usize,
}

/// A command that a person may take into the settings of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// What a person names it by in one look. Another look can give it to another proposal, when the
    /// project says more by then.
    pub id: String,
    pub stage: Stage,
    /// The folder of the package that it is for, empty for the top.
    pub root: String,
    pub kind: String,
    /// What it does, in a word of the project; empty for what makes a package ready.
    pub name: String,
    /// What its row is called, each differently within a stage.
    pub row: String,
    /// The command; all that are possible when it is [`Certainty::Unclear`].
    pub commands: Vec<Command>,
    /// What the scripts behind it do, in their order.
    pub runs: Vec<Runs>,
    pub said_by: Vec<Source>,
    pub certainty: Certainty,
    /// Whether a workflow of the project runs it.
    pub in_workflow: bool,
    /// Whether it is a good first answer.
    pub is_recommended: bool,
    /// The other reader that told of it; none when the look found it.
    pub by: Option<String>,
}

/// What the project leaves open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub root: String,
    pub kind: String,
    /// The files that contradict each other.
    pub files: Vec<String>,
}

/// Files that belong to no known component, by the end of their names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uncovered {
    pub extension: String,
    pub files: usize,
}

/// Why a file was not read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotRead {
    #[error("it is longer than {0} bytes")]
    TooLong(u64),
    #[error("it is no text")]
    NotText,
    #[error("it is no ordinary file of this project")]
    NotOrdinary,
    #[error("enough other files were read before it")]
    Enough,
    #[error("the time was up")]
    OutOfTime,
    #[error("{0}")]
    Failed(String),
    #[error("it is not written as such a file is: {0}")]
    Malformed(String),
    #[error("nothing here reads such files")]
    Unknown,
}

/// What the look left aside.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotLookedAt {
    /// The files that could say more.
    pub files: Vec<(String, NotRead)>,
    /// How many commands of each workflow were not understood.
    pub commands: Vec<(String, usize)>,
    /// How many commands could not be shown and written as the same text, or are too long.
    pub unfit: usize,
    /// How many packages lie in folders of others' code, samples and built files.
    pub passed_over: usize,
    /// How many components are too many to show.
    pub components: usize,
    /// How many proposals are too many to show.
    pub proposals: usize,
    /// How many components and commands of other readers are about files that are not there, or could not be
    /// shown as they are told, by the names of the readers.
    pub told: Vec<(String, usize)>,
}

/// What a look at a project finds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Those nearest to the top come first.
    pub components: Vec<Component>,
    /// In the order of the components.
    pub proposals: Vec<Proposal>,
    pub questions: Vec<Question>,
    /// Those with the most files come first.
    pub uncovered: Vec<Uncovered>,
    pub not_looked_at: NotLookedAt,
}
