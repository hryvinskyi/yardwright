//! Packages of PHP.

use serde_json::{Map, Value};

use super::npm::led_elsewhere;
use super::{Ecosystem, Meant, Offer, Package, Place, Script};
use crate::check_words::{Judges, is_no_check, judges};
use crate::found::{Certainty, NotRead, Stage};
use crate::wording::lines_of;

pub(super) struct Composer;

const MANIFEST: &str = "composer.json";
const LOCK: &str = "composer.lock";

/// A program that judges the package which installs it.
struct Tool {
    name: &'static str,
    /// The package that brings it along.
    package: &'static str,
    command: &'static str,
    /// The files that set it up.
    files: &'static [&'static str],
}

const TOOLS: [Tool; 3] = [
    Tool {
        name: "phpunit",
        package: "phpunit/phpunit",
        command: "vendor/bin/phpunit",
        files: &["phpunit.xml", "phpunit.xml.dist", "phpunit.dist.xml"],
    },
    Tool {
        name: "phpstan",
        package: "phpstan/phpstan",
        command: "vendor/bin/phpstan analyse",
        files: &["phpstan.neon", "phpstan.neon.dist", "phpstan.dist.neon"],
    },
    Tool {
        name: "psalm",
        package: "vimeo/psalm",
        command: "vendor/bin/psalm",
        files: &["psalm.xml", "psalm.xml.dist"],
    },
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
        let proposed = scripts
            .iter()
            .filter(|script| matches!(judges(&script.name), Judges::Surely | Judges::Perhaps));
        let proposed: Vec<&String> = proposed.flat_map(|script| &script.does).collect();
        for tool in TOOLS.iter().filter(|tool| installs(&manifest, tool)) {
            let is_in_a_script = proposed.iter().any(|does| does.contains(tool.name));
            let file = tool.files.iter().find(|file| at.has(file));
            if let (Some(file), false) = (file, is_in_a_script) {
                offers.push(offer(Stage::Check, tool.name, tool.command, file, at));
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
                let (folder, rest) = led_elsewhere(rest, &["--working-dir", "-d"], |_| true);
                let script = |name: &'a str, rest: &[&'a str]| {
                    Some(Meant::Script {
                        folder,
                        name,
                        rest: rest.to_vec(),
                    })
                };
                match without_quiet(&rest) {
                    ["install" | "i", ..] => Some(Meant::Ready { folder }),
                    [name @ ("validate" | "audit"), rest @ ..] => {
                        (!is_no_check(rest)).then_some(Meant::Judged { folder, name })
                    }
                    ["run" | "run-script", name, rest @ ..] => script(name, rest),
                    [name, rest @ ..] => script(name, rest),
                    [] => None,
                }
            }
            ["php", program, rest @ ..] | [program, rest @ ..] => {
                let name = program.strip_prefix("./").unwrap_or(program);
                let name = name.strip_prefix("vendor/bin/")?;
                let mut known = TOOLS.iter().map(|tool| tool.name).chain(MORE_TOOLS);
                (known.any(|known| known == name) && is_judging(name, rest))
                    .then(|| judged(name))?
            }
            [] => None,
        }
    }
}

/// Whether the package installs the `tool`, and where programs are usually installed.
fn installs(manifest: &Map<String, Value>, tool: &Tool) -> bool {
    let is_moved = manifest.get("config").is_some_and(|config| {
        let mut folders = ["bin-dir", "vendor-dir"].into_iter();
        folders.any(|folder| config.get(folder).is_some())
    });
    let mut lists = ["require", "require-dev"]
        .into_iter()
        .filter_map(|list| manifest.get(list));
    !is_moved && lists.any(|list| list.get(tool.package).is_some())
}

/// Whether the program `name` judges something when it is given these `words`.
fn is_judging(name: &str, words: &[&str]) -> bool {
    let is_analysis = |word: &&str| matches!(*word, "analyse" | "analyze");
    let does = match name {
        "phpstan" => words.iter().any(is_analysis) && !words.contains(&"-b"),
        "deptrac" => words
            .first()
            .is_none_or(|first| first.starts_with('-') || is_analysis(first)),
        "phpcs" => !words
            .iter()
            .any(|word| *word == "-i" || word.starts_with("--config-")),
        _ => true,
    };
    does && !is_no_check(words)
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
    let lines = lines_of(text, "scripts");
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
            said_by: at.source(MANIFEST, lines.get(name.as_str()).copied()),
        })
    });
    named.collect()
}
