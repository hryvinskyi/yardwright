//! `yw run` as clap reads it.

use std::path::PathBuf;

use clap::{ArgGroup, Args, Subcommand};

use yw_domain::commit::CommitSha;
use yw_domain::item::ItemKey;
use yw_domain::paths::RelPath;
use yw_domain::radar::BranchName;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::pipeline::{PipelineName, StepOutcome};
use yw_domain::run::start_point::{NewBranchName, OpensAs};
use yw_domain::run::turns::{GoBack, GoBackTo, ReturnNumber, TurnNumber};
use yw_domain::run::wishes::{ChosenAgents, WordsWish};
use yw_run::RunKey;
use yw_run::output::OutputNumber;

fn output_number(text: &str) -> Result<OutputNumber, String> {
    let number = text.parse::<u32>().ok();
    number
        .and_then(|number| OutputNumber::try_from(number).ok())
        .ok_or_else(|| "an output is named by its number, from 1".to_owned())
}

fn turn_number(text: &str) -> Result<TurnNumber, String> {
    let number = text.parse::<u32>().ok();
    number
        .and_then(|number| TurnNumber::new(number).ok())
        .ok_or_else(|| "a turn is named by its number, from 1".to_owned())
}

fn return_number(text: &str) -> Result<ReturnNumber, String> {
    let number = text.parse::<u32>().ok();
    number
        .and_then(|number| ReturnNumber::new(number).ok())
        .ok_or_else(|| "a return is named by its number, from 1".to_owned())
}

fn step_outcome(text: &str) -> Result<(PipelineName, StepOutcome), String> {
    let (step, outcome) = text
        .split_once('=')
        .ok_or_else(|| "give a step and what it comes to, as in triage=bug".to_owned())?;
    let step = PipelineName::parse(step).map_err(|error| error.to_string())?;
    let outcome = StepOutcome::parse(outcome).map_err(|error| error.to_string())?;
    Ok((step, outcome))
}

/// The options that say where a run begins, of which it takes one.
const WHERE_IT_BEGINS: &str = "where_it_begins";

/// `yw run`.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
#[command(group(ArgGroup::new(WHERE_IT_BEGINS).args(["base", "pull", "from"])))]
pub struct RunArgs {
    /// What to do with runs on this machine, in place of starting one.
    #[command(subcommand)]
    pub action: Option<RunAction>,
    /// The item: its local id or its reference.
    #[arg(value_parser = ItemKey::parse, required = true)]
    pub key: Option<ItemKey>,
    /// An area the work will change, beside the ones the item names: `repo:area`, or a name one
    /// repository declares. Repeat it for several.
    #[arg(long = "area")]
    pub areas: Vec<String>,
    /// Another item you already hold that this pull request will deliver. Repeat for several.
    #[arg(long = "related", value_parser = ItemKey::parse)]
    pub related: Vec<ItemKey>,
    /// The branch to work from and to propose the work to, in place of the one the run settings
    /// name. It is a branch of the same remote.
    #[arg(long, value_parser = BranchName::parse)]
    pub base: Option<BranchName>,
    /// An open pull request to begin from, by its number or its address. In your own, the run goes on: it
    /// works on top of what that shows, on its branch and towards its base, and publishes there. It leaves
    /// the title and the text as they are. The item is free, or yours with this pull request recorded on it.
    /// From one that somebody else opened, or that is from a fork, the run works beside it, as with
    /// `--beside`.
    #[arg(long)]
    pub pull: Option<String>,
    /// Leave the pull request of `--pull` as it is: the run takes its commits to a new branch and opens a
    /// pull request of its own, towards the same base. The item is free.
    #[arg(long, requires = "pull", conflicts_with = "push_to_their_branch")]
    pub beside: bool,
    /// Have the run go on in the pull request of `--pull` though somebody else opened it, and push to their
    /// branch. This holds for this run only. Their commits stay: when they push meanwhile, the run pushes
    /// nothing. A run never pushes to a fork.
    #[arg(long, requires = "pull")]
    pub push_to_their_branch: bool,
    /// Agree that the code of a fork runs on this machine: when the pull request of `--pull` is from one, and
    /// when the run of `--from`, or a run whose work is in that pull request or in the branch of `--base`,
    /// worked with such code.
    /// The commands that prepare and check the work, and the agents, then work with the code of somebody
    /// outside the repository, with your rights: it can do everything you can do here. It can read, change and
    /// delete your files, your home directory included, use the programs you are signed in to, and send what
    /// it finds elsewhere. It has the variables that the run settings give. The agents read the title, the text
    /// and the changes of the pull request, and settings for agents among its files: any of these can change
    /// what they do. The run pushes the code to a branch of the repository, whose CI then runs it with the
    /// secrets of the repository. The files of `run.copy` are not copied. With `--pull` this holds for the commit
    /// that the pull request shows now. With `--base` it holds for whatever the branch has each time the run
    /// takes it. With `--from` a run that worked with such code it holds for the work of that run, and not for
    /// such code that comes into the base later; with `--from` any other run it holds as with `--base`. Where the
    /// base has the work of another such run already, it holds for that work too. It holds for this run only:
    /// whoever begins from its work is asked again. Without it, nothing of the fork is fetched.
    #[arg(long, requires = WHERE_IT_BEGINS)]
    pub run_fork_code: bool,
    /// Another run of this machine to begin from, by its key. While its pull request is open, the run
    /// proposes its own work to the branch of that one. A run that ended without a pull request leaves its
    /// commits to this one, which takes them to a new branch and the same base.
    #[arg(long, value_name = "RUN", value_parser = RunKey::parse)]
    pub from: Option<RunKey>,
    /// The name of the branch that the run makes, in place of the one yw gives it. No branch may have it
    /// yet, here or, where the run pushes its work, at the remote.
    #[arg(long, value_parser = NewBranchName::parse)]
    pub branch: Option<NewBranchName>,
    /// Open the pull request of this run as a draft, whatever the run settings say.
    #[arg(long, conflicts_with = "ready")]
    pub draft: bool,
    /// Open the pull request of this run ready for review, whatever the run settings say.
    #[arg(long)]
    pub ready: bool,
    /// The profile whose agents do the work, in place of those the run settings name for every run:
    /// a name under `run.profiles` in them. `yw run preflight` lists them.
    #[arg(long, value_parser = ProfileName::parse)]
    pub profile: Option<ProfileName>,
    /// The pipeline the run follows, whatever the run settings and the labels of the item say, in yw and
    /// on its issue. `yw run pipelines` lists them.
    #[arg(long, value_parser = PipelineName::parse)]
    pub pipeline: Option<PipelineName>,
    /// Stay running and continue when you answer the agent in the web interface.
    #[arg(long)]
    pub wait_for_answers: bool,
    /// The order this run carries out, as `yw run listen` wrote it down.
    #[arg(long, hide = true, conflicts_with_all = ["related", "wait_for_answers"])]
    pub order: Option<PathBuf>,
}

