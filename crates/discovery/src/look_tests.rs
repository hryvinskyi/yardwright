use std::cell::RefCell;
use std::collections::BTreeMap;

use super::*;
use crate::found::{Certainty, Proposal, Runs, Source, Stage};
use crate::told::{ToldCommand, ToldComponent};

const CI: &str = ".github/workflows/ci.yml";

/// A project whose files are in memory.
#[derive(Default)]
struct Sample {
    files: BTreeMap<String, String>,
    opened: RefCell<Vec<String>>,
    told: Vec<Told>,
}

impl Files for Sample {
    fn read(&self, name: &str) -> Result<String, NotRead> {
        self.opened.borrow_mut().push(name.to_owned());
        Ok(self.files[name].clone())
    }
}

impl Sample {
    fn of(files: &[(&str, &str)]) -> Self {
        let files = files
            .iter()
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()));
        Self {
            files: files.collect(),
            ..Self::default()
        }
    }

    /// With a workflow whose commands these are, one step each.
    fn run_by_ci(mut self, commands: &[&str]) -> Self {
        let mut text = "jobs:\n  all:\n    steps:\n".to_owned();
        for command in commands {
            text.push_str(&format!("      - run: {command}\n"));
        }
        self.files.insert(CI.to_owned(), text);
        self
    }

    fn found(&self) -> Found {
        let project = Project {
            files: self,
            is_seen_whole: &|text| !text.contains('\u{200b}'),
            bounds: Bounds {
                command_bytes: 200,
                name_chars: 24,
            },
            told: &self.told,
        };
        look(self.files.keys().cloned(), &project)
    }
}

/// Each component with what it holds.
fn components(found: &Found) -> Vec<(&str, &str, usize)> {
    let components = found.components.iter().map(|component| {
        let (Holds::Packages(held) | Holds::Documents(held)) = component.holds;
        (component.root.as_str(), component.kind.as_str(), held)
    });
    components.collect()
}

/// The commands of a proposal, one after another.
fn commands(proposal: &Proposal) -> String {
    let commands: Vec<_> = proposal
        .commands
        .iter()
        .map(|command| &*command.text)
        .collect();
    commands.join(" | ")
}

/// Each proposal by its name and command, with a mark at a good first answer.
fn proposals(found: &Found) -> Vec<String> {
    let proposals = found.proposals.iter().map(|proposal| {
        let mark = if proposal.is_recommended { "* " } else { "" };
        format!("{mark}{} = {}", proposal.id, commands(proposal))
    });
    proposals.collect()
}

fn said_by(proposal: &Proposal) -> Vec<String> {
    let sources = proposal.said_by.iter().map(|source| match source.line {
        Some(line) => format!("{}:{line}", source.file),
        None => source.file.clone(),
    });
    sources.collect()
}

#[test]
fn a_workspace_a_package_beside_it_and_documents_are_three_components() {
    let sample = Sample::of(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\"crates/alone\"]",
        ),
        ("crates/one/Cargo.toml", "[package]\nname = \"one\""),
        ("crates/one/README.md", ""),
        ("crates/two/Cargo.toml", "[package]\nname = \"two\""),
        ("crates/alone/Cargo.toml", "[package]\nname = \"alone\""),
        ("web/package.json", r#"{ "name": "example-web" }"#),
        ("web/node_modules/other/package.json", "{}"),
        ("docs/index.md", ""),
        ("docs/schemas/one.json", ""),
        ("docs/more/two.md", ""),
    ]);
    let found = sample.found();
    let expected = [
        ("", "cargo", 2),
        ("docs", "documents", 2),
        ("web", "npm", 0),
        ("crates/alone", "cargo", 0),
    ];
    assert_eq!(components(&found), expected);
    assert_eq!(found.not_looked_at.passed_over, 1);
    // What belongs to another package is counted without a look into it.
    let opened = ["Cargo.toml", "crates/alone/Cargo.toml", "web/package.json"];
    assert_eq!(*sample.opened.borrow(), opened);
}

