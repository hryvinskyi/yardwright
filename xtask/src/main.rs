//! Repository chores, run as `cargo xtask <task>`:
//!
//! - `integrations` renders `docs/agent-workflow.md` into every file the integrations declare, and
//!   writes the values of yw's code they declare into their JSON files;
//! - `integrations --check` renders in memory and fails, naming the files, when one differs;
//! - `layers` fails, naming both crates, when a crate of the workspace is built from another than
//!   `xtask/layers.toml` says;
//! - `surface` renders `docs/surface.txt`, the keys, routes and codes that others rely on, and
//!   `docs/run-settings.md`, what each key of `run.toml` says;
//! - `surface --check` fails, naming the lines, when the code says otherwise than these files;
//! - `release-notes` prints what `CHANGELOG.md` says of the workspace's version, and fails when it says
//!   nothing.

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

mod integrations;
mod layers;
mod release_notes;
mod surface;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask integrations [--check]
       cargo xtask layers
       cargo xtask surface [--check]
       cargo xtask release-notes";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = repository_root();
    if args.first().map(String::as_str) == Some("integrations")
        && !root.join(integrations::INTEGRATIONS).is_dir()
    {
        println!(
            "There is no {}/ directory yet; nothing to render.",
            integrations::INTEGRATIONS
        );
        return ExitCode::SUCCESS;
    }
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["integrations"] => write(&root),
        ["integrations", "--check"] => check(&root),
        ["layers"] => hold_layers(&root),
        ["surface"] => write_surface(&root),
        ["surface", "--check"] => check_surface(&root),
        ["release-notes"] => tell_release(&root),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// The repository's root: the directory above this crate's.
fn repository_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map_or_else(|| manifest_dir.to_path_buf(), Path::to_path_buf)
}

fn write(root: &Path) -> ExitCode {
    match integrations::write(root) {
        Ok(changed) if changed.is_empty() => {
            println!("Every integration's workflow text and stamped values are up to date.");
            ExitCode::SUCCESS
        }
        Ok(changed) => {
            for path in changed {
                println!("rendered {}", path.display());
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("xtask integrations: {error}");
            ExitCode::FAILURE
        }
    }
}

fn check(root: &Path) -> ExitCode {
    match integrations::stale(root) {
        Ok(stale) if stale.is_empty() => {
            println!(
                "Every integration's workflow text matches {}, and its stamped values yw's code.",
                integrations::SOURCE
            );
            ExitCode::SUCCESS
        }
        Ok(stale) => {
            eprintln!(
                "These files differ from what {} and yw's code render; run cargo xtask integrations:",
                integrations::SOURCE
            );
            for path in stale {
                eprintln!("  {}", path.display());
            }
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("xtask integrations: {error}");
            ExitCode::FAILURE
        }
    }
}

fn hold_layers(root: &Path) -> ExitCode {
    match layers::differences(root) {
        Ok(found) if found.is_empty() => {
            println!("Every crate is built from what {} says.", layers::ROWS);
            ExitCode::SUCCESS
        }
        Ok(found) => {
            eprintln!("The workspace is not what {} says:", layers::ROWS);
            for difference in found {
                eprintln!("  {difference}");
            }
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("xtask layers: {error}");
            ExitCode::FAILURE
        }
    }
}

fn tell_release(root: &Path) -> ExitCode {
    match release_notes::of_this_version(root) {
        Ok(notes) => {
            println!("{notes}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("xtask release-notes: {error}");
            ExitCode::FAILURE
        }
    }
}

fn write_surface(root: &Path) -> ExitCode {
    match surface::write(root) {
        Ok(changes) if changes.is_empty() => {
            println!(
                "{} and {} are up to date.",
                surface::FILE,
                surface::SETTINGS
            );
            ExitCode::SUCCESS
        }
        Ok(changes) => {
            println!("rendered {} and {}", surface::FILE, surface::SETTINGS);
            for change in changes {
                println!("  {change}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("xtask surface: {error}");
            ExitCode::FAILURE
        }
    }
}

fn check_surface(root: &Path) -> ExitCode {
    match surface::changes(root) {
        Ok(changes) if changes.is_empty() => {
            println!(
                "{} and {} are what the code says.",
                surface::FILE,
                surface::SETTINGS
            );
            ExitCode::SUCCESS
        }
        Ok(changes) => {
            eprintln!(
                "The code changes what others rely on. Look at each line, then run cargo xtask surface and commit {} and {}:",
                surface::FILE,
                surface::SETTINGS
            );
            for change in changes {
                eprintln!("  {change}");
            }
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("xtask surface: {error}");
            ExitCode::FAILURE
        }
    }
}
