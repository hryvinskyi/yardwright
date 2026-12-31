//! Packages of Rust.

use toml::{Table, Value};

use super::{Ecosystem, Meant, Offer, Package, Place};
use crate::check_words::Judges;
use crate::found::{Certainty, NotRead, Stage};
use crate::tree::parted;

pub(super) struct Cargo;

const MANIFEST: &str = "Cargo.toml";

/// The lists of dependencies of a manifest.
const DEPENDENCIES: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

impl Ecosystem for Cargo {
    fn kind(&self) -> &'static str {
        "cargo"
    }

    fn manifests(&self) -> &'static [&'static str] {
        &[MANIFEST]
    }

    fn opens(&self) -> &'static [&'static str] {
        &[MANIFEST]
    }

    fn covers(&self) -> &'static [&'static str] {
        &["rs"]
    }

    fn package(&self, at: &Place<'_>) -> Result<Package, NotRead> {
        let manifest: Table = at
            .text()?
            .parse()
            .map_err(|error: toml::de::Error| NotRead::Malformed(error.message().to_owned()))?;
        let own = manifest.get("package").and_then(Value::as_table);
        let name = own.and_then(|own| own.get("name")).and_then(Value::as_str);
        let workspace = manifest.get("workspace").and_then(Value::as_table);
        let mut package = Package {
            name: name.map(str::to_owned),
            ..Package::default()
        };
        if let Some(workspace) = workspace {
            package.members = texts(workspace.get("members"));
            // Packages that it depends on by their folders belong to it as well.
            package.members.extend(folders_depended_on(&manifest));
            package.members.extend(folders_depended_on(workspace));
            package.strangers = texts(workspace.get("exclude"));
        }
        let command = match (workspace, own) {
            (Some(_), _) => "cargo test --workspace",
            (None, Some(_)) => "cargo test",
            (None, None) => return Ok(package),
        };
        package.offers.push(Offer {
            stage: Stage::Check,
            name: "test".to_owned(),
            commands: vec![command.to_owned()],
            does: Vec::new(),
            said_by: vec![at.source(MANIFEST, None)],
            certainty: Certainty::Usual,
            judges: Judges::Surely,
        });
        Ok(package)
    }

    fn meant<'a>(&self, words: &[&'a str]) -> Option<Meant<'a>> {
        let ["cargo", rest @ ..] = words else {
            return None;
        };
        let rest = match rest {
            [toolchain, rest @ ..] if toolchain.starts_with('+') => rest,
            rest => rest,
        };
        let [name, options @ ..] = rest else {
            return None;
        };
        let has = |option: &str| options.contains(&option);
        let judges = match *name {
            "test" => !has("--no-run"),
            "clippy" => !has("--fix"),
            "fmt" => has("--check"),
            "deny" => has("check"),
            "nextest" => has("run") && !has("--no-run"),
            "check" | "audit" => true,
            _ => false,
        };
        let folder = match options
            .iter()
            .position(|option| *option == "--manifest-path")
        {
            Some(at) => options.get(at + 1).copied()?,
            None => options
                .iter()
                .find_map(|option| option.strip_prefix("--manifest-path="))
                .unwrap_or_default(),
        };
        judges.then_some(Meant::Judged {
            folder: parted(folder).0,
            name,
        })
    }
}

fn texts(list: Option<&Value>) -> Vec<String> {
    let list = list.and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Value::as_str).map(str::to_owned).collect()
}

fn folders_depended_on(manifest: &Table) -> Vec<String> {
    let lists = DEPENDENCIES
        .iter()
        .filter_map(|name| manifest.get(*name))
        .filter_map(Value::as_table);
    lists
        .flat_map(Table::values)
        .filter_map(|dependency| dependency.get("path"))
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}