#[test]
fn packages_of_two_kinds_in_one_folder_have_commands_of_different_names() {
    let php = r#"{
        "name": "acme/widgets",
        "repositories": [{ "type": "path", "url": "packages/*" }, { "type": "vcs", "url": "sites/*" }],
        "require-dev": { "phpunit/phpunit": "^12.0", "phpstan/phpstan": "^2.1" },
        "scripts": { "test": ["@php vendor/bin/phpunit", "@lint"], "post-install-cmd": "true" }
    }"#;
    let mut sample = Sample::of(&[
        ("composer.json", php),
        ("composer.lock", ""),
        ("phpunit.xml.dist", ""),
        ("phpstan.neon", ""),
        (
            "package.json",
            r#"{ "scripts": { "test": "node --test" } }"#,
        ),
        (
            "docs-site/package.json",
            r#"{ "scripts": { "test": "vitest run" } }"#,
        ),
    ]);
    for package in 0..12 {
        let name = format!("packages/part-{package}/composer.json");
        sample.files.insert(name, "{}".to_owned());
    }
    let found = sample.found();
    let expected = [
        ("", "composer", 12),
        ("", "npm", 0),
        ("docs-site", "npm", 0),
    ];
    assert_eq!(components(&found), expected);
    let expected = [
        "* prepare:.:composer = composer install --no-interaction",
        "* check:.:composer:phpstan = vendor/bin/phpstan analyse",
        "* check:.:composer:test = composer run-script test",
        "* check:.:npm:test = npm run test",
        "* check:docs-site:npm:test = cd docs-site && npm run test",
    ];
    assert_eq!(proposals(&found), expected);
    let rows: Vec<_> = found
        .proposals
        .iter()
        .map(|proposal| &*proposal.row)
        .collect();
    assert_eq!(
        rows,
        ["composer", "phpstan", "test", "test-npm", "docs-site-test"]
    );
    let test = &found.proposals[2];
    let runs = Runs {
        text: "@php vendor/bin/phpunit && @lint".to_owned(),
        more: 0,
    };
    assert_eq!(test.runs, [runs]);
    assert_eq!(said_by(test), ["composer.json:5"]);
}

#[test]
fn a_tool_is_proposed_where_the_package_installs_it_and_no_proposed_script_runs_it() {
    let proposed = |manifest: &str| {
        let files = [("composer.json", manifest), ("phpunit.xml", "")];
        let found = Sample::of(&files).found();
        let ids = found.proposals.iter().map(|one| one.id.clone());
        ids.collect::<Vec<_>>()
    };
    let (ready, tool) = ("prepare:.:composer", "check:.:composer:phpunit");
    for (manifest, others) in [
        // No script that a person is advised to take runs the tool.
        (
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "scripts": {
                "coverage": "phpunit --coverage-text" } }"#,
            vec![ready, tool],
        ),
        (
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "scripts": {
                "test:coverage": "phpunit --coverage-text" } }"#,
            vec![ready, tool, "check:.:composer:test:coverage"],
        ),
        (
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "scripts": {
                "test": "phpunit --version && ./check" } }"#,
            vec![ready, tool, "check:.:composer:test"],
        ),
        (
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "scripts": {
                "test": ["@composer validate", "@test:unit"], "test:unit": "phpunit" } }"#,
            vec![ready, "check:.:composer:test", "check:.:composer:test:unit"],
        ),
        (
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "scripts": {
                "test": "@composer run test:unit", "test:unit": "phpunit" } }"#,
            vec![ready, "check:.:composer:test", "check:.:composer:test:unit"],
        ),
        (
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "scripts": { "test": "phpunit" } }"#,
            vec![ready, "check:.:composer:test"],
        ),
        (
            r#"{ "require-dev": { "symfony/phpunit-bridge": "^7.0" } }"#,
            vec![ready],
        ),
        (
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "config": { "bin-dir": "bin" } }"#,
            vec![ready],
        ),
        (
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "config": { "vendor-dir": "lib" } }"#,
            vec![ready],
        ),
        (
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "config": { "bin-dir": "vendor/bin/" } }"#,
            vec![ready, tool],
        ),
    ] {
        assert_eq!(proposed(manifest), others, "{manifest}");
    }
    let files = [
        (
            "composer.json",
            r#"{ "require-dev": { "phpunit/phpunit": "^12.0" }, "scripts": {
                "test:unit": "phpunit --testsuite unit" } }"#,
        ),
        ("phpunit.xml", ""),
    ];
    let found = Sample::of(&files).run_by_ci(&["composer test:unit"]);
    let expected = [
        "* prepare:.:composer = composer install --no-interaction",
        "* check:.:composer:test:unit = composer run-script test:unit",
    ];
    assert_eq!(proposals(&found.found()), expected);
}

