//! Packages of JavaScript and TypeScript, whichever program installs them.

use serde_json::{Map, Value};

use super::{Ecosystem, Meant, Offer, Package, Place, Script};
use crate::check_words::{Judges, is_no_check};
use crate::found::{Certainty, NotRead, Stage};
use crate::wording::lines_of;
use crate::yaml;

pub(super) struct Npm;

const MANIFEST: &str = "package.json";
const PNPM_WORKSPACE: &str = "pnpm-workspace.yaml";

/// The programs that install packages, each with the files where it writes down what it installed.
const PROGRAMS: [(&str, &[&str]); 4] = [
    ("npm", &["package-lock.json", "npm-shrinkwrap.json"]),
    ("pnpm", &["pnpm-lock.yaml"]),
    ("yarn", &["yarn.lock"]),
    ("bun", &["bun.lock", "bun.lockb"]),
];

/// Options with a word after them that change how packages are installed, and not which.
const WITH_VALUE: [&str; 9] = [
    "--cache",
    "--cache-folder",
    "--loglevel",
    "--mutex",
    "--network-concurrency",
    "--network-timeout",
    "--registry",
    "--reporter",
    "--store-dir",
];

/// What `npm init` writes in the place of a test.
const NO_TEST: &str = "no test specified";

impl Ecosystem for Npm {
    fn kind(&self) -> &'static str {
        "npm"
    }

    fn manifests(&self) -> &'static [&'static str] {
        &[MANIFEST]
    }

    fn opens(&self) -> &'static [&'static str] {
        &[MANIFEST, PNPM_WORKSPACE]
    }

    fn covers(&self) -> &'static [&'static str] {
        &[
            "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "vue", "svelte", "css", "scss",
            "less", "html",
        ]
    }

    fn package(&self, at: &Place<'_>) -> Result<Package, NotRead> {
        let text = at.text()?;
        let manifest: Map<String, Value> =
            serde_json::from_str(&text).map_err(|error| NotRead::Malformed(error.to_string()))?;
        let installers = Installers::of(&manifest, at);
        let (members, strangers) = members(&manifest, at);
        let name = manifest.get("name").and_then(Value::as_str);
        Ok(Package {
            name: name.map(str::to_owned),
            members,
            strangers,
            runners: installers.each(|program| format!("{program} run")),
            is_undecided: installers.is_undecided,
            scripts: scripts(&manifest, &text, at),
            offers: installers.ready(&manifest, at).into_iter().collect(),
            contradicting: if installers.programs.len() > 1 {
                installers.files
            } else {
                Vec::new()
            },
        })
    }

    fn meant<'a>(&self, words: &[&'a str]) -> Option<Meant<'a>> {
        let [program, rest @ ..] = words else {
            return None;
        };
        let elsewhere: &[&str] = match *program {
            "npm" => &["--prefix", "-C"],
            "pnpm" => &["--dir", "-C"],
            "yarn" | "bun" => &["--cwd"],
            _ => return None,
        };
        // Only this one takes options for itself that stand after the name of a script.
        let is_own = |word: &str| {
            *program == "npm" || word.starts_with('-') || matches!(word, "ci" | "install" | "i")
        };
        let (folder, rest) = led_elsewhere(rest, elsewhere, is_own);
        let script = |name: &'a str, rest: &[&'a str]| {
            Some(Meant::Script {
                folder,
                name,
                rest: rest.to_vec(),
            })
        };
        match &*rest {
            [] if *program == "yarn" => Some(Meant::Ready { folder }),
            ["ci" | "install" | "i", rest @ ..] => {
                // It installs something else when it is told what, or for the whole machine.
                let is_value = |at: usize| at > 0 && WITH_VALUE.contains(&rest[at - 1]);
                let is_more = |(at, word): (usize, &&str)| {
                    matches!(*word, "-g" | "--global") || !word.starts_with('-') && !is_value(at)
                };
                let mut rest = rest.iter().enumerate();
                (!rest.any(is_more)).then_some(Meant::Ready { folder })
            }
            ["run" | "run-script", name, rest @ ..] => script(name, rest),
            // The program has tests of its own, which are no script.
            ["test", rest @ ..] if *program == "bun" => {
                (!is_no_check(rest)).then_some(Meant::Judged {
                    folder,
                    name: "test",
                })
            }
            ["test" | "t", rest @ ..] => script("test", rest),
            // These two also take the name of a script alone.
            [name, rest @ ..] if matches!(*program, "yarn" | "pnpm") => script(name, rest),
            _ => None,
        }
    }
}

/// The folder that one of the `options` among `words` leads to, and the words without it. The words for the
/// program itself end at `--`, or with the last that `is_own`.
pub(super) fn led_elsewhere<'a>(
    words: &[&'a str],
    options: &[&str],
    is_own: impl Fn(&str) -> bool,
) -> (&'a str, Vec<&'a str>) {
    let mut left = words.to_vec();
    let own = words
        .iter()
        .take_while(|word| **word != "--" && is_own(word));
    for (at, word) in own.enumerate() {
        if options.contains(word) {
            let Some(folder) = words.get(at + 1) else {
                break;
            };
            left.drain(at..=at + 1);
            return (folder, left);
        }
        if let Some((option, folder)) = word.split_once('=')
            && options.contains(&option)
        {
            left.remove(at);
            return (folder, left);
        }
    }
    ("", left)
}

/// The programs that may install a package.
struct Installers {
    programs: Vec<&'static str>,
    /// The files that say so.
    files: Vec<String>,
    /// Whether nothing says so.
    is_undecided: bool,
}

