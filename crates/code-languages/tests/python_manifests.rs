//! What the reader of Python states of the packages of a repository.
#![cfg(test)]

use yw_code_languages::{Languages, ManifestFiles, ManifestReport};
use yw_code_model::names::{Directory, Ecosystem, RelativePath};
use yw_code_model::packages::{Dependency, Package};

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

/// What the manifests among these files say. A file without a text only stands there.
fn python(files: &[(&str, &str)]) -> ManifestReport {
    let languages = Languages::standard();
    let reader = languages
        .manifests()
        .find(|reader| reader.ecosystem() == Ecosystem::python())
        .expect("a reader");
    let mut known = ManifestFiles::new(files.iter().map(|(file, _)| path(file)));
    for (file, text) in files {
        if reader.reads(path(file).file_name()) {
            known.add(path(file), text.as_bytes().to_vec());
        }
    }
    reader.packages(&known)
}

fn directory(text: &str) -> Directory {
    Directory::try_from(text.to_owned()).unwrap()
}

fn package<'a>(report: &'a ManifestReport, name: &str) -> &'a Package {
    let found = report.packages.iter().find(|package| package.name == name);
    found.unwrap_or_else(|| panic!("no package {name} in {report:?}"))
}

fn dependency<'a>(package: &'a Package, name: &str) -> &'a Dependency {
    let found = package.dependencies.iter().find(|one| one.name == name);
    found.unwrap_or_else(|| panic!("no dependency {name} of {}", package.name))
}

/// How the modules of a dependency begin, as one text.
fn imported_as(one: &Dependency) -> Vec<String> {
    one.imported_as.iter().map(|own| own.join(".")).collect()
}

/// The gaps, each as its reason, its file and its line.
fn gaps(report: &ManifestReport) -> Vec<String> {
    let told = report.gaps.iter().map(|gap| {
        let file = gap.path.as_ref().map_or("", |path| path.as_str());
        let line = gap.site.map_or(0, |site| site.place.line);
        format!("{:?} {file}:{line}", gap.reason)
    });
    told.collect()
}

/// The roots in their order, each as the directory that it is.
fn roots(package: &Package) -> Vec<String> {
    let told = package.roots.iter().map(|root| {
        assert!(root.prefix.is_empty());
        let directory = root.directory.path().map_or(".", |path| path.as_str());
        directory.to_owned()
    });
    told.collect()
}

const PROJECT: &str = "\
[project]
name = \"acme-post\"
version = \"1.2.0\"
dependencies = [
    \"requests>=2,<3\",
    \"Django[bcrypt] >= 4 ; python_version > '3.9'\",
    \"typing-extensions\",
    \"tool @ https://example.com/tool.tar.gz\",
]

