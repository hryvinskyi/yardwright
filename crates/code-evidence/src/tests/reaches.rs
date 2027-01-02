//! Whether a function calls another one, and what makes the proof of it another one.

use yw_code_model::touched::Side;

use super::support::{Code, Until, address, facts_of, path};
use crate::{Paths, Reach, ReachLookup, Resolver, woken};

type Files<'t> = Vec<(&'t str, &'t str)>;

const PUBLISHER: &str = "<?php
namespace App;

final class Publisher
{
    public function __construct(private Gate $gate) {}

    public function publish(int $count): void
    {
        if ($this->gate->isOpen($count)) {
            $this->send();
        }
    }

    public function forced(): void { $this->send(); }

    public function named(string $what): void { $this->gate->$what(1); }

    public function unknown($gate): void { $gate->isOpen(1); }

    private function send(): void {}
}
";
const GATE: &str = "<?php
namespace App;

interface Gate
{
    public function isOpen(int $count): bool;
}
";
const NARROW: &str = "<?php
namespace App;

final class NarrowGate implements Gate
{
    public function isOpen(int $count): bool { return $count < 3; }

    public function other(): int { return 1; }
}
";
const WIDE: &str = "<?php
namespace App;

final class WideGate implements Gate
{
    public function isOpen(int $count): bool { return true; }
}
";

const RUST: &str = "
pub struct Gate { limit: u32 }

impl Gate {
    pub fn is_open(&self, count: u32) -> bool { count < self.limit }
}

pub fn publish(gate: &Gate) -> u32 {
    if gate.is_open(1) { 1 } else { 0 }
}

pub fn forced() -> u32 { 1 }

pub fn hidden(gate: &Gate) { made_up!(gate.is_open(1)); }
";

fn php() -> Files<'static> {
    vec![
        ("src/Publisher.php", PUBLISHER),
        ("src/Gate.php", GATE),
        ("src/NarrowGate.php", NARROW),
    ]
}

/// The files with one of them put in, or in the place of the one that is there.
fn with<'t>(files: &Files<'t>, at: &'t str, text: &'t str) -> Files<'t> {
    let others = files.iter().copied().filter(|file| file.0 != at);
    others.chain([(at, text)]).collect()
}

fn reaches(files: &Files<'_>, from: &str, to: &str) -> ReachLookup {
    let code = Code::of(files);
    let paths = Paths::of(&code.graph).unwrap();
    let resolver = Resolver::new(&code.graph, &paths, &Until(None)).unwrap();
    resolver
        .reaches(&[address(from)], &[address(to)], None)
        .unwrap()
}

fn words(found: &Reach) -> String {
    match found {
        Reach::Here { to, .. } => format!("reaches {}", to.symbol.as_deref().unwrap()),
        Reach::NoCall { .. } => "no call".to_owned(),
        Reach::Unsure(doubt) => format!("{doubt:?}"),
        Reach::Lost { end, .. } => format!("no {end:?}"),
        Reach::NotCode { end, .. } => format!("{end:?} is no code"),
    }
}

#[test]
fn a_function_reaches_what_its_own_calls_may_run() {
    let php = php();
    let rust = vec![("src/lib.rs", RUST)];
    for (files, from, to, expected) in [
        (
            &php,
            "Publisher::publish",
            "Gate::isOpen",
            "reaches Gate::isOpen",
        ),
        // What runs is the class that stands behind the interface.
        (
            &php,
            "Publisher::publish",
            "NarrowGate::isOpen",
            "reaches NarrowGate::isOpen",
        ),
        (
            &php,
            "Publisher::publish",
            "Publisher::send",
            "reaches Publisher::send",
        ),
        (&php, "Publisher::publish", "NarrowGate::other", "no call"),
        (&php, "Publisher::forced", "Gate::isOpen", "no call"),
        (
            &php,
            "Publisher::named",
            "Gate::isOpen",
            "Unproven(DynamicName)",
        ),
        (
            &php,
            "Publisher::unknown",
            "Gate::isOpen",
            "Unproven(UnknownReceiver)",
        ),
        (&php, "Publisher::gone", "Gate::isOpen", "no From"),
        (&php, "Publisher::publish", "Gate::gone", "no To"),
        (&php, "Publisher", "Gate::isOpen", "From is no code"),
        (&php, "Publisher::publish", "src/Gate.php", "To is no code"),
        (&rust, "publish", "Gate::is_open", "reaches Gate::is_open"),
        (&rust, "forced", "Gate::is_open", "no call"),
        (&rust, "hidden", "Gate::is_open", "Unproven(MacroCall)"),
    ] {
        let found = reaches(files, from, to).found;
        assert_eq!(words(&found), expected, "{from} to {to}");
    }
}

#[test]
fn a_proof_is_another_one_when_what_runs_is() {
    let digest = |files: &Files<'_>| {
        let found = reaches(files, "Publisher::publish", "NarrowGate::isOpen").found;
        match found {
            Reach::Here { proof, .. } => Some(proof.digest),
            _ => None,
        }
    };
    let files = php();
    let before = digest(&files);
    assert!(before.is_some());

    let body = NARROW.replace("< 3", "< 4");
    let caller = PUBLISHER.replace(
        "if ($this->gate->isOpen($count))",
        "if (!$this->gate->isOpen($count))",
    );
    let without = PUBLISHER.replace("$this->gate->isOpen($count)", "$count > 1");
    for (what, at, text) in [
        ("the body of what runs", "src/NarrowGate.php", body.as_str()),
        ("the caller", "src/Publisher.php", &caller),
        ("no call", "src/Publisher.php", &without),
        ("another class that may run", "src/WideGate.php", WIDE),
    ] {
        let changed = with(&files, at, text);
        assert_ne!(digest(&changed), before, "{what}");
        let lookup = reaches(&files, "Publisher::publish", "NarrowGate::isOpen");
        let facts = |text: &str| facts_of(at, text);
        let old = files
            .iter()
            .find(|file| file.0 == at)
            .map(|file| facts(file.1));
        let new = facts(text);
        let side = |facts| Side {
            facts,
            conditions: &[],
        };
        let woken = woken(
            &path(at),
            old.as_ref().map(side).as_ref(),
            Some(&side(&new)),
        );
        assert!(!woken.is_disjoint(&lookup.grounds), "{what} wakes nothing");
    }

    let other = NARROW.replace("return 1", "return 2");
    let moved = NARROW.replace("namespace App;\n", "namespace App;\n\n// It is narrow.\n");
    for (what, at, text) in [
        (
            "another method of the class",
            "src/NarrowGate.php",
            other.as_str(),
        ),
        ("a comment", "src/NarrowGate.php", &moved),
        (
            "a class that stands elsewhere",
            "src/Other.php",
            "<?php class Other { function isOpen() {} }",
        ),
    ] {
        assert_eq!(digest(&with(&files, at, text)), before, "{what}");
    }
}
