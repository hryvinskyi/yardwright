//! Packages of PHP.

use serde_json::{Map, Value};

use super::npm::led_elsewhere;
use super::{Ecosystem, Meant, Offer, Package, Place, Script};
use crate::check_words::Judges;
use crate::found::{Certainty, NotRead, Stage};
use crate::wording::line_of;

pub(super) struct Composer;

const MANIFEST: &str = "composer.json";
const LOCK: &str = "composer.lock";

/// Programs that a package installs and that judge it, each with how it is run and the files that set it up.
const TOOLS: [(&str, &str, &[&str]); 3] = [
    (
        "phpunit",
        "vendor/bin/phpunit",
        &["phpunit.xml", "phpunit.xml.dist", "phpunit.dist.xml"],
    ),
    (
        "phpstan",
        "vendor/bin/phpstan analyse",
        &["phpstan.neon", "phpstan.neon.dist", "phpstan.dist.neon"],
    ),
    (
        "psalm",
        "vendor/bin/psalm",
        &["psalm.xml", "psalm.xml.dist"],
    ),
];

/// More such programs that a workflow may run.
const MORE_TOOLS: [&str; 4] = ["deptrac", "parallel-lint", "pest", "phpcs"];

impl Ecosystem for Composer {
    fn kind(&self) -> &'static str {
        "composer"
    }

    fn manifests(&self) -> &'static [&'static str] {
        &[MANIFEST]
    }

    fn opens(&self) -> &'static [&'static str] {
        &[MANIFEST]
    }

    fn covers(&self) -> &'static [&'static str] {
        &["php", "phtml", "twig"]
    }

    fn package(&self, at: &Place<'_>) -> Result<Package, NotRead> {
        let text = at.text()?;
        let manifest: Map<String, Value> =
            serde_json::from_str(&text).map_err(|error| NotRead::Malformed(error.to_string()))?;
        let scripts = scripts(&manifest, &text, at);
        let lock = if at.has(LOCK) { LOCK } else { MANIFEST };
        let mut offers = vec![offer(
            Stage::Prepare,
            "",
            "composer install --no-interaction",
            lock,
            at,
        )];
        for (name, command, files) in TOOLS {
            let is_in_a_script = scripts
                .iter()
                .flat_map(|script| &script.does)
                .any(|does| does.contains(name));
            let file = files.iter().find(|file| at.has(file));
            if let (Some(file), false) = (file, is_in_a_script) {
                offers.push(offer(Stage::Check, name, command, file, at));
            }
        }
        let name = manifest.get("name").and_then(Value::as_str);
        Ok(Package {
            name: name.map(str::to_owned),
            members: members(&manifest),
            runners: vec!["composer run-script".to_owned()],
            scripts,
            offers,
            ..Package::default()
        })
    }

    fn meant<'a>(&self, words: &[&'a str]) -> Option<Meant<'a>> {
        let judged = |name| Some(Meant::Judged { folder: "", name });
        match words {
            ["composer", rest @ ..] => {
                let rest = without_quiet(rest);
                let (folder, rest) = led_elsewhere(rest, &["--working-dir", "-d"]);
                let script = |name: &'a str, rest: &[&'a str]| {
                    Some(Meant::Script {
                        folder,
                        name,
                        rest: rest.to_vec(),
                    })
                };
                match without_quiet(rest) {
                    ["install" | "i", ..] => Some(Meant::Ready { folder }),
                    [name @ ("validate" | "audit"), ..] => Some(Meant::Judged { folder, name }),
                    ["run" | "run-script", name, rest @ ..] => script(name, rest),
                    [name, rest @ ..] => script(name, rest),
                    [] => None,
                }
            }
            ["php", program, ..] | [program, ..] => {
                let name = program.strip_prefix("./").unwrap_or(program);
                let name = name.strip_prefix("vendor/bin/")?;
                let known = TOOLS.iter().map(|(name, ..)| *name).chain(MORE_TOOLS);
                known
                    .into_iter()
                    .any(|known| known == name)
                    .then(|| judged(name))?
            }
            [] => None,
        }
    }
}

/// The `words` after options that change nothing of what the program does.
fn without_quiet<'a, 'w>(words: &'w [&'a str]) -> &'w [&'a str] {
    const QUIET: [&str; 5] = ["-n", "--no-interaction", "-q", "--quiet", "--no-ansi"];
    match words {
        [first, rest @ ..] if QUIET.contains(first) => without_quiet(rest),
        words => words,
    }
}

fn offer(stage: Stage, name: &str, command: &str, file: &str, at: &Place<'_>) -> Offer {
    Offer {
        stage,
        name: name.to_owned(),
        commands: vec![command.to_owned()],
        does: Vec::new(),
        said_by: vec![at.source(file, None)],
        certainty: Certainty::Usual,
        judges: Judges::Surely,
    }
}

/// The patterns of the folders that the package installs others from.
fn members(manifest: &Map<String, Value>) -> Vec<String> {
    let Some(repositories) = manifest.get("repositories") else {
        return Vec::new();
    };
    // They stand in a list or under names.
    let listed = repositories.as_array().into_iter().flatten();
    let named = repositories.as_object().into_iter().flat_map(Map::values);
    let folders = listed.chain(named).filter_map(|repository| {
        let is_folder = repository.get("type")?.as_str()? == "path";
        repository.get("url")?.as_str().filter(|_| is_folder)
    });
    folders.map(str::to_owned).collect()
}

fn scripts(manifest: &Map<String, Value>, text: &str, at: &Place<'_>) -> Vec<Script> {
    let scripts = manifest.get("scripts").and_then(Value::as_object);
    let named = scripts.into_iter().flatten().filter_map(|(name, does)| {
        let does = match does.as_array() {
            Some(steps) => {
                let steps: Option<Vec<&str>> = steps.iter().map(Value::as_str).collect();
                steps?.join(" && ")
            }
            None => does.as_str()?.to_owned(),
        };
        Some(Script {
            name: name.clone(),
            does: vec![does],
            said_by: at.source(MANIFEST, line_of(text, "scripts", name)),
        })
    });
    named.collect()
}
