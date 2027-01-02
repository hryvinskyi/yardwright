//! What a place to run commands in has to have, and whether one has it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

/// How far a place is kept apart from the machine of whoever asks for it. A later one keeps apart more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Isolation {
    /// Commands there see the files and the processes of the machine.
    None,
    /// Commands there see neither, and share the kernel of the machine.
    Container,
    /// It is another machine, virtual or not.
    Machine,
}

/// What of the network commands reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Network {
    /// Nothing beyond the services of the place.
    None,
    /// What lies outside the place.
    Open,
}

/// What a place has to have. What is not said does not matter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Needs {
    /// How far it is kept apart, at least.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolation: Option<Isolation>,
    /// What of the network it reaches, exactly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<Network>,
    /// The tools, each with the version that its own begins with: `8.3` takes `8.3.12` and not `8.30`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tools: BTreeMap<String, String>,
    /// The services that commands reach there, by name.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub services: BTreeSet<String>,
    /// The memory, in MiB, at least.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_mib: Option<u32>,
}

/// What a place has, as the program that made it says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Offers {
    /// How far it is kept apart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolation: Option<Isolation>,
    /// What of the network it reaches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<Network>,
    /// The tools that are there, each with its full version.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tools: BTreeMap<String, String>,
    /// The services that are up and answer, by name.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub services: BTreeSet<String>,
    /// The memory that commands can use, in MiB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_mib: Option<u32>,
}

/// One thing that a place has to have and has not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unmet {
    /// It is not kept apart as far.
    Isolation {
        /// How far it has to be.
        needed: Isolation,
        /// How far it is, when that is said.
        offered: Option<Isolation>,
    },
    /// It reaches another part of the network.
    Network {
        /// What it has to reach.
        needed: Network,
        /// What it reaches, when that is said.
        offered: Option<Network>,
    },
    /// A tool is missing or of another version.
    Tool {
        /// The tool.
        name: String,
        /// What its version has to begin with.
        needed: String,
        /// The version that is there, when one is.
        offered: Option<String>,
    },
    /// A service is not there.
    Service(String),
    /// There is less memory.
    Memory {
        /// How much is needed, in MiB.
        needed: u32,
        /// How much there is, when that is said.
        offered: Option<u32>,
    },
}

impl Needs {
    /// What of this a place with these `offers` has not.
    pub fn unmet_by(&self, offers: &Offers) -> Vec<Unmet> {
        let isolation = self.isolation.filter(|needed| {
            let offered = offers.isolation.unwrap_or(Isolation::None);
            offered < *needed
        });
        let isolation = isolation.map(|needed| Unmet::Isolation {
            needed,
            offered: offers.isolation,
        });
        let network = self.network.filter(|_| self.network != offers.network);
        let network = network.map(|needed| Unmet::Network {
            needed,
            offered: offers.network,
        });
        let tools = self.tools.iter().filter_map(|(name, needed)| {
            let offered = offers.tools.get(name);
            let fits = offered.is_some_and(|version| is_version_of(version, needed));
            (!fits).then(|| Unmet::Tool {
                name: name.clone(),
                needed: needed.clone(),
                offered: offered.cloned(),
            })
        });
        let services = self.services.difference(&offers.services).cloned();
        let memory = self
            .memory_mib
            .filter(|needed| offers.memory_mib.is_none_or(|offered| offered < *needed));
        let memory = memory.map(|needed| Unmet::Memory {
            needed,
            offered: offers.memory_mib,
        });
        (isolation.into_iter().chain(network))
            .chain(tools)
            .chain(services.map(Unmet::Service))
            .chain(memory)
            .collect()
    }
}

/// Whether `version` is `wanted` or one of those that it stands for.
fn is_version_of(version: &str, wanted: &str) -> bool {
    version
        .strip_prefix(wanted)
        .is_some_and(|rest| !rest.starts_with(|next: char| next.is_ascii_alphanumeric()))
}

impl fmt::Display for Isolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::None => "none",
            Self::Container => "container",
            Self::Machine => "machine",
        })
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::None => "none",
            Self::Open => "open",
        })
    }
}

impl fmt::Display for Unmet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn there<T: fmt::Display>(offered: Option<&T>) -> String {
            offered.map_or_else(
                || "nothing is said of it".to_owned(),
                |it| format!("it has {it}"),
            )
        }
        match self {
            Self::Isolation { needed, offered } => {
                write!(
                    f,
                    "isolation '{needed}' is needed, and {}",
                    there(offered.as_ref())
                )
            }
            Self::Network { needed, offered } => {
                write!(
                    f,
                    "network '{needed}' is needed, and {}",
                    there(offered.as_ref())
                )
            }
            Self::Tool {
                name,
                needed,
                offered,
            } => write!(
                f,
                "{name} {needed} is needed, and {}",
                there(offered.as_ref())
            ),
            Self::Service(name) => write!(f, "the service '{name}' is needed, and it is not there"),
            Self::Memory { needed, offered } => {
                write!(
                    f,
                    "{needed} MiB of memory are needed, and {}",
                    there(offered.as_ref())
                )
            }
        }
    }
}

#[cfg(test)]
#[path = "needs_tests.rs"]
mod tests;
