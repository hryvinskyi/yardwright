//! What a machine finds when its member has it looked over: the parts that a run needs, and how each of
//! them stands there. Nothing is started for it, so what only a run can show is said to be unseen.

use serde::{Deserialize, Serialize};

use super::tools::AgentPlace;

/// Something that is looked at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum MachinePart {
    /// Whether `yw` is signed in to the server of the checkout.
    SignIn,
    /// Whether the hooks of `yw` do their work, or are switched off.
    Hooks,
    /// The settings of the runs in this repository.
    Settings,
    /// A program that every run needs.
    Program {
        /// The name it is started by.
        name: String,
    },
    /// Whether the program that opens pull requests is signed in.
    ForgeSignIn,
    /// An agent, and whether it can be started as the settings say.
    Agent {
        /// Whose it is.
        agent: AgentPlace,
        /// The name of its program; `None` when that is not known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program: Option<String>,
    },
    /// Whether the agents are signed in, and whether the hooks of `yw` reach them.
    AgentsAtWork,
    /// The checks that the settings name.
    Checks {
        /// How many there are.
        count: usize,
    },
    /// The pool of worktrees that runs work in.
    Pool,
    /// Something that is there for agents beside a run: the command line of one, or a plugin.
    Installed {
        /// What it is, for a person to read.
        what: String,
    },
}

/// How a part stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartStanding {
    /// As a run needs it.
    Fit,
    /// Not so, which stops a run.
    Amiss,
    /// It is not there, and a run can do without it.
    Absent,
    /// Only a run shows it.
    Unseen,
}

/// A part, as the machine found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckedPart {
    /// What was looked at.
    #[serde(flatten)]
    pub part: MachinePart,
    /// How it stands.
    pub standing: PartStanding,
    /// What a run that this stops says of it, in lines; `None` when `part` and `standing` say it all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

impl CheckedPart {
    /// A part that needs no reason beside it.
    pub const fn of(part: MachinePart, standing: PartStanding) -> Self {
        Self {
            part,
            standing,
            why: None,
        }
    }
}

/// All that was looked at, in the order a person reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineCheck {
    /// The parts.
    pub parts: Vec<CheckedPart>,
}

impl MachineCheck {
    /// The same without the reasons, for when they are too long to be passed on.
    pub fn without_reasons(&self) -> Self {
        let parts = self.parts.iter();
        let parts = parts.map(|one| CheckedPart::of(one.part.clone(), one.standing));
        Self {
            parts: parts.collect(),
        }
    }
}