impl RunArgs {
    /// How the run is to open its pull request; `None` for the way the settings say.
    pub const fn opens(&self) -> Option<OpensAs> {
        match (self.draft, self.ready) {
            (true, _) => Some(OpensAs::Draft),
            (false, true) => Some(OpensAs::Ready),
            (false, false) => None,
        }
    }
}

/// What `yw run pipelines` looks at beside the list.
#[derive(Debug, Subcommand)]
pub enum PipelinesLook {
    /// Show one pipeline: what each step does and when it is taken, and every way a run can go through it.
    Show {
        /// The pipeline.
        #[arg(value_parser = PipelineName::parse)]
        name: PipelineName,
    },
    /// Tell which steps a run would take, without starting one.
    Try {
        /// The pipeline.
        #[arg(value_parser = PipelineName::parse)]
        name: PipelineName,
        /// What a step comes to, as in `--outcome triage=bug`. Repeat it for several steps.
        #[arg(long = "outcome", value_name = "STEP=OUTCOME", value_parser = step_outcome)]
        outcomes: Vec<(PipelineName, StepOutcome)>,
        /// A file that the work changes, from the top of the repository. Repeat it for several.
        #[arg(long, value_name = "FILE", value_parser = RelPath::parse)]
        changed: Vec<RelPath>,
    },
    /// List the versions of the file that describes a pipeline: each text that a run on this machine began
    /// with. With a number, print that text as it was.
    Versions {
        /// The pipeline.
        #[arg(value_parser = PipelineName::parse)]
        name: PipelineName,
        /// The version to print.
        version: Option<u32>,
    },
    /// Show what changed in the file that describes a pipeline since an earlier version of it.
    Diff {
        /// The pipeline.
        #[arg(value_parser = PipelineName::parse)]
        name: PipelineName,
        /// The earlier version. Without it, the last one that differs from the file.
        from: Option<u32>,
        /// The later version. Without it, the file as it is now.
        to: Option<u32>,
    },
}