#[test]
fn a_command_that_judges_nothing_is_no_check_though_its_program_judges() {
    let files = [
        ("Cargo.toml", "[package]\nname = \"widgets\""),
        ("composer.json", r#"{ "scripts": { "test": "phpunit" } }"#),
        ("package.json", r#"{ "scripts": { "lint": "eslint ." } }"#),
        ("package-lock.json", ""),
    ];
    let nothing = [
        "cargo clippy --version",
        "cargo clippy --fix --allow-dirty",
        "cargo test --no-run",
        "cargo test -- --list",
        "cargo audit fix",
        "composer audit --help",
        "composer test -- --list-tests",
        "vendor/bin/phpunit --version",
        "vendor/bin/phpunit --atleast-version 12",
        "vendor/bin/phpunit --warm-coverage-cache",
        "vendor/bin/phpstan clear-result-cache",
        "vendor/bin/phpstan analyse --generate-baseline",
        "vendor/bin/phpstan analyse -b",
        "vendor/bin/psalm --alter --issues=all",
        "vendor/bin/psalm --set-baseline=known.xml",
        "vendor/bin/deptrac init",
        "vendor/bin/phpcs --config-set colors 1",
        "npm run lint -- --fix",
        "npm run lint -- --watch",
    ];
    let alone = Sample::of(&files).found().proposals;
    let found = Sample::of(&files).run_by_ci(&nothing).found();
    assert_eq!(found.proposals, alone);
    assert_eq!(
        found.not_looked_at.commands,
        [(CI.to_owned(), nothing.len())]
    );

    let judging = [
        "cargo test --release",
        "vendor/bin/phpstan analyse --no-progress",
        "vendor/bin/phpstan --memory-limit=1G",
        "vendor/bin/deptrac --no-cache",
        "npm run lint -- --watch=false",
        "npm run lint -- --watch false",
        "npm run lint -- --fix-dry-run",
        "npm run lint -w web",
    ];
    let found = Sample::of(&files).run_by_ci(&judging).found();
    let run = found.proposals.iter().filter(|one| one.in_workflow);
    assert_eq!(run.map(commands).collect::<Vec<_>>(), judging);
}

#[test]
fn a_project_without_a_package_has_nothing_to_run() {
    assert_eq!(Sample::of(&[]).found(), Found::default());

    let documents = [
        ("README.md", ""),
        ("LICENSE", ""),
        ("one/two.md", ""),
        ("one/three.png", ""),
    ];
    let found = Sample::of(&documents).found();
    assert_eq!(components(&found), [("", "documents", 2)]);
    assert_eq!((found.proposals, found.uncovered), (Vec::new(), Vec::new()));

    let found = Sample::of(&[
        ("main.zig", ""),
        ("lib/a.zig", ""),
        ("run.sh", ""),
        ("a.json", ""),
    ])
    .found();
    let uncovered: Vec<_> = found
        .uncovered
        .iter()
        .map(|end| (&*end.extension, end.files))
        .collect();
    assert_eq!(uncovered, [("zig", 2), ("sh", 1)]);
    assert_eq!(
        (found.components, found.proposals),
        (Vec::new(), Vec::new())
    );
}

#[test]
fn a_kind_known_by_name_is_one_component_that_nothing_judges() {
    let files = [
        ("go.mod", ""),
        ("tools/go.mod", ""),
        ("main.go", ""),
        ("tools/run.py", ""),
    ];
    let found = Sample::of(&files).found();
    assert_eq!(components(&found), [("", "go", 1)]);
    assert!(!found.components[0].is_known);
    assert_eq!(found.proposals, []);
    assert_eq!(found.uncovered[0].extension, "py");
}

#[test]
fn a_package_that_two_programs_may_install_leaves_the_choice_to_a_person() {
    let manifest = r#"{ "scripts": { "test": "node --test" } }"#;
    let mut sample = Sample::of(&[
        ("tools/package.json", manifest),
        ("tools/package-lock.json", ""),
        ("tools/yarn.lock", ""),
    ]);
    let found = sample.found();
    let expected = [
        "prepare:tools:npm = cd tools && npm ci | cd tools && yarn install --frozen-lockfile",
        "check:tools:npm:test = cd tools && npm run test | cd tools && yarn run test",
    ];
    assert_eq!(proposals(&found), expected);
    assert!(
        found
            .proposals
            .iter()
            .all(|one| one.certainty == Certainty::Unclear)
    );
    assert_eq!(found.questions[0].files, ["package-lock.json", "yarn.lock"]);

    let decided = r#"{ "packageManager": "yarn@4.1.0", "scripts": { "test": "node --test" } }"#;
    sample
        .files
        .insert("tools/package.json".to_owned(), decided.to_owned());
    let found = sample.found();
    let expected = [
        "* prepare:tools:npm = cd tools && yarn install --immutable",
        "* check:tools:npm:test = cd tools && yarn run test",
    ];
    assert_eq!(proposals(&found), expected);
    assert_eq!(found.questions, []);
}

#[test]
fn a_file_that_another_program_left_behind_decides_nothing_and_is_not_named() {
    let manifest = r#"{ "packageManager": "yarn@4.1.0", "dependencies": {} }"#;
    let files = [("package.json", manifest), ("package-lock.json", "")];
    let found = Sample::of(&files).found();
    assert_eq!(said_by(&found.proposals[0]), ["package.json"]);
}

#[test]
fn a_package_that_names_no_program_has_the_one_of_its_owner_or_else_of_a_workflow() {
    let test = r#"{ "scripts": { "test": "node --test" }, "dependencies": {} }"#;
    let workspace = [
        ("package.json", "{}"),
        ("pnpm-lock.yaml", ""),
        ("pnpm-workspace.yaml", "packages: [packages/*]"),
        ("packages/a/package.json", test),
    ];
    let run_by = |files: &[(&str, &str)], commands: &[&str]| {
        let found = Sample::of(files).run_by_ci(commands).found();
        let not_understood = found.not_looked_at.commands.first();
        (
            proposals(&found),
            not_understood.map_or(0, |(_, others)| *others),
        )
    };
    let ready = "* prepare:.:npm = pnpm install --frozen-lockfile".to_owned();
    let expected = [
        ready.clone(),
        "* check:packages/a:npm:test = cd packages/a && pnpm run test".to_owned(),
    ];
    let commands = [
        "pnpm --dir packages/a install",
        "pnpm --dir packages/a test",
    ];
    assert_eq!(run_by(&workspace, &commands), (expected.to_vec(), 0));
    // The project decides against what the workflow runs here.
    let commands = ["npm --prefix packages/a ci", "npm --prefix packages/a test"];
    assert_eq!(run_by(&workspace, &commands), (vec![ready], 2));

    let expected = [
        "* prepare:.:npm = bun install --no-save".to_owned(),
        "* check:.:npm:test = bun run test".to_owned(),
    ];
    let commands = [
        "yarn add example",
        "bun install",
        "bun run test",
        "npm test",
    ];
    assert_eq!(
        run_by(&[("package.json", test)], &commands),
        (expected.to_vec(), 2)
    );
}

#[test]
fn only_what_installs_the_packages_of_a_folder_makes_that_folder_ready() {
    let files = [
        ("package.json", "{}"),
        ("package-lock.json", ""),
        ("web/package.json", "{}"),
        ("web/package-lock.json", ""),
        ("composer.json", "{}"),
        ("tools/x/composer.json", "{}"),
    ];
    let ready = |command: &str| {
        let found = Sample::of(&files).run_by_ci(&[command]).found();
        let mut run = found.proposals.iter().filter(|one| one.in_workflow);
        run.next().map(|one| one.id.clone())
    };
    for (command, id) in [
        ("npm ci --no-audit", Some("prepare:.:npm")),
        ("npm ci --prefix web", Some("prepare:web:npm")),
        ("npm ci --loglevel error", Some("prepare:.:npm")),
        ("npm install -g", None),
        ("npm install --save-dev example", None),
        (
            "composer install --working-dir=tools/x",
            Some("prepare:tools/x:composer"),
        ),
        (
            "composer install -d tools/x",
            Some("prepare:tools/x:composer"),
        ),
    ] {
        assert_eq!(ready(command).as_deref(), id, "{command}");
    }
}

#[test]
fn a_script_is_proposed_by_the_words_of_its_name() {
    let manifest = r#"{ "scripts": {
        "test": "echo \"Error: no test specified\" && exit 1",
        "type-check": "tsc --noEmit", "test:e2e": "playwright test", "test:watch": "vitest",
        "lint:fix": "eslint --fix .", "build": "vite build", "e2e": "playwright test"
    } }"#;
    let found = Sample::of(&[("package.json", manifest)]).found();
    let expected = [
        "check:.:npm:e2e = npm run e2e",
        "check:.:npm:test:e2e = npm run test:e2e",
        "* check:.:npm:type-check = npm run type-check",
    ];
    assert_eq!(proposals(&found), expected);
}

