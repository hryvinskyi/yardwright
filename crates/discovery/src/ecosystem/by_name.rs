//! Kinds that are known by the names of their files alone: nothing here says how they are judged.

use super::{Ecosystem, Meant, Package, Place};
use crate::found::NotRead;

pub(super) struct ByName {
    kind: &'static str,
    manifests: &'static [&'static str],
    covers: &'static [&'static str],
}

pub(super) const KINDS: [ByName; 11] = [
    ByName {
        kind: "python",
        manifests: &[
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "Pipfile",
            "requirements.txt",
        ],
        covers: &["py", "pyi"],
    },
    ByName {
        kind: "go",
        manifests: &["go.work", "go.mod"],
        covers: &["go"],
    },
    ByName {
        kind: "gradle",
        manifests: &[
            "settings.gradle",
            "settings.gradle.kts",
            "build.gradle",
            "build.gradle.kts",
        ],
        covers: &["java", "kt", "kts", "groovy", "gradle", "scala"],
    },
    ByName {
        kind: "maven",
        manifests: &["pom.xml"],
        covers: &["java", "kt", "groovy", "scala"],
    },
    ByName {
        kind: "ruby",
        manifests: &["Gemfile", "*.gemspec"],
        covers: &["rb", "erb", "rake", "gemspec"],
    },
    ByName {
        kind: "dotnet",
        manifests: &["*.sln", "*.slnx", "*.csproj", "*.fsproj", "*.vbproj"],
        covers: &["cs", "fs", "vb", "cshtml", "razor"],
    },
    ByName {
        kind: "swift",
        manifests: &["Package.swift"],
        covers: &["swift"],
    },
    ByName {
        kind: "elixir",
        manifests: &["mix.exs"],
        covers: &["ex", "exs", "heex"],
    },
    ByName {
        kind: "dart",
        manifests: &["pubspec.yaml"],
        covers: &["dart"],
    },
    ByName {
        kind: "deno",
        manifests: &["deno.json", "deno.jsonc"],
        covers: &["ts", "tsx", "js", "jsx"],
    },
    ByName {
        kind: "cmake",
        manifests: &["CMakeLists.txt"],
        covers: &["c", "cc", "cpp", "cxx", "h", "hh", "hpp", "hxx"],
    },
];

impl Ecosystem for ByName {
    fn kind(&self) -> &'static str {
        self.kind
    }

    fn manifests(&self) -> &'static [&'static str] {
        self.manifests
    }

    fn opens(&self) -> &'static [&'static str] {
        &[]
    }

    fn covers(&self) -> &'static [&'static str] {
        self.covers
    }

    /// Everything of its kind below it is taken for a part of it, since nothing says otherwise.
    fn package(&self, _: &Place<'_>) -> Result<Package, NotRead> {
        Ok(Package {
            members: vec!["**".to_owned()],
            ..Package::default()
        })
    }

    fn meant<'a>(&self, _: &[&'a str]) -> Option<Meant<'a>> {
        None
    }
}