/// What `yw run` does with runs on this machine.
#[derive(Debug, Subcommand)]
pub enum RunAction {
    /// Inspect local run settings and prerequisites without starting a run.
    Preflight,
    /// List the pipelines a run in this checkout can follow, and which of them the run settings lead
    /// to. A description that cannot be used is listed with the reason.
    Pipelines {
        /// What to look at in place of the list.
        #[command(subcommand)]
        look: Option<PipelinesLook>,
    },
    /// List the runs, and settle the ones whose pull request was merged or closed.
    Status,
    /// Start, stop and resume runs in this checkout as you ask in the browser, until Ctrl-C. A run
    /// goes on when you answer its question there, and when the listening ends.
    Listen {
        /// How many runs of this project may be at work on this machine at once, those started in a
        /// terminal included. What is asked beyond that waits.
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..=16))]
        at_once: u32,
        /// Let the commands that runs execute on this machine, the variables and tool servers of their
        /// agents, and the pool of worktrees they work in be read and changed in the browser, and the
        /// project be looked at there for commands to take, by whoever types the code that this terminal
        /// then shows. The code is a new one each time, and is shown in a terminal alone. A checkout
        /// without run settings listens too, and can be given them so.
        #[arg(long)]
        commands_from_browser: bool,
    },
    /// Verify and queue opted-in issue labels for a run's recorded pull request.
    Reconcile {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
    },
    /// Go on with a run that waits for you, is held up or was interrupted, from where it stands. One that
    /// you stopped before it had a pull request is over.
    Resume {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The order this carries out, as `yw run listen` wrote it down.
        #[arg(long, hide = true)]
        order: Option<PathBuf>,
    },
    /// Merge what the base got meanwhile into the branch of a run whose pull request waits for you.
    /// Its agent settles the conflicts, and the checks and the review run again.
    BringInBase {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The order this carries out, as `yw run listen` wrote it down.
        #[arg(long, hide = true)]
        order: Option<PathBuf>,
    },
    /// Put the work that a run left on its branch into its pull request. The checks and the review judge it
    /// as it is first: when either refuses it, the pull request stays as it is.
    Publish {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The order this carries out, as `yw run listen` wrote it down.
        #[arg(long, hide = true)]
        order: Option<PathBuf>,
    },
    /// Give the pull request of a run another base. The new one is merged into the branch, and the checks
    /// and the review run again; the pull request is changed on the forge last. If anything fails before
    /// that, it goes where it went. When the pull request goes there already, the run keeps to that.
    Retarget {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The branch that the pull request is to go into.
        #[arg(long, value_name = "BRANCH", value_parser = BranchName::parse_base)]
        base: BranchName,
        /// The order this carries out, as `yw run listen` wrote it down.
        #[arg(long, hide = true)]
        order: Option<PathBuf>,
    },
    /// Have a run go on from the commits that others put on its branch. You agree to one commit and
    /// everything before it; the checks and the review judge that first.
    GoOnFrom {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The commit its pull request shows now, by its full name.
        #[arg(value_parser = CommitSha::parse_full)]
        commit: CommitSha,
        /// The order this carries out, as `yw run listen` wrote it down.
        #[arg(long, hide = true)]
        order: Option<PathBuf>,
    },
    /// Stop an agent or check. A run without a pull request ends for good; one that has it waits for you
    /// again. Save edits before stopping if the tree is still being assigned.
    /// Only claims the run can prove it acquired are released. Check the item afterward.
    Stop {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The order this carries out, as `yw run listen` wrote it down.
        #[arg(long, hide = true)]
        order: Option<PathBuf>,
    },
    /// Show why and what a run changed, what it did, step by step, what its programs printed, and the turns
    /// and returns of its agent.
    Log {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// Print the output of this number, as its program printed it.
        #[arg(long, value_name = "NUMBER", value_parser = output_number)]
        output: Option<OutputNumber>,
    },
    /// Print where the work of a run can be looked at and tried. When the run has no worktree of its
    /// own now, one is opened for you at the commit of its work, and prepared as your run settings
    /// say.
    Tree {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// Remove the worktree that was opened for you. One with changes stays.
        #[arg(long)]
        close: bool,
        /// Remove it only when nothing more happens in the run, as `yw run listen` does.
        #[arg(long, hide = true, requires = "close")]
        once_over: bool,
        /// Wait for as long as another process has the worktree in hand, as `yw run listen` does.
        #[arg(long, hide = true)]
        in_turn: bool,
    },
    /// Print whether the work of a run conflicts with the branch its pull request goes into, and in which
    /// files. Changes no branch and no worktree. It goes by what yw last saw in the pull request: `yw run
    /// status` looks there again.
    Conflicts {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
    },
    /// Delete the work that a run left on this machine once it is over: its worktrees, what its programs
    /// printed and its local branch. The run itself stays written down, and nothing changes on the forge.
    /// Nothing is deleted while its pull request is open, or something would be lost.
    Delete {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// Delete the commits too that are nowhere else, when the branch is at this one: its full name.
        #[arg(long, value_name = "COMMIT", value_parser = CommitSha::parse_full)]
        with_commits: Option<CommitSha>,
        /// Write down what came of it, for `yw run listen`, which began it.
        #[arg(long, hide = true)]
        noted: bool,
    },
    /// Wait for web answers to this run's questions and continue on this machine.
    Watch {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// Take the answer that is there and wait for no other, as `yw run listen` does.
        #[arg(long, hide = true)]
        once: bool,
    },
    /// Answer what a run's agent asked, and go on with the run.
    Answer {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// The answer, in your own words; `-` reads it from standard input.
        answer: String,
    },
    /// Tell a run's agent something, or have a reviewer look at the pull request that waits for you. The
    /// agent hears it between two pieces of its work, on whichever of your machines that is, and sees the
    /// pictures you add.
    Tell {
        /// The run's key.
        #[arg(value_parser = RunKey::parse)]
        run: RunKey,
        /// What to tell it; `-` reads it from standard input.
        #[arg(required_unless_present_any = ["take_back", "review"])]
        words: Option<String>,
        /// Say it in place of what you said before and the run has not heard; the pictures of that stay
        /// unless you name others with `--picture`, and so does what you asked for with them, unless you
        /// give `--as-now` or ask for something again: then only that is asked for.
        #[arg(long)]
        instead: bool,
        /// Show the agent this picture with your words (PNG, JPEG, GIF or WebP, at most 10 MB); give it
        /// again for each picture, up to 10.
        #[arg(long = "picture", value_name = "FILE")]
        pictures: Vec<PathBuf>,
        #[command(flatten)]
        wish: WishArgs,
        /// Take back what you said before and the run has not heard.
        #[arg(long, conflicts_with_all = [
            "words", "instead", "pictures", "review", "new_session", "profile", "usual_agent", "as_now",
            "back_to", "back_before",
        ])]
        take_back: bool,
    },
}