#[test]
fn a_script_that_changes_the_work_or_never_ends_is_no_first_answer() {
    let manifest = r#"{ "scripts": {
        "check": "tsc && eslint . --fix", "cs": "php-cs-fixer fix", "eslint": "npx eslint --init",
        "jest": "jest --watch", "lint": "eslint --version; eslint .", "phpcs": "vendor/bin/phpcbf src",
        "pretest": "jest --clearCache", "test": "CI=1 jest", "stylelint": "npx prettier -w .",
        "typecheck": "tsc -w", "unit": "docker run -u 1000 --init widgets jest",
        "validate": "jest --version", "verify": "php-cs-fixer fix --dry-run"
    } }"#;
    let found = Sample::of(&[("package.json", manifest)]).run_by_ci(&["npm run check"]);
    let found = found.found();
    let advised = found.proposals.iter().filter(|one| one.is_recommended);
    let advised: Vec<_> = advised.map(|one| &*one.name).collect();
    assert_eq!(advised, ["lint", "test", "unit", "verify"]);
    assert_eq!(found.proposals.len(), 12);
}

#[test]
fn what_a_workflow_runs_is_the_projects_own_way() {
    let files = [
        ("Cargo.toml", "[workspace]\nmembers = []"),
        (
            "web/package.json",
            r#"{ "scripts": {
            "test": "node --test", "test:e2e": "playwright test", "texts": "node texts.mjs" } }"#,
        ),
        ("web/package-lock.json", ""),
    ];
    let found = Sample::of(&files).run_by_ci(&[
        "cargo test --workspace --exclude slow",
        "cargo test -p slow",
        "cargo fmt --check",
        "cargo fmt",
        "npm --prefix web ci",
        "npm --prefix web test",
        "npm --prefix web run test:e2e -- --workers=1",
        "npm --prefix web run texts",
        "npm --prefix web run missing",
        "npm --prefix elsewhere test",
        "sudo apt-get install jq",
    ]);
    let found = found.found();
    let expected = [
        "* check:.:cargo:test = cargo test --workspace --exclude slow",
        "check:.:cargo:test-2 = cargo test -p slow",
        "* check:.:cargo:fmt = cargo fmt --check",
        "* prepare:web:npm = cd web && npm ci",
        "* check:web:npm:test = cd web && npm run test",
        "check:web:npm:test:e2e = cd web && npm run test:e2e",
        "* check:web:npm:test:e2e-2 = cd web && npm run test:e2e -- --workers=1",
        "check:web:npm:texts = cd web && npm run texts",
    ];
    assert_eq!(proposals(&found), expected);
    let test = &found.proposals[4];
    assert_eq!(
        said_by(test),
        ["web/package.json:2", ".github/workflows/ci.yml:9"]
    );
    assert_eq!((test.stage, test.in_workflow), (Stage::Check, true));
    assert_eq!(found.not_looked_at.commands, [(CI.to_owned(), 4)]);
}