impl Installers {
    fn of(manifest: &Map<String, Value>, at: &Place<'_>) -> Self {
        let known = |wanted: &str| {
            let mut programs = PROGRAMS.iter().map(|(program, _)| *program);
            programs.find(|program| *program == wanted)
        };
        let wanted = manifest.get("packageManager").and_then(Value::as_str);
        let wanted = wanted.and_then(|wanted| known(wanted.split('@').next().unwrap_or(wanted)));
        let mut installers = Self {
            programs: Vec::from_iter(wanted),
            files: Vec::new(),
            is_undecided: false,
        };
        for (program, files) in PROGRAMS {
            // A file of a program that the package does not want is left over.
            let is_wanted = wanted.is_none_or(|wanted| wanted == program);
            let found = files.iter().find(|file| is_wanted && at.has(file));
            if let Some(file) = found {
                installers.files.push((*file).to_owned());
                if wanted.is_none() {
                    installers.programs.push(program);
                }
            }
        }
        if installers.programs.is_empty() {
            let scripts = manifest.get("scripts");
            let has = |name: &String| scripts.is_some_and(|all| all.get(name).is_some());
            let mut used = at.used.iter();
            let used = used.find(|used| used.script.as_ref().is_none_or(has));
            let used = used.and_then(|used| known(&used.program));
            installers.is_undecided = used.is_none();
            installers.programs.push(used.unwrap_or("npm"));
        }
        installers
    }

    fn each(&self, command: impl Fn(&str) -> String) -> Vec<String> {
        self.programs
            .iter()
            .map(|program| command(program))
            .collect()
    }

    /// What installs the package's dependencies, when it has any.
    fn ready(&self, manifest: &Map<String, Value>, at: &Place<'_>) -> Option<Offer> {
        const NEEDS: [&str; 4] = [
            "dependencies",
            "devDependencies",
            "optionalDependencies",
            "workspaces",
        ];
        if self.files.is_empty() && !NEEDS.iter().any(|need| manifest.contains_key(*need)) {
            return None;
        }
        let is_locked = |program: &str| {
            let files = PROGRAMS.iter().find(|(known, _)| *known == program);
            files.is_some_and(|(_, files)| files.iter().any(|file| at.has(file)))
        };
        let wanted = manifest.get("packageManager").and_then(Value::as_str);
        // From its second version on, yarn has other options.
        let is_later_yarn = at.has(".yarnrc.yml")
            || wanted.is_some_and(|wanted| {
                wanted.starts_with("yarn@") && !wanted.starts_with("yarn@1.")
            });
        // None of these changes the file of what was installed, or writes one.
        let commands = self.each(|program| {
            let command = match (program, is_locked(program)) {
                ("pnpm", true) => "pnpm install --frozen-lockfile",
                ("pnpm", false) => "pnpm install --no-lockfile",
                ("yarn", _) if is_later_yarn => "yarn install --immutable",
                ("yarn", true) => "yarn install --frozen-lockfile",
                ("yarn", false) => "yarn install --no-lockfile",
                ("bun", true) => "bun install --frozen-lockfile",
                ("bun", false) => "bun install --no-save",
                (_, true) => "npm ci",
                (_, false) => "npm install --no-package-lock",
            };
            command.to_owned()
        });
        let mut said_by: Vec<_> = self
            .files
            .iter()
            .map(|file| at.source(file, None))
            .collect();
        if said_by.is_empty() {
            said_by.push(at.source(MANIFEST, None));
        }
        Some(Offer {
            stage: Stage::Prepare,
            name: String::new(),
            certainty: Certainty::Usual,
            commands,
            does: Vec::new(),
            said_by,
            judges: Judges::Surely,
        })
    }
}

/// The patterns of the folders whose packages belong to this one, and of those that do not.
fn members(manifest: &Map<String, Value>, at: &Place<'_>) -> (Vec<String>, Vec<String>) {
    let own = manifest.get("workspaces");
    let own = own.and_then(|own| own.as_array().or_else(|| own.get("packages")?.as_array()));
    let own = own.into_iter().flatten().filter_map(Value::as_str);
    let mut patterns: Vec<String> = own.map(str::to_owned).collect();
    let workspace = at.beside(PNPM_WORKSPACE).and_then(|text| {
        let malformed = |why| at.tell(PNPM_WORKSPACE, NotRead::Malformed(why));
        yaml::Value::read(&text).map_err(malformed).ok()
    });
    if let Some(packages) = workspace.as_ref().and_then(|own| own.at("packages")) {
        let packages = packages.values().iter().filter_map(yaml::Value::text);
        patterns.extend(packages.map(str::to_owned));
    }
    let (strangers, members): (Vec<_>, Vec<_>) = patterns
        .into_iter()
        .partition(|pattern| pattern.starts_with('!'));
    let strangers = strangers
        .iter()
        .filter_map(|pattern| pattern.strip_prefix('!'));
    (members, strangers.map(str::to_owned).collect())
}

fn scripts(manifest: &Map<String, Value>, text: &str, at: &Place<'_>) -> Vec<Script> {
    let Some(scripts) = manifest.get("scripts").and_then(Value::as_object) else {
        return Vec::new();
    };
    let lines = lines_of(text, "scripts");
    let does = |name: &str| scripts.get(name).and_then(Value::as_str);
    let named = scripts.keys().filter_map(|name| {
        let own = does(name).filter(|own| !own.contains(NO_TEST))?;
        let (before, after) = (format!("pre{name}"), format!("post{name}"));
        let all = [does(&before), Some(own), does(&after)];
        Some(Script {
            name: name.clone(),
            does: all.into_iter().flatten().map(str::to_owned).collect(),
            said_by: at.source(MANIFEST, lines.get(name.as_str()).copied()),
        })
    });
    named.collect()
}