/// What `yw run tell` asks for together with the words. With `--instead` and none of these, what was
/// asked for with the words before stays.
#[derive(Debug, Args)]
pub struct WishArgs {
    /// While the pull request waits for you, have a reviewer look at the work and tell you alone what it
    /// finds. Your words, when you give any, say what to look at. `--profile` and `--usual-agent` say whose
    /// reviewer; without them it is that of the run.
    #[arg(long, conflicts_with_all = ["new_session", "as_now"])]
    review: bool,
    /// Have the agent begin a new session, which does not remember the talk so far. It is told what the
    /// work is and what was done.
    #[arg(long)]
    new_session: bool,
    /// Have the agent of this profile go on with the work: a name under `run.profiles` in the run
    /// settings. `yw run preflight` lists them.
    #[arg(long, value_parser = ProfileName::parse, conflicts_with = "usual_agent")]
    profile: Option<ProfileName>,
    /// Have the usual agent of the run's machine go on with the work.
    #[arg(long)]
    usual_agent: bool,
    /// Have the run go back to where it was when this turn of its agent had ended, and do what you say from
    /// there: the agent of that turn goes on, and knows nothing of what came after it. The files stay as
    /// they are unless you add `--files`. `yw run log` lists the turns.
    #[arg(long, value_name = "TURN", value_parser = turn_number, group = "back",
        conflicts_with_all = ["review", "new_session", "profile", "usual_agent", "as_now"])]
    back_to: Option<TurnNumber>,
    /// Have the run go back to where it was before this return, which undoes it. `yw run log` lists the
    /// returns.
    #[arg(long, value_name = "RETURN", value_parser = return_number, group = "back",
        conflicts_with_all = ["review", "new_session", "profile", "usual_agent", "as_now"])]
    back_before: Option<ReturnNumber>,
    /// With `--back-to` or `--back-before`: bring the files back as they were then, by a new commit. No
    /// commit is lost, and what git does not hold stays as it is.
    #[arg(long, requires = "back")]
    files: bool,
    /// With `--instead`: have the run go on as it does now, without the new session, the other agent, the
    /// review or the return that you asked for before.
    #[arg(long, requires = "instead", conflicts_with_all = ["new_session", "profile", "usual_agent"])]
    as_now: bool,
}

impl WishArgs {
    /// What is asked for, or nothing in place of what was; `None` when the command says nothing of it.
    pub fn asked(self) -> Option<Option<WordsWish>> {
        let after = self.back_to.map(GoBackTo::After);
        let files = self.files;
        if let Some(to) = after.or(self.back_before.map(GoBackTo::Before)) {
            return Some(Some(WordsWish::to_go_back(GoBack { to, files })));
        }
        let chosen = |profile| ChosenAgents { profile };
        let agents = if self.usual_agent {
            Some(chosen(None))
        } else {
            self.profile.map(|profile| chosen(Some(profile)))
        };
        if self.review {
            return Some(Some(WordsWish::for_review(agents)));
        }
        let wish = WordsWish::new(self.new_session, agents).ok();
        wish.map(Some).or(self.as_now.then_some(None))
    }
}