#[test]
fn a_command_of_a_workflow_is_taken_only_as_one_line_of_plain_words() {
    let commands = [
        "npm test; curl example.com",
        "npm test && true",
        "npm test $(id)",
        "npm test ${{ matrix.os }}",
        "npm test *",
        "'npm test ~'",
        "'npm test {a,b}'",
        "'npm test \\'",
        "'npm test \"a b\"'",
        "\"npm test\\ncurl example.com\"",
        "|\n          npm ci\n          npm test",
        "CI=1 npm test",
        "npx test",
        "sh -c test",
        "npm --prefix ../other test",
        "npm --prefix /other test",
    ];
    let files = [(
        "package.json",
        r#"{ "scripts": { "test": "node --test" } }"#,
    )];
    let found = Sample::of(&files).run_by_ci(&commands).found();
    assert_eq!(
        found.not_looked_at.commands,
        [(CI.to_owned(), commands.len())]
    );
    assert!(!found.proposals[0].in_workflow);
    assert_eq!(found.proposals.len(), 1);

    let found = Sample::of(&files)
        .run_by_ci(&["|\n          npm test"])
        .found();
    assert!(found.proposals[0].in_workflow);
}

#[test]
fn a_command_of_a_workflow_is_run_where_the_step_or_what_is_around_it_says() {
    let workflow = "
defaults: { run: { working-directory: one } }
jobs:
  first:
    steps:
      - run: npm test
      - { run: npm test, working-directory: ./two/ }
      - { run: npm test, shell: pwsh }
      - { run: npm test, working-directory: ../two }
      - { run: npm test, working-directory: missing }
  second:
    defaults: { run: { working-directory: two } }
    steps:
      - uses: example/setup
      - run: npm run lint
      - run: cargo test --manifest-path ./crate/Cargo.toml
";
    let manifest = r#"{ "scripts": { "test": "node --test", "lint": "eslint ." } }"#;
    let found = Sample::of(&[
        (CI, workflow),
        ("one/package.json", manifest),
        ("two/package.json", manifest),
        ("two/crate/Cargo.toml", "[package]\nname = \"crate\""),
    ]);
    let found = found.found();
    let run: Vec<_> = found
        .proposals
        .iter()
        .filter(|one| one.in_workflow)
        .map(commands)
        .collect();
    let expected = [
        "cd one && npm run test",
        "cd two && npm run lint",
        "cd two && npm run test",
        "cd two && cargo test --manifest-path ./crate/Cargo.toml",
    ];
    assert_eq!(run, expected);
    assert_eq!(found.not_looked_at.commands, [(CI.to_owned(), 3)]);
}

