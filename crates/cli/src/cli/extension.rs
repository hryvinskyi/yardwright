//! The arguments of `yw extension`.

use std::path::PathBuf;

use clap::{Args, Subcommand};

/// `yw extension`.
#[derive(Debug, Subcommand)]
pub enum ExtensionCommand {
    /// Look at an extension as yw does before a run: whether it can be plugged in, what it does, and which
    /// settings and variables it takes. Starts nothing of it, and asks for no work: that the files of an
    /// extension lie where the work is done is told by a call and by a run. Exits 2 when it cannot be plugged
    /// in.
    Check(OneExtensionArgs),
    /// Have an extension judge once the commit that a tree stands at, as a check of a run would.
    ///
    /// Exits 0 when the work keeps its rules, 1 when it breaks one, 4 when the extension was called and
    /// gave no verdict, and 2 when it was not called.
    Call(CallExtensionArgs),
    /// Try an extension on the cases of its author, and look whether it keeps the rules that hold for every
    /// extension: it judges the same again, also after a call that was broken off, passes over keys that it
    /// does not know, changes nothing in the work, leaves nothing running, and passes nothing while a service
    /// that it asks is away. Each case is called several times.
    ///
    /// Exits 0 when all is in order, 1 when something is not, 2 when the extension cannot be plugged in or the
    /// cases cannot be read, and 3 when you stop it.
    Test(TestExtensionArgs),
}

/// An extension.
#[derive(Debug, Args)]
pub struct OneExtensionArgs {
    /// The path of its manifest, or the id of a check that is built into yw, such as `yw.headers`.
    pub extension: PathBuf,
}

/// `yw extension test`.
#[derive(Debug, Args)]
pub struct TestExtensionArgs {
    /// Which one is tried.
    #[command(flatten)]
    pub one: OneExtensionArgs,
    /// The file with the cases. When it is left out, `cases.toml` beside the manifest.
    #[arg(long, value_name = "FILE")]
    pub cases: Option<PathBuf>,
}

/// `yw extension call`.
#[derive(Debug, Args)]
pub struct CallExtensionArgs {
    /// Which one is called.
    #[command(flatten)]
    pub one: OneExtensionArgs,
    /// A folder of the tree with the work. All of it that git tracks has to be committed.
    #[arg(long, default_value = ".", value_name = "FOLDER")]
    pub tree: PathBuf,
    /// A TOML file with what `settings` of the check would hold, one key to a line.
    #[arg(long, value_name = "FILE")]
    pub settings: Option<PathBuf>,
    /// How many seconds it may work.
    #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..=86_400))]
    pub seconds: u64,
    /// Leave the request, the list of files, the answer and what else was printed in this folder, which is
    /// new or empty and lies outside the work.
    #[arg(long, value_name = "FOLDER")]
    pub keep: Option<PathBuf>,
}