[project.optional-dependencies]
mail = [\"acme-mail==1.0\"]

[dependency-groups]
dev = [\"pytest\", { include-group = \"lint\" }]
lint = [\"ruff\"]
";

#[test]
fn a_project_table_names_the_package_and_what_it_is_built_from() {
    let report = python(&[("lib/pyproject.toml", PROJECT)]);
    let own = package(&report, "acme-post");
    assert_eq!(own.version.as_deref(), Some("1.2.0"));
    assert_eq!(own.ecosystem, Ecosystem::python());
    assert_eq!(own.directory, directory("lib"));
    assert_eq!(own.manifest, path("lib/pyproject.toml"));
    let told: Vec<_> = own
        .dependencies
        .iter()
        .map(|one| {
            (
                one.name.as_str(),
                one.requirement.as_deref(),
                imported_as(one),
                one.development,
            )
        })
        .collect();
    let lower = |name: &str| vec![name.to_owned()];
    let expected = [
        ("requests", Some(">=2,<3"), Vec::new(), false),
        ("Django", Some(">= 4"), lower("django"), false),
        ("typing-extensions", None, lower("typing_extensions"), false),
        (
            "tool",
            Some("@ https://example.com/tool.tar.gz"),
            Vec::new(),
            false,
        ),
        ("acme-mail", Some("==1.0"), lower("acme_mail"), false),
        ("pytest", None, Vec::new(), true),
        ("ruff", None, Vec::new(), true),
    ];
    assert_eq!(told, expected);
    assert_eq!(dependency(own, "requests").site.unwrap().place.line, 5);
    assert!(gaps(&report).is_empty());
}

#[test]
fn a_tool_table_of_poetry_names_the_package_and_what_it_is_built_from() {
    let manifest = "\
[tool.poetry]
name = \"acme-shop\"
version = \"0.3.0\"

[tool.poetry.dependencies]
python = \"^3.11\"
requests = \"^2\"
acme-mail = { path = \"../mail\" }
Pillow = { version = \">=9\", optional = true }

[tool.poetry.dev-dependencies]
black = \"*\"

[tool.poetry.group.test.dependencies]
pytest = \"^8\"
";
    let report = python(&[
        ("shop/pyproject.toml", manifest),
        ("mail/pyproject.toml", "[project]\nname = \"acme-mail\"\n"),
    ]);
    let own = package(&report, "acme-shop");
    assert_eq!(own.version.as_deref(), Some("0.3.0"));
    let told: Vec<_> = own
        .dependencies
        .iter()
        .map(|one| {
            let local = one.local.clone();
            (
                one.name.as_str(),
                one.requirement.as_deref(),
                local,
                one.development,
            )
        })
        .collect();
    let expected = [
        ("requests", Some("^2"), None, false),
        ("acme-mail", None, Some(directory("mail")), false),
        ("Pillow", Some(">=9"), None, false),
        ("black", Some("*"), None, true),
        ("pytest", Some("^8"), None, true),
    ];
    assert_eq!(told, expected);
}

#[test]
fn a_member_of_a_workspace_and_a_path_are_found_where_they_stand() {
    let app = "\
[project]
name = \"app\"
dependencies = [\"Acme_Core\", \"acme-web\", \"requests\"]

[tool.uv.sources]
acme-core = { workspace = true }
acme-web = { path = \"web\" }
";
    let report = python(&[
        ("pyproject.toml", app),
        (
            "packages/core/pyproject.toml",
            "[project]\nname = \"acme.core\"\n",
        ),
        ("web/pyproject.toml", "[project]\nname = \"acme-web\"\n"),
    ]);
    let own = package(&report, "app");
    let core = dependency(own, "Acme_Core");
    assert_eq!(core.local, Some(directory("packages/core")));
    assert_eq!(dependency(own, "acme-web").local, Some(directory("web")));
    assert_eq!(dependency(own, "requests").local, None);
}

#[test]
fn a_lock_file_says_which_versions_are_there() {
    let manifest =
        "[project]\nname = \"app\"\ndependencies = [\"Typing.Extensions\", \"requests\"]\n";
    let lock = "\
version = 1

[[package]]
name = \"typing-extensions\"
version = \"4.12.0\"

[[package]]
name = \"requests\"
version = \"2.31.0\"

[[package]]
name = \"requests\"
version = \"2.32.0\"
";
    for file in ["uv.lock", "poetry.lock"] {
        let report = python(&[("pyproject.toml", manifest), (file, lock)]);
        let own = package(&report, "app");
        assert_eq!(
            dependency(own, "Typing.Extensions").locked,
            ["4.12.0"],
            "{file}"
        );
        assert_eq!(
            dependency(own, "requests").locked,
            ["2.31.0", "2.32.0"],
            "{file}"
        );
    }
    // A member of a workspace is held by the lock file of the workspace.
    let report = python(&[("packages/app/pyproject.toml", manifest), ("uv.lock", lock)]);
    let own = package(&report, "app");
    assert_eq!(dependency(own, "requests").locked, ["2.31.0", "2.32.0"]);
}

const REQUIREMENTS: &str = "\
# what runs
requests==2.31.0
flask>=2 ; python_version < '4'  # the web
-r base.txt
-e ./local
--index-url https://example.com/simple
https://example.com/pkg.tar.gz
./wheels/own.whl
attrs == 23.1.0 \\
    --hash=sha256:0000
";

#[test]
fn a_requirement_file_names_what_is_installed() {
    let report = python(&[
        ("job/requirements.txt", REQUIREMENTS),
        ("job/requirements-dev.txt", "pytest\n"),
    ]);
    // A directory with such files and no other manifest is a package of its own.
    let own = package(&report, "job");
    assert_eq!(own.directory, directory("job"));
    let told: Vec<_> = own
        .dependencies
        .iter()
        .map(|one| {
            let manifest = one.manifest.as_str();
            (
                one.name.as_str(),
                one.requirement.as_deref(),
                one.development,
                manifest,
            )
        })
        .collect();
    let expected = [
        ("pytest", None, true, "job/requirements-dev.txt"),
        ("requests", Some("==2.31.0"), false, "job/requirements.txt"),
        ("flask", Some(">=2"), false, "job/requirements.txt"),
        ("attrs", Some("== 23.1.0"), false, "job/requirements.txt"),
    ];
    assert_eq!(told, expected);
    // Beside a project they are more of what it is built from.
    let report = python(&[
        ("pyproject.toml", "[project]\nname = \"app\"\n"),
        ("requirements.txt", "requests\n"),
    ]);
    assert_eq!(report.packages.len(), 1);
    let own = package(&report, "app");
    assert_eq!(
        dependency(own, "requests").manifest,
        path("requirements.txt")
    );
}

/// Every package by its name, with what it needs: the name, what is admitted, and where that stands.
fn needs(report: &ManifestReport) -> Vec<String> {
    let told = report.packages.iter().map(|package| {
        let needs = package.dependencies.iter().map(|one| {
            let wanted = one.requirement.as_deref().unwrap_or("any");
            let line = one.site.map_or(0, |site| site.place.line);
            format!("{} {wanted} {}:{line}", one.name, one.manifest)
        });
        format!("{}: {}", package.name, needs.collect::<Vec<_>>().join(", "))
    });
    told.collect()
}

#[test]
fn a_manifest_that_names_no_package_still_says_what_the_code_beside_it_needs() {
    let poetry = "\
[tool.poetry]
package-mode = false

[tool.poetry.dependencies]
requests = \"^2\"
";
    let groups = "\
[dependency-groups]
dev = [\"acme-core\"]

[tool.uv.sources]
acme-core = { path = \"core\" }
";
    let setup = "[options]\ninstall_requires =\n    requests>=2\n";
    let named = "[metadata]\nname = acme-old\n";
    let report = python(&[
        ("job/pyproject.toml", poetry),
        ("old/pyproject.toml", groups),
        ("old/setup.cfg", named),
        ("set/setup.cfg", setup),
    ]);
    assert_eq!(
        needs(&report),
        [
            "job: requests ^2 job/pyproject.toml:5",
            // The name that another manifest beside it states is the one of the package.
            "acme-old: acme-core any old/pyproject.toml:2",
            "set: requests >=2 set/setup.cfg:3",
        ]
    );
    let old = package(&report, "acme-old");
    let core = dependency(old, "acme-core");
    assert_eq!(core.local, Some(directory("old/core")));
    assert_eq!(gaps(&report), [""; 0]);
}

#[test]
fn a_setup_file_says_what_its_package_needs() {
    let setup = "\
[metadata]
name = acme-old

[options]
packages = find:
install_requires =
    requests>=2,<3
    # the web
    flask ; python_version < '4'
python_requires = >=3.9

[options.extras_require]
mail = acme-mail==1.0; attrs
";
    let expected = "acme-old: requests >=2,<3 setup.cfg:7, flask any setup.cfg:9, \
                    acme-mail ==1.0 setup.cfg:13, attrs any setup.cfg:13";
    // The older spelling of a key has a dash.
    let older = setup.replace("l_r", "l-r").replace("s_r", "s-r");
    for setup in [setup, &older] {
        let report = python(&[("setup.cfg", setup)]);
        assert_eq!(needs(&report), [expected], "{setup}");
    }
}

#[test]
fn what_a_setup_file_leaves_to_another_file_is_a_gap() {
    let setup = "[metadata]\nname = a\n[options]\ninstall_requires = file: needs.in\n";
    let report = python(&[("setup.cfg", setup), ("needs.in", "requests\n")]);
    assert_eq!(needs(&report), ["a: "]);
    assert_eq!(gaps(&report), ["NotStated setup.cfg:4"]);
}

#[test]
fn a_mark_of_the_byte_order_before_a_text_hides_nothing_of_it() {
    let report = python(&[
        ("a/setup.cfg", "\u{feff}[metadata]\nname = acme-a\n"),
        ("b/requirements.txt", "\u{feff}requests==2\n"),
    ]);
    assert_eq!(
        needs(&report),
        ["acme-a: ", "b: requests ==2 b/requirements.txt:1"]
    );
}

#[test]
fn a_setup_file_gives_a_package_its_name() {
    let setup = "\
# old style
[metadata]
name = acme-old
version = attr: acme.__version__

[options]
packages = find:
";
    let report = python(&[("old/setup.cfg", setup)]);
    let own = package(&report, "acme-old");
    assert_eq!(own.manifest, path("old/setup.cfg"));
    assert_eq!(own.version, None);
    // Where a project states a name, that one counts.
    let report = python(&[
        ("setup.cfg", setup),
        ("pyproject.toml", "[project]\nname = \"new\"\n"),
    ]);
    let names: Vec<_> = report
        .packages
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["new"]);
}

#[test]
fn the_code_stands_below_src_or_else_beside_the_manifest() {
    let report = python(&[
        ("a/pyproject.toml", "[project]\nname = \"a\"\n"),
        ("a/src/a/__init__.py", ""),
        ("b/pyproject.toml", "[project]\nname = \"b\"\n"),
        ("b/b/__init__.py", ""),
    ]);
    assert_eq!(roots(package(&report, "a")), ["a/src"]);
    assert_eq!(roots(package(&report, "b")), ["b"]);
}

#[test]
fn a_manifest_that_is_broken_is_a_gap_and_the_others_are_read() {
    let report = python(&[
        ("a/pyproject.toml", "[project\n"),
        ("b/pyproject.toml", "[project]\nname = \"b\"\n"),
        ("b/uv.lock", "[[package]\n"),
        // A file that only configures tools is of no package.
        ("c/pyproject.toml", "[tool.ruff]\nline-length = 100\n"),
    ]);
    let names: Vec<_> = report
        .packages
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["b"]);
    assert_eq!(
        gaps(&report),
        [
            "GrammarError a/pyproject.toml:1",
            "GrammarError b/uv.lock:1"
        ]
    );
}