#[test]
fn a_package_that_belongs_to_another_has_only_the_commands_that_a_workflow_runs() {
    let files = [
        (
            "package.json",
            r#"{ "workspaces": { "packages": ["packages/*", "!packages/odd"] } }"#,
        ),
        (
            "packages/a/package.json",
            r#"{ "scripts": { "test": "node --test", "lint": "eslint ." } }"#,
        ),
        ("packages/odd/package.json", "{}"),
        ("packages/b/package.json", "{}"),
        ("packages/b/docs/a.md", ""),
    ];
    let found = Sample::of(&files)
        .run_by_ci(&["npm --prefix packages/a test"])
        .found();
    assert_eq!(
        components(&found),
        [("", "npm", 2), ("packages/odd", "npm", 0)]
    );
    let expected = [
        "* prepare:.:npm = npm install --no-package-lock",
        "* check:packages/a:npm:test = cd packages/a && npm run test",
    ];
    assert_eq!(proposals(&found), expected);
}

#[test]
fn a_pattern_that_leads_out_of_the_project_or_is_none_has_no_members() {
    let files = [
        (
            "package.json",
            r#"{ "workspaces": ["../*", "/*", "[", "./b/"] }"#,
        ),
        ("a/package.json", "{}"),
        ("b/package.json", "{}"),
    ];
    let found = Sample::of(&files).found();
    assert_eq!(components(&found), [("", "npm", 1), ("a", "npm", 0)]);
}

