use clap::{Args, Subcommand};
use std::path::PathBuf;
use yw_code_graph::{Limits, View};

#[derive(Debug, Subcommand)]
pub enum CodeOperation {
    /// Inspect or maintain the local code graph for this Git checkout.
    #[command(subcommand)]
    Code(CodeCommand),
    /// Look up a symbol, a question containing its name, or path:line:byte-column.
    Explore {
        #[command(flatten)]
        source: Source,
        #[command(flatten)]
        walk: Walk,
        query: String,
    },
    /// Compare definitions and possible callers before and after a change.
    Impact {
        /// Git revision to compare against.
        #[arg(long, default_value = "HEAD")]
        base: String,
        #[command(flatten)]
        source: Source,
        #[command(flatten)]
        walk: Walk,
    },
}

#[derive(Debug, Subcommand)]
pub enum CodeCommand {
    /// Show which files will be considered without creating an index.
    Census(Source),
    /// Rebuild the selected view, including unchanged files.
    Index(Source),
    /// Refresh the selected view and reuse unchanged files.
    Sync(Source),
    /// Compare the selected view with the saved manifest without reindexing.
    Status(Source),
    /// Keep only this view and compact the cache. Drops other cached views and their SCIP data.
    Prune(Source),
    /// Compare the functions and methods cited in a JSON list against a reviewed commit.
    CheckAnchors {
        references: PathBuf,
        /// Git revision used when the references were reviewed.
        #[arg(long)]
        base: String,
        #[command(flatten)]
        source: Source,
    },
    /// Verify a SCIP file against a build manifest and use its resolved occurrences at that commit.
    ImportScip {
        artifact: PathBuf,
        #[arg(long)]
        manifest: PathBuf,
    },
    /// Offer local yw_explore and yw_impact tools to a trusted client over stdio.
    Mcp,
}

#[derive(Debug, Args)]
pub struct Source {
    /// Read a specific commit.
    #[arg(long, conflicts_with = "staged", value_name = "REVISION")]
    rev: Option<String>,
    /// Read the Git index, including staged edits.
    #[arg(long)]
    staged: bool,
}
impl Source {
    pub fn view(self) -> View {
        if let Some(rev) = self.rev {
            View::Revision(rev)
        } else if self.staged {
            View::Staged
        } else {
            View::Working
        }
    }
}
#[derive(Debug, Args)]
pub struct Walk {
    /// Maximum distance from a result, from 0 to 8.
    #[arg(long,default_value_t=2,value_parser=clap::value_parser!(u16).range(0..=8))]
    depth: u16,
    /// Maximum roots and edges per view, from 1 to 200.
    #[arg(long,default_value_t=40,value_parser=clap::value_parser!(u16).range(1..=200))]
    limit: u16,
}
impl Walk {
    pub fn limits(self) -> Limits {
        Limits {
            depth: self.depth.into(),
            limit: self.limit.into(),
        }
    }
}