#[test]
fn a_command_that_cannot_be_shown_as_it_is_is_no_proposal() {
    let manifest = r#"{ "scripts": {
        "test": "node\u200b --test", "lint": "a\u001b[2J", "check": "a\nb", "te st:unit": "a",
        "-test": "a", "test:$(id)": "a", "спец:test": "a", "typecheck": "tsc"
    } }"#;
    let found = Sample::of(&[("package.json", manifest)]).found();
    assert_eq!(
        proposals(&found),
        ["* check:.:npm:typecheck = npm run typecheck"]
    );
    assert_eq!(found.not_looked_at.unfit, 7);

    let test = r#"{ "scripts": { "test": "node --test" } }"#;
    let long = format!("{}/package.json", "a".repeat(200));
    let files = [
        ("it's a/package.json", test),
        ("-a/package.json", test),
        ("b\u{200b}/package.json", test),
    ];
    let mut sample = Sample::of(&files);
    sample.files.insert(long, test.to_owned());
    let found = sample.found();
    assert_eq!(
        proposals(&found),
        [
            "* check:-a:npm:test = cd ./-a && npm run test",
            r"* check:it's a:npm:test = cd 'it'\''s a' && npm run test"
        ]
    );
    assert_eq!(found.not_looked_at.unfit, 2);
}

#[test]
fn a_long_script_is_shown_in_part_and_is_no_first_answer() {
    let manifest = format!(
        r#"{{ "scripts": {{ "pretest": "tsc", "test": "{}", "posttest": "true" }} }}"#,
        "a".repeat(150)
    );
    let found = Sample::of(&[("package.json", &manifest)]).found();
    let more: Vec<_> = found.proposals[0]
        .runs
        .iter()
        .map(|runs| runs.more)
        .collect();
    assert_eq!(more, [0, 30, 0]);
    assert!(!found.proposals[0].is_recommended);
}

#[test]
fn what_could_not_be_read_is_told_and_stops_nothing() {
    let files = [
        ("Cargo.toml", "[package"),
        ("a/package.json", "{"),
        (CI, "jobs: ["),
        ("Makefile", ""),
        ("b/composer.json", "{}"),
        ("c/package.json", "{}"),
        ("c/pnpm-workspace.yaml", "packages: ["),
    ];
    let found = Sample::of(&files).found();
    let told: Vec<_> = found
        .not_looked_at
        .files
        .iter()
        .map(|(name, _)| &**name)
        .collect();
    let expected = [
        CI,
        "Cargo.toml",
        "a/package.json",
        "c/pnpm-workspace.yaml",
        "Makefile",
    ];
    assert_eq!(told, expected);
    assert_eq!(components(&found).len(), 4);
    assert_eq!(found.proposals.len(), 1);
}

#[test]
fn a_look_shows_no_more_than_a_person_can_read() {
    let files = (0..250).map(|at| {
        let manifest = r#"{ "scripts": { "test": "node --test" } }"#;
        (format!("part-{at:03}/package.json"), manifest.to_owned())
    });
    let sample = Sample {
        files: files.collect(),
        ..Sample::default()
    };
    let found = sample.found();
    assert_eq!(
        (found.components.len(), found.not_looked_at.components),
        (200, 50)
    );
    assert_eq!(
        (found.proposals.len(), found.not_looked_at.proposals),
        (200, 50)
    );
}

/// A check of the component of the kind `zig` in `root`, as another reader tells of it.
fn told_check(root: &str, name: &str, commands: &[&str]) -> ToldCommand {
    ToldCommand {
        stage: Stage::Check,
        root: root.to_owned(),
        kind: "zig".to_owned(),
        name: name.to_owned(),
        commands: commands
            .iter()
            .map(|command| (*command).to_owned())
            .collect(),
        said_by: Source {
            file: "build.zig".to_owned(),
            line: Some(3),
        },
        certainty: Certainty::Named,
    }
}

fn told_component(root: &str, kind: &str, file: &str) -> ToldComponent {
    ToldComponent {
        root: root.to_owned(),
        kind: kind.to_owned(),
        name: None,
        file: file.to_owned(),
        packages: 1,
        covers: vec!["zig".to_owned(), "html.tt".to_owned()],
    }
}

#[test]
fn what_another_reader_tells_stands_by_its_name_and_is_no_first_answer() {
    let mut sample = Sample::of(&[
        (
            "package.json",
            r#"{ "scripts": { "test": "node --test" } }"#,
        ),
        ("package-lock.json", ""),
        ("build.zig", ""),
        ("engine/main.zig", ""),
        ("engine/page.html.TT", ""),
        ("engine/page.tt", ""),
        ("go.mod", ""),
        ("other/tool.sh", ""),
    ]);
    sample.told = vec![Told {
        by: "example.zig".to_owned(),
        components: vec![
            told_component("", "zig", "build.zig"),
            told_component("", "golang", "go.mod"),
        ],
        commands: vec![
            told_check("", "test", &["zig build test"]),
            told_check("engine", "test", &["zig test a.zig", "zig test b.zig"]),
            // The look says so itself.
            told_check("", "again", &["npm run test"]),
        ],
    }];
    let found = sample.found();
    let by = |by: &Option<String>| by.as_deref().unwrap_or("-").to_owned();
    let components: Vec<_> = found
        .components
        .iter()
        .map(|component| (&*component.kind, by(&component.by)))
        .collect();
    assert_eq!(
        components,
        [
            ("npm", "-".to_owned()),
            ("zig", "example.zig".to_owned()),
            ("golang", "example.zig".to_owned()),
        ]
    );
    assert_eq!(
        proposals(&found),
        [
            "* prepare:.:npm = npm ci",
            "* check:.:npm:test = npm run test",
            "example.zig/check:.:zig:test = zig build test",
            "example.zig/check:engine:zig:test = cd engine && zig test a.zig | cd engine && zig test b.zig",
        ]
    );
    let rows: Vec<_> = found.proposals.iter().map(|one| &*one.row).collect();
    assert_eq!(rows, ["npm", "test", "test-zig", "engine-test"]);
    assert_eq!(found.proposals[3].certainty, Certainty::Unclear);
    let uncovered: Vec<_> = found.uncovered.iter().map(|one| &*one.extension).collect();
    assert_eq!(uncovered, ["sh", "tt"]);
}

#[test]
fn what_another_reader_tells_is_left_out_where_it_is_not_of_this_project_or_hides_something() {
    let mut sample = Sample::of(&[("build.zig", ""), ("engine/main.zig", "")]);
    let long = "zig build ".repeat(30);
    let elsewhere = Source {
        file: "gone.zig".to_owned(),
        line: None,
    };
    sample.told = vec![Told {
        by: "example.zig".to_owned(),
        components: vec![
            told_component("", "zig", "gone.zig"),
            told_component("gone", "zig", "build.zig"),
            told_component("", "zig\u{1b}[2J", "build.zig"),
        ],
        commands: vec![
            ToldCommand {
                said_by: elsewhere,
                ..told_check("", "test", &["zig build test"])
            },
            told_check("gone", "test", &["zig build test"]),
            told_check("", "a b", &["zig build test"]),
            told_check("", "test", &["zig build\n test"]),
            told_check("", "test", &["zig build test", "zig\u{200b} build"]),
            told_check("", "test", &[&long]),
            told_check("engine", "test", &["zig build test"]),
        ],
    }];
    let found = sample.found();
    assert!(found.components.is_empty(), "{found:?}");
    let kept = ["example.zig/check:engine:zig:test = cd engine && zig build test"];
    assert_eq!(proposals(&found), kept);
    let left_out = [("example.zig".to_owned(), 9)];
    assert_eq!(found.not_looked_at.told, left_out);
}

#[test]
fn a_look_asks_for_no_file_that_can_hold_a_secret() {
    for name in [
        ".env",
        ".npmrc",
        "auth.json",
        "web/.yarnrc.yml",
        ".github/secrets.yml",
        "a/ci.yml",
    ] {
        assert!(!is_opened(name), "{name}");
    }
    assert!(is_opened("web/package.json") && is_opened(CI));
}
