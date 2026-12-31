//! What the adapter of TypeScript and JavaScript states of a file.
#![cfg(test)]

#[path = "support/facts.rs"]
mod support;

use std::fmt::Debug;

use support::{declared, facts_of, facts_within, gaps, leads, offset, references_at, target, term};
use yw_code_model::facts::DeclarationKind::{
    Alias, Constant, Enum, Field, Function, Interface, Method, Module, Type, Variant,
};
use yw_code_model::facts::Visibility::{Package, Private, Public};
use yw_code_model::facts::{Declaration, FileFacts, FileModule, ReferenceRole, SupertypeRole};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::reader::Budget;

const TS: &str = "src/file.ts";
const TSX: &str = "src/file.tsx";
const JS: &str = "src/file.js";

/// Without the module of the file itself, which stands before most names.
fn short(told: &str) -> String {
    told.replace("src/file#", "")
}

/// Where the first reference at a name leads.
fn leads_from(file: &str, text: &str, mark: &str) -> String {
    let facts = facts_of(file, text.as_bytes());
    let found = references_at(&facts, text, mark);
    let first = found
        .first()
        .unwrap_or_else(|| panic!("no reference at {mark} in {text}"));
    target(&first.target)
}

/// What a name is used for, and where each use leads.
fn uses_at(file: &str, text: &str, mark: &str) -> Vec<(ReferenceRole, String)> {
    let facts = facts_of(file, text.as_bytes());
    let found = references_at(&facts, text, mark).into_iter();
    found.map(|one| (one.role, target(&one.target))).collect()
}

/// The type of a variable at a place of a text, which stands behind another one.
fn local(file: &str, before: &str, text: &str, mark: &str) -> String {
    let whole = format!("{before}{text}");
    let facts = facts_of(file, whole.as_bytes());
    let at = u32::try_from(before.len()).unwrap() + offset(text, mark);
    let found = facts.locals.iter().find(|one| one.site.span.start == at);
    let found = found.unwrap_or_else(|| panic!("no variable at {mark} in {text}"));
    short(&term(&found.term))
}

fn result(file: &str, text: &str, qualified: &str) -> String {
    let facts = facts_of(file, text.as_bytes());
    short(&term(&declared(&facts, qualified).result))
}

fn names(facts: &FileFacts) -> Vec<String> {
    let all = facts.declarations.iter();
    all.filter_map(|one| facts.qualified(one.id)).collect()
}

/// Tells every row of a table that does not hold, and not only the first one. A row is what is read,
/// what is told of it and what is right.
fn hold<T: Debug + PartialEq>(rows: impl IntoIterator<Item = (String, T, T)>) {
    let wrong = rows.into_iter().filter(|(_, told, right)| told != right);
    let wrong: Vec<_> = wrong
        .map(|(read, told, right)| format!("{read}\n  told  {told:?}\n  right {right:?}"))
        .collect();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn a_file_has_its_language_by_its_extension_and_its_module_by_its_path() {
    for (file, language, own) in [
        ("src/a.ts", "typescript", "src/a"),
        ("src/a.tsx", "typescript", "src/a"),
        ("src/a.mts", "typescript", "src/a"),
        ("src/a.cts", "typescript", "src/a"),
        ("src/a.d.ts", "typescript", "src/a"),
        ("src/a.js", "javascript", "src/a"),
        ("src/a.jsx", "javascript", "src/a"),
        ("src/a.mjs", "javascript", "src/a"),
        ("src/a.cjs", "javascript", "src/a"),
        ("src/a/index.ts", "typescript", "src/a"),
        ("src/a.test.ts", "typescript", "src/a.test"),
    ] {
        let facts = facts_of(file, b"export const a = 1;");
        assert_eq!(facts.language.as_str(), language, "{file}");
        let FileModule::Tree(path) = &facts.module else {
            panic!("{file} is counted from the root");
        };
        assert_eq!(path.join("/"), own, "{file}");
    }
}

#[test]
fn an_import_leads_to_the_file_or_the_package_that_it_names() {
    let rows = [
        (TS, "import { a } from './b';", "a", "import src/b#a"),
        (TS, "import { a } from '../b.js';", "a", "import b#a"),
        (
            TS,
            "import { a } from './b.test';",
            "a",
            "import src/b.test#a",
        ),
        (
            TS,
            "import { a } from './b/index.js';",
            "a",
            "import src/b#a",
        ),
        (TS, "import { a } from '.';", "a", "import src#a"),
        // It leads out of the repository.
        (TS, "import { a } from '../../b';", "a", "nowhere (a)"),
        (
            TS,
            "import { a } from 'post/send';",
            "a",
            "import abs:post/send#a",
        ),
        (
            TS,
            "import { a } from '@acme/post/send';",
            "a",
            "import abs:@acme/post/send#a",
        ),
        // A name that begins like that of a package may be an alias, which speaks of the entry only
        // where it stands.
        (
            TS,
            "import { a } from 'post/index';",
            "a",
            "import abs:post/index#a",
        ),
        (
            TS,
            "import { a } from '@acme/post/index.js';",
            "a",
            "import abs:@acme/post/index#a",
        ),
        (TS, "import { a } from 'node:fs';", "a", "import node:fs#a"),
        (TS, "import { a } from 'fs';", "a", "import node:fs#a"),
        (
            TS,
            "import { a } from 'fs/promises';",
            "a",
            "import node:fs/promises#a",
        ),
        // Node.js has no such module, so it is a directory that only begins like one.
        (
            TS,
            "import { a } from 'domain/user';",
            "a",
            "import abs:domain/user#a",
        ),
        // The name of a package may end like that of a file, and `@` alone is no part of a name.
        (
            TS,
            "import { a } from '@acme/post.js';",
            "a",
            "import abs:@acme/post.js#a",
        ),
        (
            TS,
            "import { a } from '@/post.js';",
            "a",
            "import abs:@/post#a",
        ),
        (TS, "import a from './b';", "a", "import src/b#default"),
        (TS, "import * as a from './b';", "a", "import src#b"),
        (TS, "import * as a from 'post';", "a", "import abs:#post"),
        (TS, "import type { a } from './b';", "a", "import src/b#a"),
        (TS, "import { type a } from './b';", "a", "import src/b#a"),
        (TS, "import a = require('./b');", "a", "import src#b"),
        (TS, "export { a as c } from './b';", "a", "import src/b#a"),
        (
            JS,
            "const { a: c } = require('./b');",
            "a",
            "import src/b#a",
        ),
        (JS, "const a = require('./b');", "a", "import src#b"),
        (
            JS,
            "function f() { const { a: c } = require('./b'); }",
            "a",
            "import src/b#a",
        ),
        (
            TS,
            "async function f() { const { a } = await import('./b'); }",
            "a",
            "import src/b#a",
        ),
    ];
    hold(rows.map(|(file, text, mark, expected)| {
        let expected = vec![(ReferenceRole::Import, expected.to_owned())];
        (text.to_owned(), uses_at(file, text, mark), expected)
    }));
}

#[test]
fn a_name_that_is_used_leads_through_the_import_to_what_was_imported() {
    let ns = "namespace Outer { export function go() {} export namespace Inner { \
              export function run() { go(); } } } Outer.go(); Outer.Inner.run();";
    for (file, text, mark, expected) in [
        (
            TS,
            "import { a as b } from './c'; b();",
            "b@2",
            "import src/c#a",
        ),
        (
            TS,
            "import a from './c'; a();",
            "a@2",
            "import src/c#default",
        ),
        (
            TS,
            "import * as a from './c'; a.b();",
            "b",
            "import src/c#b",
        ),
        (
            TS,
            "import * as a from 'c'; new a.B();",
            "B",
            "import abs:c#B",
        ),
        (
            TS,
            "import * as a from './c'; let x: a.B;",
            "B",
            "import src/c#B",
        ),
        (
            JS,
            "const a = require('./c'); a.b();",
            "b",
            "import src/c#b",
        ),
        (
            JS,
            "const a = require('./c'); a();",
            "a@2",
            "import src/c#default",
        ),
        (JS, "require('./c').b();", "b", "import src/c#b"),
        (
            TS,
            "async function f() { const a = await import('./c'); a.b(); }",
            "b",
            "import src/c#b",
        ),
        (
            TS,
            "async function f() { (await import('./c')).b(); }",
            "b",
            "import src/c#b",
        ),
        // A member of what is imported by its name may be one of a class or of an object.
        (
            TS,
            "import { A } from './c'; A.b();",
            "b",
            "value src/c#A . b",
        ),
        // So may a type behind it, or one of a namespace with its name.
        (
            TS,
            "import { A } from './c'; let x: A.B;",
            "B",
            "value src/c#A . B",
        ),
        (
            TS,
            "import A from './c'; let x: A.B;",
            "B",
            "value src/c#default . B",
        ),
        (
            TS,
            "import * as a from './c'; let x: a.A.B;",
            "B",
            "value src/c#A . B",
        ),
        (TS, "function a() {} a();", "a@2", "file src/file#a"),
        (TS, "a(); function a() {}", "a", "file src/file#a"),
        (TS, "a();", "a", "nowhere (a)"),
        (TS, ns, "go@2", "file src/file/Outer#go"),
        (TS, ns, "go@3", "file src/file/Outer#go"),
        (TS, ns, "run@2", "file src/file/Outer/Inner#run"),
        (
            TS,
            "type A = 1; const A = 2; let x: A = A;",
            "A@3",
            "file src/file#A",
        ),
    ] {
        assert_eq!(leads_from(file, text, mark), expected, "{mark} in {text}");
    }
}

#[test]
fn a_name_that_is_given_to_what_a_namespace_holds_leads_to_it() {
    let far = "namespace Far { export class At { go() {} } export function run() {} }";
    let rows = [
        (
            "import Own = Far.At; let x: Own;",
            "Own@2",
            "file src/file/Far#At",
        ),
        (
            "import Own = Far.At; function f(x: Own) { x.go(); }",
            "go@2",
            "src/file/Far#At . go",
        ),
        (
            "import own = Far.run; own();",
            "own@2",
            "file src/file/Far#run",
        ),
        (
            "import * as To from './to'; import Own = To.At; let x: Own;",
            "Own@2",
            "import src/to#At",
        ),
        // It means what it does where it is declared, and not where it is used.
        (
            "import Own = Far.At; function f(Far: number) { let x: Own; }",
            "Own@2",
            "file src/file/Far#At",
        ),
        (
            "import Own = Gone.At; let x: Own;",
            "Own@2",
            "nowhere (Own)",
        ),
        // The nearest namespace of a name is meant, also when one farther out has that name.
        (
            "export namespace Near { export class At {} } namespace App { \
             namespace Near { export class At {} } import Own = Near.At; let x: Own; }",
            "Own@2",
            "file src/file/App/Near#At",
        ),
    ];
    hold(rows.map(|(text, mark, expected)| {
        let whole = format!("{far} {text}");
        (
            text.to_owned(),
            leads_from(TS, &whole, mark),
            expected.to_owned(),
        )
    }));
}

#[test]
fn a_type_and_a_decorator_use_each_name_that_they_are_written_with() {
    let rows = [
        (
            "let x: import('./c').A;",
            "A",
            (ReferenceRole::Type, "import src/c#A"),
        ),
        (
            "let x: import('./c').A.B;",
            "B",
            (ReferenceRole::Type, "value src/c#A . B"),
        ),
        (
            "let x: typeof import('./c').a;",
            "a",
            (ReferenceRole::Value, "import src/c#a"),
        ),
        (
            "import * as a from './c'; let x: typeof a.b.d;",
            "d",
            (ReferenceRole::Value, "value src/c#b . d"),
        ),
        (
            "import { b } from './c'; let x: typeof b['d']['e'];",
            "e",
            (ReferenceRole::Value, "value src/c#b.d . e"),
        ),
        (
            "import { A } from './c'; let x: A['d' | 'e'];",
            "e",
            (ReferenceRole::Value, "src/c#A . e"),
        ),
        (
            "import * as a from './c'; @a.b.d class X {}",
            "d",
            (ReferenceRole::Value, "value src/c#b . d"),
        ),
    ];
    hold(rows.map(|(text, mark, (role, expected))| {
        let expected = vec![(role, expected.to_owned())];
        (text.to_owned(), uses_at(TS, text, mark), expected)
    }));
}

#[test]
fn a_name_that_a_file_passes_on_is_used_there() {
    let rows = [
        (
            JS,
            "function go() {} module.exports = { go };",
            "go",
            (ReferenceRole::Value, "file src/file#go"),
        ),
        (
            TS,
            "function go() {} export { go };",
            "go",
            (ReferenceRole::Value, "file src/file#go"),
        ),
        (
            TS,
            "import { go } from './c'; export { go };",
            "go",
            (ReferenceRole::Value, "import src/c#go"),
        ),
        (
            TS,
            "interface Go {} export type { Go };",
            "Go",
            (ReferenceRole::Type, "file src/file#Go"),
        ),
        // It is read here as any other value is, and that is one use.
        (
            JS,
            "function go() {} exports.run = go;",
            "go",
            (ReferenceRole::Value, "file src/file#go"),
        ),
    ];
    hold(rows.map(|(file, text, name, (role, expected))| {
        let used = uses_at(file, text, &format!("{name}@2"));
        // A word would say that nobody knows what the name means there.
        let is_word = facts_of(file, text.as_bytes())
            .words
            .contains(&name.to_owned());
        let right = (vec![(role, expected.to_owned())], false);
        (text.to_owned(), (used, is_word), right)
    }));
}

#[test]
fn a_namespace_adds_what_it_exports_to_whatever_else_has_its_name() {
    let class = "class Panel { static make() {} } namespace Panel { export class Edge {} \
                 export function build() {} function make() {} }";
    let rows = [
        (
            class,
            "Panel.build();",
            "build@2",
            "file src/file/Panel#build",
        ),
        (
            class,
            "new Panel.Edge();",
            "Edge@2",
            "file src/file/Panel#Edge",
        ),
        (
            class,
            "let a: Panel.Edge;",
            "Edge@2",
            "file src/file/Panel#Edge",
        ),
        // Nobody outside sees what a namespace keeps for itself.
        (
            class,
            "Panel.make();",
            "make@3",
            "value src/file#Panel . make",
        ),
        (
            "enum Tone { Low } namespace Tone { export function parse() {} }",
            "Tone.parse();",
            "parse@2",
            "file src/file/Tone#parse",
        ),
        (
            "function call() {} namespace call { export function later() {} }",
            "call.later();",
            "later@2",
            "file src/file/call#later",
        ),
        (
            "namespace Panel { export interface Edge {} } class Panel { static make() {} }",
            "Panel.make();",
            "make@2",
            "value src/file#Panel . make",
        ),
        // What is called is no type, so a type of the same name is not meant.
        (
            "class Panel { static of() {} } namespace Panel { export interface of {} }",
            "Panel.of();",
            "of@3",
            "value src/file#Panel . of",
        ),
        // A namespace is no type, so the name stands for the other one where a type stands.
        (
            "interface Tone { go(): void } namespace Tone { export function parse() {} }",
            "function f(a: Tone) { a.go(); }",
            "go@2",
            "src/file#Tone . go",
        ),
        (
            "namespace Tone { export function parse() {} } interface Tone { go(): void }",
            "function f(a: Tone) { a.go(); }",
            "go@2",
            "src/file#Tone . go",
        ),
    ];
    hold(rows.map(|(declared, used, mark, expected)| {
        let text = format!("{declared} {used}");
        let told = uses_at(TS, &text, mark);
        let told: Vec<_> = told.into_iter().map(|(_, target)| target).collect();
        (text, told, vec![expected.to_owned()])
    }));
}

/// What a file takes in and passes on: `name` for a name of its own, `+` before what others can take
/// from it, and `*` for all of a module.
fn imports(file: &str, text: &str) -> Vec<String> {
    let facts = facts_of(file, text.as_bytes());
    let all = facts.imports.iter().map(|import| {
        let exported = if import.exported { "+" } else { "" };
        let all = if import.everything { "*" } else { "" };
        let name = import.name.as_deref().unwrap_or_default();
        format!("{exported}{name}{all} {}", leads(&import.path))
    });
    all.collect()
}

#[test]
fn a_file_says_what_others_can_take_from_it_and_where_that_comes_from() {
    let cases: [(&str, &str, &[&str]); 39] = [
        (TS, "import { a as b } from './c';", &["b import src/c#a"]),
        (TS, "import * as a from './c';", &["a* import src#c"]),
        (TS, "import './c';", &[" import src#c"]),
        (TS, "export * from './c';", &["+* import src#c"]),
        (TS, "export * as a from './c';", &["+a* import src#c"]),
        (TS, "export { a as b } from './c';", &["+b import src/c#a"]),
        (
            TS,
            "export { default as a } from './c';",
            &["+a import src/c#default"],
        ),
        (
            TS,
            "import { a } from './c'; export { a };",
            &["a import src/c#a", "+a import src/c#a"],
        ),
        (
            TS,
            "function a() {} export { a as b };",
            &["+b file src/file#a"],
        ),
        // Under its own name it is simply there for others.
        (TS, "function a() {} export { a };", &[]),
        (
            TS,
            "export default function a() {}",
            &["+default file src/file#a"],
        ),
        (
            TS,
            "class A {} export default A;",
            &["+default file src/file#A"],
        ),
        (
            JS,
            "function a() {} module.exports = { a, b: a };",
            &["+b file src/file#a"],
        ),
        (
            JS,
            "class A {} module.exports = A;",
            &["+default file src/file#A"],
        ),
        (
            JS,
            "function a() {} exports.b = a;",
            &["+b file src/file#a"],
        ),
        (
            JS,
            "const { a } = require('./c'); module.exports.b = a;",
            &["a import src/c#a", "+b import src/c#a"],
        ),
        // It is all names of the module, or the one thing that the module consists of.
        (
            JS,
            "const a = require('./c');",
            &["a* import src#c", "a import src/c#default"],
        ),
        (
            TS,
            "import a = require('./c');",
            &["a* import src#c", "a import src/c#default"],
        ),
        // Unlike a file with `export *`, this one is whatever the other one is.
        (
            JS,
            "module.exports = require('./c');",
            &[
                "+* import src#c",
                "+default import src/c#default",
                " import src#c",
            ],
        ),
        // Each name of a chain is given what stands at the end of it.
        (
            JS,
            "exports.a = exports.b = require('./c');",
            &[
                "+a* import src#c",
                "+a import src/c#default",
                "+b* import src#c",
                "+b import src/c#default",
                " import src#c",
            ],
        ),
        (
            JS,
            "module.exports = exports = require('./c');",
            &[
                "+* import src#c",
                "+default import src/c#default",
                " import src#c",
            ],
        ),
        // What is written out there is declared by the innermost one, and the others lead to it.
        (
            JS,
            "exports.a = exports.b = function () {};",
            &["+a file src/file#b"],
        ),
        (
            JS,
            "exports.a = exports.b = require('./c').d;",
            &["+a file src/file#b", " import src#c"],
        ),
        // Another thing of the file has the name that would lead there.
        (
            JS,
            "function b() {} exports.a = exports.b = function () {};",
            &["+a nowhere (a)"],
        ),
        (
            JS,
            "{ function b() {} } exports.a = exports.b = function () {};",
            &["+a nowhere (a)"],
        ),
        (
            JS,
            "function a() {} module.exports = exports = { a, b: a };",
            &["+b file src/file#a"],
        ),
        // The object that it is put into is no longer the module when the chain is done.
        (
            JS,
            "module.exports = module.exports.a = function () {};",
            &["+a nowhere (a)"],
        ),
        (
            JS,
            "function a() {} module.exports = { ...require('./c'), default: a };",
            &[
                "+* import src#c",
                " import src#c",
                "+default file src/file#a",
            ],
        ),
        // Which value a name has that is given several depends on when it is asked.
        (
            JS,
            "function a() {} function b() {} exports.a = a; exports.a = b;",
            &["+a file src/file#a", "+a file src/file#b"],
        ),
        (
            JS,
            "function b() {} module.exports = { a() {} }; module.exports.a = b;",
            &["+a file src/file#a", "+a file src/file#b"],
        ),
        (
            JS,
            "function a() {} exports.a = a; exports.a = make();",
            &["+a file src/file#a"],
        ),
        (
            JS,
            "function a() {} exports.a = a; exports.a = b;",
            &["+a file src/file#a", "+a nowhere (b)"],
        ),
        (
            JS,
            "function a(b) { exports.a = b; } exports.a = a;",
            &["+a nowhere (a)", "+a file src/file#a"],
        ),
        // Without a word others would take the function that has the name.
        (JS, "function a() {} exports.a = b;", &["+a nowhere (b)"]),
        // Whatever was passed on before is gone with the second one.
        (
            JS,
            "function a() {} exports.a = a; module.exports = { b: a };",
            &["+a file src/file#a", "+a nowhere (a)", "+b file src/file#a"],
        ),
        // The same value again is none that is new, and neither is one that says nothing yet.
        (
            JS,
            "exports.a = exports.b = void 0; function a() {} exports.a = a; exports.a = a; exports.b = a;",
            &["+b file src/file#a"],
        ),
        (
            JS,
            "exports.default = null; function a() {} exports.default = a; module.exports = exports.default;",
            &["+default file src/file#a"],
        ),
        // A function that has an `exports` of its own passes nothing on.
        (
            JS,
            "function a() {} exports.a = a; function b(exports) { exports.a = b; }",
            &[],
        ),
        (
            JS,
            "let { a } = require('./c'); a = other; module.exports = { a };",
            &["a import src/c#a", "+a nowhere (a)"],
        ),
    ];
    hold(cases.map(|(file, text, expected)| {
        let expected: Vec<_> = expected.iter().map(|&one| one.to_owned()).collect();
        (text.to_owned(), imports(file, text), expected)
    }));
}

#[test]
fn a_name_that_code_may_put_another_value_under_stands_for_one_more() {
    let known = "+a file src/file#a";
    let unknown = "+a nowhere (a)";
    for (text, expected) in [
        // A name that is written out has one more value.
        (
            "exports.a = a; exports['a'] = b;",
            &[known, "+a nowhere (b)"][..],
        ),
        (
            "exports.a = a; Object.assign(exports, { a: b });",
            &[known, "+a nowhere (b)"],
        ),
        (
            "exports.a = a; Object.defineProperty(exports, 'a', { value: b });",
            &[known, "+a nowhere (b)"],
        ),
        (
            "exports.a = a; Object.defineProperties(exports, { a: { get: () => b } });",
            &[known, "+a nowhere (b)"],
        ),
        // A computed one may be any that was there before.
        ("exports.a = a; exports[b] = b;", &[known, unknown]),
        (
            "exports.a = a; Object.defineProperty(exports, b, { value: b });",
            &[known, unknown],
        ),
        (
            "exports.a = a; Object.assign(exports, b);",
            &[known, unknown],
        ),
        (
            "exports.a = a; Object.assign(exports, require('./b'));",
            // It copies the default, which is none where that is what the module is itself.
            &[
                known,
                unknown,
                "+* import src#b",
                "+default import src/b#default",
                "+default nowhere (default)",
                " import src#b",
            ],
        ),
        ("module.exports = { a, ...b };", &[known, unknown]),
        (
            "exports.a = a; function c() { exports[b] = b; }",
            &[known, unknown],
        ),
        // What is put there last at the top of the file stays.
        ("exports[b] = b; exports.a = a;", &[]),
        ("module.exports = { ...b, a };", &[]),
        // The module is what its default is, and has the names of that one.
        (
            "exports.a = a; module.exports = exports.default;",
            &[known, unknown],
        ),
        // Nobody gets what is put into an object that is no longer the module.
        ("module.exports = { c: 1 }; exports.a = a;", &[unknown]),
        (
            "module.exports = { a }; exports.a = b; exports[b] = b;",
            &[],
        ),
        ("exports = {}; exports.a = a;", &[unknown]),
        (
            "if (b) module.exports = { c: 1 }; exports.a = a;",
            &[known, unknown],
        ),
        (
            "function c() { exports = {}; } exports.a = a;",
            &[known, unknown],
        ),
        ("exports = module.exports = { c: 1 }; exports.a = a;", &[]),
        (
            "module.exports = { c: 1 }; exports = module.exports; exports.a = a;",
            &[],
        ),
        // So every file begins that was compiled, and so it passes a name on.
        (
            "Object.defineProperty(exports, '__esModule', { value: true }); exports.d = void 0; \
             exports.a = a; const c = require('./c'); Object.defineProperty(exports, 'd', \
             { enumerable: true, get: function () { return c.d; } }); \
             __exportStar(require('./e'), exports);",
            &[
                "c* import src#c",
                "c import src/c#default",
                "+d import src/c#d",
                " import src#e",
            ],
        ),
    ] {
        let text = format!("function a() {{}} {text}");
        assert_eq!(imports(JS, &text), expected, "{text}");
    }
}

#[test]
fn only_what_a_file_exports_is_there_for_others() {
    let ts = "export function a() {} function b() {} export { c }; const c = 1; \
              export default () => {}; export const d = 1; interface E {} export type { E };";
    let js = "function a() {} function b() {} class C {} module.exports = { a, d() {}, \
              e: () => 1, f: 1, get h() { return a; } }; module.exports.C = C; \
              module.exports.g = function () {};";
    let cases = [
        (
            TS,
            ts,
            vec![
                ("a", Function, Public),
                ("b", Function, Private),
                ("c", Constant, Public),
                ("default", Function, Public),
                ("d", Constant, Public),
                ("E", Interface, Public),
            ],
        ),
        (
            JS,
            js,
            vec![
                ("a", Function, Public),
                ("b", Function, Private),
                ("C", Type, Public),
                ("d", Function, Public),
                ("e", Function, Public),
                ("f", Constant, Public),
                // To call it is to call what it returns.
                ("h", Field, Public),
                ("g", Function, Public),
            ],
        ),
        (
            TS,
            "export class A {} export namespace A {}",
            vec![("A", Type, Public), ("A", Module, Public)],
        ),
        // Of a chain the innermost name declares it that others can ask for.
        (
            JS,
            "exports.a = b.c = function () {};",
            vec![("a", Function, Public)],
        ),
        (
            JS,
            "module.exports = exports.b = function () {};",
            vec![("default", Function, Public)],
        ),
    ];
    hold(cases.map(|(file, text, expected)| {
        let facts = facts_of(file, text.as_bytes());
        let told = facts.declarations.iter();
        let told: Vec<_> = told
            .map(|one| (one.name.clone(), one.kind, one.visibility))
            .collect();
        let expected = expected.into_iter();
        let expected = expected.map(|(name, kind, seen)| (name.to_owned(), kind, seen));
        (text.to_owned(), told, expected.collect())
    }));
}

#[test]
fn every_kind_of_declaration_is_told_with_what_holds_it() {
    let text = "\
abstract class Store<T> extends Base implements Port {
  static MOST = 5;
  name: string;
  private secret = 1;
  #key = 1;
  run = () => 1;
  constructor(protected readonly own: T, plain: T) { super(); }
  get size(): number { return 1; }
  open() {}
  set size(value) {}
  protected shut() {}
  #lock() {}
  private hide() {}
  abstract later(): void;
}
interface Port { id: string; open(): void; run: () => void }
type Shape = { side: number; draw(): void };
type Id = string;
enum Kind { Big, Small = 2 }
namespace Post { function send() {} }
const table = { a: 1, hide() {}, show: () => 1, last: function () {} };
const late = () => 1;
const Made = class { go() {} };
let count = 1;
export const { x, y: z } = table;
declare function outside(): void;
";
    let facts = facts_of(TS, text.as_bytes());
    let told: Vec<_> = facts
        .declarations
        .iter()
        .map(|one| {
            let name = facts.qualified(one.id).unwrap();
            (name, one.kind, one.visibility, one.replaceable)
        })
        .collect();
    let expected = [
        ("Store", Type, Private, false),
        ("Store::MOST", Field, Public, true),
        ("Store::name", Field, Public, true),
        ("Store::secret", Field, Private, false),
        ("Store::#key", Field, Private, false),
        ("Store::run", Method, Public, true),
        ("Store::constructor", Method, Public, false),
        ("Store::own", Field, Package, true),
        ("Store::size", Field, Public, true),
        ("Store::open", Method, Public, true),
        ("Store::shut", Method, Package, true),
        ("Store::#lock", Method, Private, false),
        ("Store::hide", Method, Private, false),
        ("Store::later", Method, Public, true),
        ("Port", Interface, Private, false),
        ("Port::id", Field, Public, true),
        ("Port::open", Method, Public, true),
        ("Port::run", Method, Public, true),
        // A type of an object is one with members, by whichever word it is declared.
        ("Shape", Interface, Private, false),
        ("Shape::side", Field, Public, true),
        ("Shape::draw", Method, Public, true),
        ("Id", Alias, Private, false),
        ("Kind", Enum, Private, false),
        ("Kind::Big", Variant, Public, false),
        ("Kind::Small", Variant, Public, false),
        ("Post", Module, Private, false),
        ("Post::send", Function, Private, false),
        ("table", Type, Private, false),
        ("table::a", Field, Public, false),
        ("table::hide", Method, Public, false),
        ("table::show", Method, Public, false),
        ("table::last", Method, Public, false),
        ("late", Function, Private, false),
        ("Made", Type, Private, false),
        ("Made::go", Method, Public, true),
        ("count", Constant, Private, false),
        ("x", Constant, Public, false),
        ("z", Constant, Public, false),
        ("outside", Function, Private, false),
    ]
    .map(|(name, kind, seen, replaceable)| (name.to_owned(), kind, seen, replaceable));
    assert_eq!(told, expected);
    let of_types = |facts: &FileFacts| -> Vec<_> {
        let own = facts.declarations.iter().filter(|one| one.on_type);
        own.filter_map(|one| facts.qualified(one.id)).collect()
    };
    // An object is the only one that has its members, so there is no value of its type.
    let own = [
        "Store::MOST",
        "Kind::Big",
        "Kind::Small",
        "table::a",
        "table::hide",
        "table::show",
        "table::last",
    ];
    assert_eq!(of_types(&facts), own);
    let object = facts_of(
        TS,
        b"export default { go() {}, stop, get size() { return 1; } };",
    );
    let own = ["default::go", "default::stop", "default::size"];
    assert_eq!(of_types(&object), own);
    let store = declared(&facts, "Store");
    assert_eq!(store.generics, ["T"]);
    let above: Vec<_> = store
        .supertypes
        .iter()
        .map(|one| (one.role, leads(&one.path)))
        .collect();
    assert_eq!(
        above,
        [
            (SupertypeRole::Extends, "nowhere (Base)".to_owned()),
            (SupertypeRole::Implements, "file src/file#Port".to_owned()),
        ]
    );
}

#[test]
fn what_is_written_apart_and_is_one_thing_is_one_declaration() {
    let text = "\
class A { get size(): A { return one(); } go() {} set size(value) { two(); }
  find(a: string): A; find(a: number): B; find(a: any): any { three(); } }
class B {}
function send(a: string): A;
function send(a: any): any { four(); }";
    let facts = facts_of(TS, text.as_bytes());
    assert_eq!(
        names(&facts),
        ["A", "A::size", "A::go", "A::find", "B", "send"]
    );
    for (name, expected) in [("A::size", "A"), ("A::find", "(A | B)"), ("send", "A")] {
        let own = declared(&facts, name);
        assert_eq!(short(&term(&own.result)), expected, "{name}");
    }
    // What each part uses is used by the whole, whose extent holds it.
    for (mark, name) in [
        ("one", "A::size"),
        ("two", "A::size"),
        ("three", "A::find"),
        ("four", "send"),
    ] {
        let used = references_at(&facts, text, mark)[0];
        let own = declared(&facts, name);
        assert_eq!(used.source, Some(own.id), "{mark}");
        assert!(own.extent.holds(used.site.span), "{mark}");
    }
}

/// A call picks one of the signatures, and what it writes for the parameters is in the order of that one.
#[test]
fn signatures_with_other_parameters_state_together_only_what_names_none() {
    let text = "\
class Shop {}
function turned<A, B>(a: A, b: B): B;
function turned<B, A>(b: B): B;
function turned(a: any): any {}
function back<A, B>(a: A, b: B): B;
function back<B, A>(b: B): B;
function back<A, B>(b: B): B;
function back(a: any): any {}
function same<A>(a: A): A;
function same<A>(a: A, b: A): A;
function same(a: any): any {}
function plain<A>(a: A): Shop;
function plain<B, A>(b: B): Shop;
function plain(a: any): any {}";
    for (name, expected) in [
        ("turned", "(B: )~"),
        ("back", "((B: )~ | (B: ))~"),
        ("same", "(A: )"),
        ("plain", "Shop"),
    ] {
        assert_eq!(result(TS, text, name), expected, "{name}");
    }
}

#[test]
fn a_constant_has_the_parameters_of_the_type_that_says_what_it_gives() {
    let text = "\
class Bag<T> {}
const stated: <T>() => Bag<T> = <U,>() => new Bag<U>();
const plain: () => Bag<string> = <U,>() => new Bag<string>();
const own = <U,>() => new Bag<U>();";
    let facts = facts_of(TS, text.as_bytes());
    for (name, expected) in [("stated", &["T"][..]), ("plain", &[]), ("own", &["U"])] {
        assert_eq!(declared(&facts, name).generics, expected, "{name}");
    }
}

#[test]
fn an_object_that_is_stated_to_be_of_a_type_stands_under_it() {
    for text in [
        "interface Port { go(): void } const port: Port = { go() {} };",
        "interface Port { go(): void } const port = { go() {} } satisfies Port;",
    ] {
        let facts = facts_of(TS, text.as_bytes());
        let port = declared(&facts, "port");
        assert_eq!(port.kind, Type, "{text}");
        let above: Vec<_> = port.supertypes.iter().map(|one| leads(&one.path)).collect();
        assert_eq!(above, ["file src/file#Port"], "{text}");
    }
}

#[test]
fn a_class_of_javascript_has_the_fields_that_its_code_puts_into_it() {
    let text = "class Store {} class Shop { size = 1; constructor(a) { this.store = new Store(); \
                this.size = 2; a.other = 1; } go() { this.store.open(); } }";
    let facts = facts_of(JS, text.as_bytes());
    assert_eq!(
        names(&facts),
        [
            "Store",
            "Shop",
            "Shop::size",
            "Shop::constructor",
            "Shop::store",
            "Shop::go"
        ]
    );
    let store = declared(&facts, "Shop::store");
    assert_eq!(
        (store.kind, short(&term(&store.result))),
        (Field, "Store()^".to_owned())
    );
    assert_eq!(leads_from(JS, text, "open"), "this.store . open");
}

#[test]
fn a_static_field_and_one_of_the_objects_have_the_same_name_and_types_of_their_own() {
    let rows = [
        (
            TS,
            "class Tool {} class Two { box = new Tool(); static box = 1; }",
            [(false, "Tool()^"), (true, "number^")],
        ),
        (
            JS,
            "class Tool {} class Two { static box = 1; constructor() { this.box = new Tool(); } }",
            [(true, "number^"), (false, "Tool()^")],
        ),
    ];
    hold(rows.map(|(file, text, expected)| {
        let facts = facts_of(file, text.as_bytes());
        let own = facts.declarations.iter().filter(|one| one.name == "box");
        let told: Vec<_> = own
            .map(|one| (one.on_type, short(&term(&one.result))))
            .collect();
        let expected = expected.map(|(on_type, own)| (on_type, own.to_owned()));
        (text.to_owned(), told, expected.to_vec())
    }));
}

#[test]
fn an_object_stands_under_what_is_spread_in_it() {
    let start = "import { far } from './far'; const near = { go() {} };";
    let rows = [
        ("{ ...near }", "file src/file#near"),
        ("{ go() {}, ...far }", "import src/far#far"),
        // What it brings is not known, and a gap says so.
        ("{ ...make() }", "nowhere (make())"),
    ];
    hold(rows.map(|(written, expected)| {
        let text = format!("{start} const own = {written};");
        let facts = facts_of(TS, text.as_bytes());
        let above = declared(&facts, "own").supertypes.iter();
        let told: Vec<_> = above.map(|one| leads(&one.path)).collect();
        (written.to_owned(), told, vec![expected.to_owned()])
    }));
}

/// Without the word a search for the name would say that there is no such definition.
#[test]
fn a_name_that_is_defined_and_that_no_declaration_holds_is_kept_as_a_word() {
    let rows = [
        (JS, "register({ ringIt() {} });", true),
        (JS, "register({ 'ringIt': 1 });", true),
        (TS, "type Own = Base & { ringIt(): void };", true),
        (TS, "interface Own { inner: { ringIt: string } }", true),
        // Two things of one name that only their blocks see are not told apart.
        (TS, "{ class ringIt {} } { class ringIt {} }", true),
        (TS, "{ enum Own { ringIt } } { enum Own {} }", true),
        (JS, "module.exports = function ringIt() {};", true),
        (JS, "module.exports = class ringIt {};", true),
        (JS, "const app = {}; app.ringIt = function () {};", true),
        (JS, "const app = {}; app['ringIt'] = function () {};", true),
        (
            JS,
            "function f() { exports.ringIt = function () {}; }",
            true,
        ),
        (JS, "function f() { const ringIt = () => {}; }", true),
        (JS, "function f(ringIt) { register({ ringIt }); }", true),
        (
            JS,
            "Object.defineProperty(app, 'ringIt', { value: function () {} });",
            true,
        ),
        (
            JS,
            "Object.defineProperty(exports, 'ringIt', { value: function () {} });",
            true,
        ),
        (
            JS,
            "Object.defineProperty(Queue.prototype, 'ringIt', { value: own });",
            true,
        ),
        (
            TS,
            "import { Mail } from './mail'; import send = Mail.ringIt;",
            true,
        ),
        // It defines nothing to give a member a value, and the reference says where that leads.
        (JS, "const app = {}; app.ringIt = 1;", false),
        // The name at the end of an element is the one that it began with.
        (TSX, "const own = <ui.ringIt></ui.ringIt>;", false),
    ];
    hold(rows.map(|(file, text, expected)| {
        let facts = facts_of(file, text.as_bytes());
        let is_word = facts.words.contains(&"ringIt".to_owned());
        (text.to_owned(), is_word, expected)
    }));
}

#[test]
fn a_name_at_a_place_that_cannot_be_read_is_kept_as_a_word() {
    let rows = [
        // The grammar has no type arguments and no member behind the type of an import.
        ("let own: import('./api').Page<ringIt>;", true),
        ("type Own = import('./api').Order['ringIt'];", true),
        ("function f(own: import('./api').Order['ringIt']) {}", true),
        // Where all of the text is read, a text in it names nothing.
        ("go('ringIt');", false),
    ];
    hold(rows.map(|(text, expected)| {
        let facts = facts_of(TS, text.as_bytes());
        let is_word = facts.words.contains(&"ringIt".to_owned());
        (text.to_owned(), is_word, expected)
    }));
}

const WORLD: &str = "\
class Store { id: string; open(): Store { return this; } }
class Shop { open(): void {} }
enum Kind { Big }
function make(): Store { return new Store(); }
function load(): Promise<Store> { return Promise.resolve(make()); }
const MOST: number = 5;
class Bag<T> { item: T; }
const table = { hide() {} };
const shared = new Store();
const build = <T,>(): Bag<T> => new Bag<T>();
";

#[test]
fn a_value_has_the_type_that_its_expression_gives() {
    let start = format!(
        "{WORLD}async function f(store: Store, maybe: Store | null, stores: Store[], \
         key: boolean, thing: any) {{ const own = () => make(); "
    );
    for (written, expected) in [
        ("make()", "make()"),
        // Only what is called by its own name takes the types that the call writes.
        ("make<Shop>()", "make<Shop>()"),
        ("(make<Shop>)()", "make<Shop>()"),
        ("build<Shop>()", "build<Shop>()"),
        ("store.open<Shop>()", "Store.open<Shop>()"),
        ("own<Shop>()", "make()^"),
        ("(make as any)<Shop>()", "make()"),
        ("store.open().open()", "Store.open().open()"),
        ("store.id", "Store.id"),
        ("store['id']", "Store.id"),
        ("store[key]", "?UnknownReceiver"),
        ("new Store()", "Store()"),
        ("new Bag<Shop>()", "Bag<Shop>()"),
        ("new Map<string, Store>()", "Map<string, Store>"),
        ("Store", "value Store"),
        ("Kind.Big", "class Kind.Big"),
        ("make", "fn -> make()"),
        ("table", "class table"),
        ("MOST", "number"),
        ("shared", "Store()"),
        ("await load()", "await load()"),
        ("await store", "Store"),
        ("stores[0]", "Store"),
        ("make()[0]", "make()[0]"),
        ("[store, make()]", "Array<(Store | make())>"),
        ("[...stores]", "Array<Store>"),
        ("key ? store : null", "(Store | null)"),
        ("maybe ?? store", "(((Store | null) - null) | Store)"),
        (
            "maybe || store",
            "(((Store | null) - (null | false)) | Store)",
        ),
        ("maybe && store", "(null | Store)"),
        ("store as Shop", "Shop~"),
        ("<Shop>store", "Shop~"),
        ("maybe!", "((Store | null) - null)~"),
        ("store satisfies Shop", "Store"),
        ("(1, store)", "Store"),
        ("store?.open()", "(Store.open() | null)"),
        ("'a'", "string"),
        ("`a${1}`", "string"),
        ("1", "number"),
        ("/a/", "RegExp"),
        ("!key", "boolean"),
        ("1 < 2", "boolean"),
        ("typeof key", "string"),
        ("undefined", "null"),
        ("() => store", "fn -> Store^"),
        ("async () => store", "fn -> Promise<Store>^"),
        ("(): Shop => thing", "fn -> Shop"),
        ("thing", "?UnknownReceiver"),
        ("thing.id", "?UnknownReceiver"),
        ("function* () {}", "fn -> ?UnknownReceiver"),
    ] {
        let text = format!("const value = {written}; }}");
        assert_eq!(local(TS, &start, &text, "value"), expected, "{written}");
    }
}

/// The two grammars give other nodes for the same text here.
#[test]
fn what_both_languages_write_alike_says_the_same_in_both() {
    let made = "function make() {} function f() { ";
    let getters = [
        (TS, "class Shop { static get size() { return 1; } }"),
        // Only this grammar has a word for the two when a line ends between them.
        (JS, "class Shop { static get\n size() { return 1; } }"),
    ];
    hold(getters.map(|(file, class)| {
        let given = local(file, made, "const got = make?.(); }", "got");
        let facts = facts_of(file, class.as_bytes());
        let size = declared(&facts, "Shop::size");
        let told = (given, size.kind, size.on_type);
        let right = ("(make() | null)".to_owned(), Field, true);
        (file.to_owned(), told, right)
    }));
}

#[test]
fn a_type_is_read_as_the_text_states_it() {
    for (written, expected) in [
        ("string", "string"),
        ("null", "null"),
        ("undefined", "null"),
        ("Store | undefined", "(Store | null)"),
        ("Store[]", "Array<Store>"),
        ("readonly Store[]", "Array<Store>"),
        ("Array<Store>", "Array<Store>"),
        ("Promise<Store>", "Promise<Store>"),
        ("[Store, Shop]", "[_, _]<Store, Shop>"),
        ("[one: Store, other?: Shop]", "[_, _]<Store, (Shop | null)>"),
        // How many values stand before a place behind the rest is not known.
        ("[Store, ...Shop[]]", "Array<(Store | Shop)>"),
        ("[Store, ...rest: Shop[]]", "Array<(Store | Shop)>"),
        ("() => Store", "fn -> Store"),
        ("(Store)", "Store"),
        ("'a' | 'b'", "string"),
        ("typeof table", "class table"),
        ("Store & Shop", "(Store & Shop)"),
        // Whatever may be done with its members, it has those of the type.
        ("Readonly<Store>", "Store"),
        ("Store['id']", "Store.id"),
        ("keyof Store", "?UnknownReceiver"),
        ("any", "?UnknownReceiver"),
        ("Bound", "(Bound: Store)"),
        // What it has to be may speak of itself.
        ("Round", "(Round: Promise)"),
        ("Free", "(Free: )"),
    ] {
        let start =
            format!("{WORLD}function f<Bound extends Store, Round extends Promise<Round>, Free>(");
        let text = format!("value: {written}) {{}}");
        assert_eq!(local(TS, &start, &text, "value"), expected, "{written}");
    }
}

#[test]
fn a_declaration_says_what_using_it_gives() {
    let text = "\
class Store {
  open(): this { return this; }
  quiet() {}
  async later() { return new Store(); }
  *each() { yield 1; }
  store = new Store();
  either(a) { if (a) return 1; return new Store(); }
  static make() { return new this(); }
}
type Alias = Store | null;
enum Kind { Big }
const store = new Store();
let changed = new Store();
changed = other();
const { store: inner } = store;
class Late { constructor() { this.a = 1; } a; }
";
    for (name, expected) in [
        ("Store::open", "this"),
        ("Store::quiet", "null^"),
        ("Store::later", "Promise<Store()>^"),
        ("Store::each", "?UnknownReceiver"),
        ("Store::store", "Store()^"),
        ("Store::either", "(number | Store())^"),
        ("Store::make", "this^"),
        ("Alias", "(Store | null)"),
        ("Kind::Big", "Kind"),
        ("store", "Store()"),
        // Any code of the file may have put something else into it.
        ("changed", "?UnknownReceiver"),
        ("inner", "Store().store"),
        ("Late::a", "number^"),
    ] {
        assert_eq!(result(TS, text, name), expected, "{name}");
    }
    let class = "class Store {}";
    let default = format!("export default new Store(); {class}");
    assert_eq!(result(TS, &default, "default"), "Store()");
    // Whoever takes the module in can put something else into it.
    let member = format!("exports.store = new Store(); {class}");
    assert_eq!(result(JS, &member, "store"), "Store()^");
}

#[test]
fn a_name_from_elsewhere_stands_for_whatever_is_declared_there() {
    let rows = [
        (
            TS,
            "import { api as own } from './api';",
            "own",
            "value src/api#api",
        ),
        (
            TS,
            "import * as all from './api';",
            "all.api",
            "value src/api#api",
        ),
        (
            JS,
            "const all = require('./api');",
            "all",
            "value src/api#default",
        ),
        (
            TS,
            "import { Api } from './api';",
            "new Api()",
            "src/api#Api()",
        ),
        (
            TS,
            "import * as all from './api'; declare const own: all.Api;",
            "own",
            "src/api#Api",
        ),
        (
            TS,
            "import * as all from './api'; declare const own: typeof all.Api;",
            "own",
            "value src/api#Api",
        ),
        // Which namespace holds the type is told by no path.
        (
            TS,
            "import { Api } from './api'; declare const own: Api.Options;",
            "own",
            "Options",
        ),
        (
            TS,
            "declare const own: import('./api').Api;",
            "own",
            "src/api#Api",
        ),
        (
            TS,
            "declare const own: typeof import('./api').api;",
            "own",
            "value src/api#api",
        ),
        (
            TS,
            "namespace Out { export namespace In { export let api: Api; } } \
             declare const own: typeof Out.In.api;",
            "own",
            "value src/file/Out/In#api",
        ),
        // Nothing that is graphed can declare it.
        (
            TS,
            "import { api } from '../../api';",
            "api",
            "?UnknownReceiver",
        ),
    ];
    hold(rows.map(|(file, before, written, expected)| {
        let before = format!("{before} function f() {{ ");
        let text = format!("const got = {written}; }}");
        let told = local(file, &before, &text, "got");
        (before, told, expected.to_owned())
    }));
    let below = "const got = late(); } const late = pick();";
    assert_eq!(local(TS, "function f() { ", below, "got"), "late()");
    let changed = "const got = late; } let late = pick(); late = pick();";
    assert_eq!(
        local(TS, "function f() { ", changed, "got"),
        "?UnknownReceiver"
    );
}

#[test]
fn a_comment_states_types_in_javascript_which_are_only_assumed() {
    let world = "import { Shop } from './shop'; class Store {} \n";
    let mut rows = Vec::new();
    for (written, expected) in [
        ("Store", "Store~"),
        ("?Store", "(Store~ | null~)~"),
        ("!Store", "Store~"),
        ("Store=", "(Store~ | null~)~"),
        ("Store|null", "(Store~ | null~)~"),
        ("(Store|Shop)", "(Store~ | src/shop#Shop~)~"),
        ("Store[]", "Array<Store~>~"),
        ("Array<Store>", "Array<Store~>~"),
        ("Array.<Store>", "Array<Store~>~"),
        ("Promise<Store>", "Promise<Store~>~"),
        ("import('./other').Store", "src/other#Store~"),
        ("import('./other')", "?UnknownReceiver"),
        ("function(string): Store", "fn -> Store~~"),
        ("(a: string) => Store", "fn -> Store~~"),
        ("'a'", "string~"),
        ("{a: string}", "object~"),
        ("*", "?UnknownReceiver"),
        ("Store |", "?UnknownReceiver"),
    ] {
        let start = format!("{world}/** @param {{{written}}} value  Some words. */ function f(");
        let told = local(JS, &start, "value) {}", "value");
        rows.push((written.to_owned(), told, expected.to_owned()));
    }
    hold(rows);
    let text = "\
/** @typedef {Store|null} Maybe */
class Store {
  /** @type {Store} */ inner;
  /** @returns {Maybe} */ open() {}
  /** @return {Store} */ get size() {}
}
/** @type {Store} */ const store = other();
/** @type {function(): Store} */ const make = () => other();
/** @param {object} options @param {Store} options.store @param {Store} [last=1] */
function f(options, last) { /** @type {Store} */ let own; own; /** @type {Store} */ (last); }
";
    for (name, expected) in [
        ("Maybe", "(Store~ | null~)~"),
        ("Store::inner", "Store~"),
        ("Store::open", "Maybe~"),
        ("Store::size", "Store~"),
        ("store", "Store~"),
        ("make", "Store~"),
    ] {
        assert_eq!(result(JS, text, name), expected, "{name}");
    }
    assert_eq!(local(JS, "", text, "last@2"), "(Store~ | null~)~");
    assert_eq!(local(JS, "", text, "own@2"), "Store~");
    let facts = facts_of(JS, text.as_bytes());
    assert_eq!(declared(&facts, "Maybe").kind, Alias);
    // A comment is searched for names, though none of them is a reference.
    assert!(facts.words.contains(&"Maybe".to_owned()));
}

#[test]
fn a_comment_states_the_type_of_a_field_where_it_is_given_a_value() {
    let text = "class Store {} class Shop { constructor(store) { \
                /** @type {Store} */ this.one = store; \
                /** @type {Store|null} */ this.two = null; \
                this.three = null; /** @type {Store} */ this.three = store; } }";
    let rows = [
        ("Shop::one", "Store~"),
        ("Shop::two", "(Store~ | null~)~"),
        ("Shop::three", "Store~"),
    ];
    hold(rows.map(|(name, expected)| {
        let told = result(JS, text, name);
        (name.to_owned(), told, expected.to_owned())
    }));
}

#[test]
fn a_comment_speaks_of_the_function_that_a_member_is_given() {
    let text = "class Store { open() {} } const app = {}; \
                /** @param {Store} s */ app.go = function (s) { s.open(); };";
    assert_eq!(short(&leads_from(JS, text, "open@2")), "Store~ . open");
}

#[test]
fn a_comment_states_no_type_where_the_language_does() {
    let text = "/** @param {string} a */ function f(a) {}";
    assert_eq!(local(TS, "", text, "a@2"), "?UnknownReceiver");
}

const SHAPES: &str = "\
class A { id: B; next: A | null; }
class B {}
interface Circle { kind: 'circle'; radius: A }
interface Square { kind: 'square'; side: B; edge?: A }
class Dot { readonly kind = 'dot'; }
type Shape = Circle | Square | Dot;
function f(a: A | null, b: B, s: A | B, k: Shape, o: Circle | Other, list: A[], u) { ";

/// The type of a variable at a place of a function with the parameters of [`SHAPES`].
fn within(body: &str, mark: &str) -> String {
    local(TS, SHAPES, &format!("{body} }}"), mark)
}

#[test]
fn a_check_leaves_the_types_that_it_does_not_take_away() {
    let truth = "((A | null) - (null | false))";
    let there = "((A | null) - null)";
    for (body, mark, expected) in [
        ("if (a === null) { a; }", "a@2", "((A | null) & null)"),
        ("if (a === null) { b; } a;", "a@2", "(A | null)"),
        ("if (a === null) { return; } a;", "a@2", there),
        ("if (a !== undefined) { a; }", "a@2", there),
        ("if (null === a) { throw b; } a;", "a@2", there),
        ("if (a == null) { return; } a;", "a@2", there),
        ("if (a != null) { a; }", "a@2", there),
        ("if (a) { a; }", "a@2", truth),
        ("if (!a) return; a;", "a@2", truth),
        ("if (!!a) a;", "a@2", truth),
        ("a && a;", "a@2", truth),
        ("a === null || a;", "a@2", there),
        ("a ? a : b;", "a@2", truth),
        ("while (a) { a; }", "a@2", truth),
        ("for (; a; ) { a; }", "a@2", truth),
        (
            "for (const x of list) { if (!a) continue; a; }",
            "a@2",
            truth,
        ),
        ("if (a && b) { a; }", "a@2", truth),
        ("if (a === null || b) return; a;", "a@2", there),
        (
            "if (s instanceof A) { s; } else { s; }",
            "s@2",
            "((A | B) & A())",
        ),
        (
            "if (s instanceof A) { s; } else { s; }",
            "s@3",
            "((A | B) - A())",
        ),
        (
            "if (typeof u === 'string') { u; } else { u; }",
            "u@2",
            "(?UnknownReceiver & string)",
        ),
        (
            "if (typeof u !== \"number\") { u; }",
            "u@2",
            "(?UnknownReceiver - number)",
        ),
        ("if (typeof a === 'undefined') return; a;", "a@2", there),
        // It says that it is some object, and nothing of which one.
        ("if (typeof s === 'object') { s; }", "s@2", "(A | B)"),
        // A check of a part of a value says nothing of the value.
        ("if (a.next) { a; }", "a@2", "(A | null)"),
    ] {
        assert_eq!(within(body, mark), expected, "{mark} in {body}");
    }
}

#[test]
fn a_tag_takes_away_the_variants_that_have_another_one() {
    for (body, mark, expected) in [
        (
            "if (k.kind === 'circle') { k; } else { k; }",
            "k@2",
            "(Shape - (Square | Dot))",
        ),
        (
            "if (k.kind === 'circle') { k; } else { k; }",
            "k@3",
            "(Shape - Circle)",
        ),
        (
            "if ('dot' != k.kind) return; k;",
            "k@2",
            "(Shape - (Circle | Square))",
        ),
        (
            "if ('radius' in k) { k; } else { k; }",
            "k@2",
            "(Shape - (Square | Dot))",
        ),
        (
            "if ('radius' in k) { k; } else { k; }",
            "k@3",
            "(Shape - Circle)",
        ),
        // One that may lack it is there on both ways.
        ("if ('edge' in k) { k; } else { k; }", "k@3", "Shape"),
        (
            "switch (k.kind) { case 'circle': k; break; default: k; }",
            "k@2",
            "(Shape - (Square | Dot))",
        ),
        (
            "switch (k.kind) { case 'circle': k; break; default: k; }",
            "k@3",
            "(Shape - Circle)",
        ),
        (
            "switch (k.kind) { case 'circle': case 'dot': k; }",
            "k@2",
            "(Shape - Square)",
        ),
        // The way from the case before goes on here.
        (
            "switch (k.kind) { case 'circle': b; case 'dot': k; }",
            "k@2",
            "Shape",
        ),
        // Nothing is known of a variant that another file declares.
        (
            "if (o.kind === 'circle') { o; } else { o; }",
            "o@3",
            "(Circle | Other)",
        ),
        ("if (k.kind === b) { k; }", "k@2", "Shape"),
    ] {
        assert_eq!(within(body, mark), expected, "{mark} in {body}");
    }
}

#[test]
fn a_variable_has_what_every_way_to_the_place_gives_it() {
    let unknown = "?UnknownReceiver";
    let rows = [
        ("let x = a; x;", "x@2", "(A | null)"),
        ("let x; x = b; x;", "x@3", "B"),
        ("let x = b; if (u) x = a; x;", "x@3", "(A | null | B)"),
        // The text says what it may be, whatever it is given.
        ("let x: A = u; x; x = u; x;", "x@4", "A"),
        ("a = u; a;", "a@2", "(A | null)"),
        // It comes into the loop from its end as well.
        (
            "let x = b; while (u) { x; x = u; }",
            "x@2",
            "(B | ?UnknownReceiver)",
        ),
        (
            "let x = b; do { x; } while (x = u);",
            "x@2",
            "(B | ?UnknownReceiver)",
        ),
        (
            "let x = b; for (;; x = u) { x; }",
            "x@3",
            "(?UnknownReceiver | B)",
        ),
        (
            "if (!a) return; while (u) { a; a = u; }",
            "a@2",
            "(A | null)",
        ),
        // Another variable of that name is changed there.
        (
            "let x = b; while (u) { x; { let x = u; x = u; } }",
            "x@2",
            "B",
        ),
        ("for (const x of list) { x; }", "x@2", "A"),
        ("for (const x in list) { x; }", "x@2", "string"),
        (
            "let x = b; try { x = a; go(); } catch (e) { x; }",
            "x@3",
            "(B | ?UnknownReceiver)",
        ),
        ("try { go(); } catch (e) { e; }", "e@2", unknown),
        ("const x = b; { const x = a; x; } x;", "x@3", "(A | null)"),
        ("const x = b; { const x = a; x; } x;", "x@4", "B"),
        // It is the variable of the block, which has no value yet.
        ("const x = b; { x; const x = a; }", "x@2", unknown),
        ("if (u) { var x = b; } x;", "x@2", "B"),
        // Without a function nothing between the brackets runs.
        ("let x = b; u?.(x = a); x;", "x@3", "(A | null | B)"),
        ("const { id, next: x } = a; id; x;", "id", "(A | null).id"),
        (
            "const { id, next: x } = a; id; x;",
            "x@2",
            "(A | null).next",
        ),
        (
            "const { next: x = b } = a; x;",
            "x@2",
            "((A | null).next | B)",
        ),
        ("const { id, ...x } = a; x;", "x@2", unknown),
        ("const [x, y] = list; y;", "y@2", "A"),
        ("const [x, y] = [a, b]; y;", "y@2", "B"),
        ("const [x, y] = [/* one */ b, k]; y;", "y@2", "Shape"),
        // Behind a place that is left out or a list that is spread it may be any of them.
        ("const [x, y, z] = [b, , k]; y;", "y@2", "(B | Shape)^"),
        ("const [x, y] = [...list, b]; y;", "y@2", "(A | B)^"),
        ("const [x, y] = [b, ...list]; x;", "x@2", "B"),
        ("const [x, ...y] = [a, b]; y;", "y@2", "Array<B>"),
        ("const [, ...x] = list; x;", "x@2", "Array<A>"),
        ("let x; ({ id: x } = b); x;", "x@3", "B.id"),
        // The targets are given their values one after the other.
        ("let x = b; [x, x.id] = [k, 1];", "x@3", unknown),
        ("let x = b; for ([x, x.id] of list) {}", "x@3", unknown),
        ("let x = 1; x += 1; x;", "x@3", unknown),
        ("let x = a; x ??= b; x;", "x@3", "(((A | null) - null) | B)"),
        // A function sees what is around it, as it is when the function runs.
        ("const x = b; const g = () => x;", "x@2", "B"),
        ("let x = b; const g = () => x; x = a;", "x@2", unknown),
        ("let x = b; const g = () => { x = a; }; x;", "x@3", unknown),
        (
            "if (!a) return; const g = () => a;",
            "a@2",
            "((A | null) - (null | false))",
        ),
        // One that is declared can run before the check.
        ("if (!a) return; function g() { a; }", "a@2", "(A | null)"),
        ("let x: A = u; const g = () => { x = u; }; x;", "x@3", "A"),
        // The text that runs there may change any variable.
        ("let x = b; eval(u); x;", "x@2", "(B | ?UnknownReceiver)"),
        (
            "let x = b; label: { x = a; break label; } x;",
            "x@3",
            "(B | A | null)",
        ),
    ];
    hold(rows.map(|(body, mark, expected)| {
        let read = format!("{mark} in {body}");
        (read, within(body, mark), expected.to_owned())
    }));
}

#[test]
fn a_constant_of_the_file_is_known_before_its_line_is_reached() {
    let text = "function f() { a.go(); b.go(); c.go(); d.go(); } const a: Store = make(); \
                const b = new Store(); const c = { go() {} }; const d = make(); class Store {}";
    let told: Vec<_> = ["go", "go@2", "go@3", "go@4"]
        .iter()
        .map(|mark| short(&leads_from(TS, text, mark)))
        .collect();
    assert_eq!(
        told,
        [
            "Store . go",
            "Store() . go",
            "class c . go",
            // Its line says what it is, and no line in between could change that.
            "value d . go"
        ]
    );
    // Its type is meant as it is where the constant stands.
    let text = "export namespace Near { export class At {} } namespace App { \
                namespace Near { export class At {} } function f() { a.go(); } \
                const a: Near.At = make(); }";
    let told = short(&leads_from(TS, text, "go"));
    assert_eq!(told, "src/file/App/Near#At . go");
}

#[test]
fn this_is_the_object_or_the_class_whose_member_runs() {
    let text = "class A extends B { go() { this.a(); super.b(); const g = () => this.c(); \
                function h() { this.d(); } } static make() { this.e(); } field = this.f(); } \
                const table = { go() { this.g(); }, late: () => this.i() }; this.h();";
    for (mark, expected) in [
        ("a", "this . a"),
        ("b", "parent . b"),
        ("c", "this . c"),
        // Whoever calls it says what it is.
        ("d", "?UnknownReceiver . d"),
        ("e", "class this . e"),
        ("f", "this . f"),
        ("g@2", "class this . g"),
        ("h@2", "?UnknownReceiver . h"),
        // It has the object of the place where it is written.
        ("i", "?UnknownReceiver . i"),
    ] {
        assert_eq!(leads_from(TS, text, mark), expected, "{mark}");
    }
}

#[test]
fn a_name_is_told_with_what_it_is_used_for() {
    let text = "\
import { Kind } from './kind';
class Bag extends Base implements Port { size: Size = 1; }
function each(run) {}
function send() {}
export function f(bag: Bag) {
  each(send);
  const own = { send, bag: bag.size };
  bag.size = 2;
  new Bag();
  Kind.Big;
  return own;
}";
    let facts = facts_of(TS, text.as_bytes());
    for (mark, roles) in [
        ("Kind", &[ReferenceRole::Import][..]),
        ("Base", &[ReferenceRole::Supertype]),
        ("Port", &[ReferenceRole::Supertype]),
        ("Size", &[ReferenceRole::Type]),
        ("Bag@2", &[ReferenceRole::Type]),
        ("each@2", &[ReferenceRole::Call]),
        ("send@2", &[ReferenceRole::Value]),
        ("send@3", &[ReferenceRole::Value]),
        ("size@2", &[ReferenceRole::Value]),
        ("size@3", &[ReferenceRole::Value]),
        ("Bag@3", &[ReferenceRole::Call]),
        ("Kind@2", &[ReferenceRole::Value]),
        ("Big", &[ReferenceRole::Value]),
        // A local variable is no reference.
        ("bag@3", &[]),
        ("own@2", &[]),
    ] {
        let told: Vec<ReferenceRole> = references_at(&facts, text, mark)
            .iter()
            .map(|one| one.role)
            .collect();
        assert_eq!(told, roles, "{mark}");
    }
    let used = references_at(&facts, text, "each@2")[0];
    assert_eq!(used.source, Some(declared(&facts, "f").id));
    // The key of an object may be meant by its name, and no reference says so.
    assert!(facts.words.contains(&"bag".to_owned()));
}

#[test]
fn a_function_inside_another_is_never_taken_for_one_of_the_same_name_outside() {
    let text = "function inner() {} function f() { inner(); function inner() {} }";
    assert_eq!(leads_from(TS, text, "inner@2"), "nowhere (inner)");
    let facts = facts_of(TS, text.as_bytes());
    assert_eq!(gaps(&facts, text), ["SeveralTargets inner"]);
    assert_eq!(names(&facts), ["inner", "f", "f::inner"]);
    let shadowed = "function send() {} function f(send) { send(); }";
    let facts = facts_of(TS, shadowed.as_bytes());
    assert!(references_at(&facts, shadowed, "send@3").is_empty());
}

#[test]
fn what_its_own_file_gives_another_value_keeps_its_kind_and_is_rebound() {
    for (file, text, kind, is_rebound) in [
        (
            JS,
            "function a(b) { return 1; } a = other; module.exports = { a };",
            Function,
            true,
        ),
        (
            TS,
            "export function a(b: number) { return 1; } function c() { a = other; }",
            Function,
            true,
        ),
        (
            JS,
            "a = other; export function a(b) { return 1; }",
            Function,
            true,
        ),
        (
            JS,
            "class a {} a = other; module.exports = { a };",
            Type,
            true,
        ),
        (JS, "export let a = b => 1; a = other;", Function, true),
        (JS, "export let a = class {}; a = other;", Type, true),
        // It never brought a function of its own, and a call of it calls whatever it holds.
        (JS, "export let a = null; a = other;", Constant, false),
        (
            JS,
            "export let a = { go() {} }; a = other;",
            Constant,
            false,
        ),
        // Something else that has the same name is changed.
        (
            JS,
            "export function a() {} function c() { let a; a = other; }",
            Function,
            false,
        ),
        (
            JS,
            "export function a() {} other.a = other;",
            Function,
            false,
        ),
    ] {
        let facts = facts_of(file, text.as_bytes());
        let own = declared(&facts, "a");
        assert_eq!((own.kind, own.rebound), (kind, is_rebound), "{text}");
        if kind == Function && is_rebound {
            let told = (short(&term(&own.result)), own.parameters.len());
            assert_eq!(told, ("number^".to_owned(), 1), "{text}");
        }
    }
    // What is imported is declared elsewhere, and the name says nothing of that any more.
    let text = "import { a } from './b'; a = other; a();";
    assert_eq!(leads_from(JS, text, "a@3"), "nowhere (a)");
    // Nothing keeps a list of JavaScript from being given something else.
    let list = "class A {} const list = [new A()]; list;";
    assert_eq!(local(JS, "function f() { ", list, "list@2"), "Array<A()^>");
    assert_eq!(local(TS, "function f() { ", list, "list@2"), "Array<A()>");
}

#[test]
fn a_member_that_its_file_gives_another_function_is_rebound() {
    let text = "\
class A {
  run = () => 1; own() {} taken() {} put() {} kept() {} one() {} two() {} three() {} four() {}
  static make() {} static made() {}
  constructor() { this.run = other; this.own = other; this.taken = this.kept.bind(this); }
  static { this.made = other; }
}
const table = { run: () => 1, kept: () => 1 };
table.run = other;
A.prototype.put = other;
A.make = other;
const a = new A();
a.one = other;
Object.assign(A.prototype, { two: other });
Object.defineProperty(A.prototype, 'three', { value: other });
class B { any() {} }
Object.assign(B.prototype, other);
A.prototype['four'] = other;
class C { any() {} }
C.prototype[a] = other;
const box = { go() {}, set() { const self = this; self.go = other; } };
const all = { first: () => 1, second() {}, ...table, last() {} };";
    let facts = facts_of(JS, text.as_bytes());
    for (name, is_rebound) in [
        ("A::run", true),
        ("A::own", true),
        ("A::taken", true),
        ("A::put", true),
        ("A::make", true),
        ("A::made", true),
        ("A::one", true),
        ("A::two", true),
        ("A::three", true),
        // Whatever is put there may have any name.
        ("B::any", true),
        ("A::four", true),
        ("C::any", true),
        ("A::kept", false),
        ("table::run", true),
        ("box::go", true),
        ("table::kept", false),
        // What is spread behind it may have the same name.
        ("all::first", true),
        ("all::second", true),
        ("all::last", false),
    ] {
        let own = declared(&facts, name);
        assert_eq!((own.kind, own.rebound), (Method, is_rebound), "{name}");
    }
}

#[test]
fn a_member_that_is_bound_to_its_object_is_the_same_one() {
    let text = "\
class Base { go() {} }
class Own extends Base {
  constructor() { super(); this.run = this.run.bind(this); this.go = this.go.bind(this); }
  start() { this.late = this.late.bind(this); const self = this; self.last = this.last.bind(self); }
  run() {} late() {} last() {}
}
const table = { run: () => 1 };
table.run = table.run.bind(table);";
    let facts = facts_of(JS, text.as_bytes());
    for name in ["Own::run", "Own::late", "Own::last", "table::run"] {
        let own = declared(&facts, name);
        assert_eq!((own.kind, own.rebound), (Method, false), "{name}");
    }
    // A field would hide the member of the class above.
    assert!(!names(&facts).contains(&"Own::go".to_owned()));
    // The function of another object is another one.
    let other = "class A { go() {} set(a) { this.go = a.go.bind(this); } }";
    let facts = facts_of(JS, other.as_bytes());
    assert!(declared(&facts, "A::go").rebound);
}

#[test]
fn a_field_that_an_object_may_not_have_leaves_the_member_of_the_class_above() {
    let within =
        |code: &str| format!("class A extends B {{ constructor(a) {{ super(); {code} }} }}");
    for (text, is_rebound) in [
        (within("this.go = b;"), false),
        (within("if (a) this.go = b;"), true),
        (within("while (a) this.go = b;"), true),
        // Whoever is given the function runs it or not.
        (within("a(() => { this.go = b; });"), true),
        // It is not reached on every way.
        (within("if (a) return; this.go = b;"), true),
        (within("if (a) this.go = b; this.go = c;"), false),
        (
            "class A extends B { set() { this.go = b; } }".to_owned(),
            true,
        ),
        (
            "class A extends mix(B) { constructor(a) { if (a) this.go = b; } }".to_owned(),
            true,
        ),
        // There is nothing else that could be meant.
        (
            "class A { constructor(a) { if (a) this.go = b; } }".to_owned(),
            false,
        ),
        (
            "class A extends B { go; constructor(a) { if (a) this.go = b; } }".to_owned(),
            false,
        ),
    ] {
        let facts = facts_of(JS, text.as_bytes());
        let own = declared(&facts, "A::go");
        assert_eq!((own.kind, own.rebound), (Field, is_rebound), "{text}");
    }
}

#[test]
fn what_stands_under_a_decorator_is_rebound() {
    let members = "@log class a { @log go() {} @log run = () => 1; @log get size() { return 1; } \
                   @log count = 1; plain() {} constructor(@log b) {} }";
    for (file, text, name, is_rebound) in [
        (TS, members, "a", true),
        (TS, members, "a::go", true),
        (TS, members, "a::run", true),
        (TS, members, "a::size", true),
        // It holds a value, which the text states.
        (TS, members, "a::count", false),
        (TS, members, "a::plain", false),
        (TS, members, "a::constructor", false),
        (JS, "class a { @log go() {} }", "a::go", true),
        (TS, "@log export class a {}", "a", true),
        (TS, "const a = @log class {};", "a", true),
    ] {
        let facts = facts_of(file, text.as_bytes());
        assert_eq!(
            declared(&facts, name).rebound,
            is_rebound,
            "{name} in {text}"
        );
    }
}

#[test]
fn a_namespace_that_is_written_with_a_dot_is_one_in_the_other() {
    let text = "namespace A.B { export function run() {} } A.B.run();";
    assert_eq!(leads_from(TS, text, "run@2"), "file src/file/A/B#run");
}

#[test]
fn an_element_of_a_page_calls_the_component_that_its_name_leads_to() {
    let text = "\
import { Item } from './item';
import * as ui from './ui';
import Pane = ui.Panel;
function Card() { return null; }
const Later = lazy();
export const App = () => <Card size={make()}><Item /><ui.Button /><Pane /><Later /><div /></Card>;";
    let facts = facts_of(TSX, text.as_bytes());
    let told = |mark: &str| -> Vec<_> {
        let found = references_at(&facts, text, mark);
        let all = found.iter().map(|one| (one.role, target(&one.target)));
        all.collect()
    };
    // Only the way it is written says so, which is a condition of it.
    for (mark, role, expected) in [
        ("Card@2", ReferenceRole::Call, "file src/file#Card if JSX"),
        ("Item@2", ReferenceRole::Call, "import src/item#Item if JSX"),
        ("Button", ReferenceRole::Call, "import src/ui#Button if JSX"),
        ("Pane@2", ReferenceRole::Call, "import src/ui#Panel if JSX"),
        ("Later@2", ReferenceRole::Value, "file src/file#Later"),
        ("make", ReferenceRole::Call, "nowhere (make)"),
    ] {
        assert_eq!(told(mark), [(role, expected.to_owned())], "{mark}");
    }
    assert_eq!(told("div"), []);
    assert_eq!(told("Card@3"), []);
}

#[test]
fn what_only_a_run_can_tell_leaves_a_gap() {
    let cases: [(&str, &str, &[&str]); 19] = [
        (
            TS,
            "const table = {}; function f(name) { table[name](); table[name]; }",
            &["DynamicName name"],
        ),
        (TS, "eval('a');", &["DynamicRegistration eval('a')"]),
        (
            TS,
            "new Function('a');",
            &["DynamicRegistration new Function('a')"],
        ),
        (TS, "Function('a');", &["DynamicRegistration Function('a')"]),
        (TS, "import { eval } from './a'; eval('a');", &[]),
        (
            TS,
            "function f(name) { import(name); }",
            &["DynamicName name"],
        ),
        (
            JS,
            "function f(name) { require(name); }",
            &["DynamicName name"],
        ),
        (
            TS,
            "@log class A { @log() go() {} @log size = 1; constructor(@log a) {} }",
            &[
                "DynamicRegistration @log",
                "DynamicRegistration @log()",
                "DynamicRegistration @log",
            ],
        ),
        (
            JS,
            "class A { @log go() {} }",
            &["DynamicRegistration @log"],
        ),
        // Another file cannot tell that the class has what the namespace gives it.
        (
            TS,
            "export class Panel {} export namespace Panel { export function build() {} }",
            &["DynamicRegistration Panel"],
        ),
        (
            TS,
            "export class Panel {} export namespace Panel { export interface Edge {} }",
            &[],
        ),
        // Others may ask for a name that is made here.
        (JS, "exports[name] = 1;", &["DynamicName name"]),
        (
            JS,
            "Object.defineProperty(exports, name, { value: 1 });",
            &["DynamicName name"],
        ),
        (JS, "Object.assign(exports, table);", &["DynamicName table"]),
        // Whoever calls the function chose what runs.
        (TS, "function f(run) { run(); }", &["DynamicName run"]),
        (
            TS,
            "function f(run: () => void) { run(); }",
            &["DynamicName run"],
        ),
        (TS, "function f() { const run = () => 1; run(); }", &[]),
        (TS, "(function () {})();", &[]),
        // The tree is broken there, and the rest of it is told.
        (TS, "function a() { let x = ; } b();", &["GrammarError ="]),
    ];
    for (file, text, expected) in cases {
        let facts = facts_of(file, text.as_bytes());
        assert_eq!(gaps(&facts, text), expected, "{text}");
    }
}

#[test]
fn a_call_on_a_value_of_any_type_is_one_on_an_unknown_one() {
    let text = "function f(a: any, b: unknown, c) { a.go(); b.go(); c.go(); }";
    for mark in ["go", "go@2", "go@3"] {
        assert_eq!(leads_from(TS, text, mark), "?UnknownReceiver . go");
    }
}

/// The digests of a declaration: of what its users see, and of the rest.
fn digests(file: &str, text: &str, name: &str) -> (String, String) {
    let facts = facts_of(file, text.as_bytes());
    let Declaration {
        signature, body, ..
    } = declared(&facts, name);
    (signature.to_string(), body.to_string())
}

#[test]
fn a_digest_changes_with_what_its_part_says_and_with_nothing_else() {
    let base = "class Store { size = 1; open(a: string): void { go(a); } }";
    let object = "const table = { a: 1, go() { run(); }, ...rest };";
    let several = "function f(a: string): A; function f(a: any) { go(); }";
    let inner = "function f() { const table = { a: 1 }; }";
    let decorated = "@At('users') export class Users { @Get('/list') list() {} }";
    // Whether the signature and whether the body becomes another one.
    let rows = [
        (
            TS,
            base,
            "class Store {\n  size = 1 /* one */;\n  open(a: string,): void { go(a) }\n}",
            "Store::open",
            (false, false),
        ),
        (
            TS,
            base,
            "class Store { size = 1; open(a: string): void { go(1); } }",
            "Store::open",
            (false, true),
        ),
        (
            TS,
            base,
            "class Store { size = 1; open(a: number): void { go(a); } }",
            "Store::open",
            (true, false),
        ),
        (
            TS,
            base,
            "class Store { size = 1; shut(a: number): void { go(a); } }",
            "Store",
            (false, false),
        ),
        (
            TS,
            base,
            "class Store { size = 1; static { go(); } open(a: string): void {} }",
            "Store",
            (false, true),
        ),
        (
            TS,
            object,
            "const table = { a: 1, go() { run(); }, ...more };",
            "table",
            (false, true),
        ),
        (
            TS,
            object,
            "const table = { a: 1, go() { stop(); }, ...rest };",
            "table::go",
            (false, true),
        ),
        // An object that is no declaration is a part of the function.
        (
            TS,
            inner,
            "function f() { const table = { a: 2 }; }",
            "f",
            (false, true),
        ),
        (
            TS,
            several,
            "function f(a: number): A; function f(a: any) { go(); }",
            "f",
            (true, false),
        ),
        (
            TS,
            "const a = () => new A();",
            "const a = () => new B();",
            "a",
            (true, true),
        ),
        // Its type stands in no part of the text that only says what it is.
        (
            TS,
            "const a = new A();",
            "const a = new B();",
            "a",
            (true, true),
        ),
        (
            TS,
            "export default new A();",
            "export default new B();",
            "default",
            (true, true),
        ),
        (
            JS,
            "/** @returns {A} */ function f() {}",
            "/** @returns {B} */ function f() {}",
            "f",
            (true, false),
        ),
        // Whether the name goes on standing for it is said elsewhere in the file.
        (
            TS,
            "function f() {} function g() { h = 1; }",
            "function f() {} function g() { f = 1; }",
            "f",
            (true, false),
        ),
        // What ends a statement says nothing. What is one, or parts the head of a loop, does.
        (
            TS,
            "function f(a) { a(); a() }",
            "function f(a) { a()\n a(); }",
            "f",
            (false, false),
        ),
        (
            TS,
            "function f(a) { for (; a;); a(a); }",
            "function f(a) { for (; a;) a(a); }",
            "f",
            (false, true),
        ),
        (
            TS,
            "function f(a, b) { for (a; (b); a) { b(); } }",
            "function f(a, b) { for (a(b); a;) { b(); } }",
            "f",
            (false, true),
        ),
        (
            TS,
            "function f(a, b) { for (let c = a; (b); a) { b(); } }",
            "function f(a, b) { for (let c = a(b);; a) { b(); } }",
            "f",
            (false, true),
        ),
        // The end of a line ends a statement too, where what follows does not go on with it.
        (
            TS,
            "function f(a) { return\n a(); }",
            "function f(a) { return;\n a(); }",
            "f",
            (false, false),
        ),
        (
            TS,
            "function f(a, b) { a\n ++b; }",
            "function f(a, b) { a;\n ++b; }",
            "f",
            (false, false),
        ),
        (
            TS,
            "function f(a, z) { let x = a; [a] = z; }",
            "function f(a, z) { let x = a[a] = z; }",
            "f",
            (false, true),
        ),
        (
            TS,
            "function f(a, b) { a; (b)(); }",
            "function f(a, b) { a(b)(); }",
            "f",
            (false, true),
        ),
        (
            TS,
            "function f(a, b) { a; `b`; }",
            "function f(a, b) { a`b`; }",
            "f",
            (false, true),
        ),
        (
            TS,
            "function f(a, b) { a; +b; }",
            "function f(a, b) { a + b; }",
            "f",
            (false, true),
        ),
        // The same words, parted at another place.
        (
            TS,
            "function f(a, b) { a; ++b; }",
            "function f(a, b) { a++; b; }",
            "f",
            (false, true),
        ),
        (
            TS,
            "function f() { q: for (;;) { break; q; } }",
            "function f() { q: for (;;) { break q; } }",
            "f",
            (false, true),
        ),
        (
            TS,
            "function* f(a) { yield; a(); }",
            "function* f(a) { yield a(); }",
            "f",
            (false, true),
        ),
        (
            TS,
            "function f() { let a: { b; (): A }; }",
            "function f() { let a: { b(): A }; }",
            "f",
            (false, true),
        ),
        // What a type or a class says of its objects without a name for it.
        (
            TS,
            "interface On { (event: string): void }",
            "interface On { (event: number): void }",
            "On",
            (true, false),
        ),
        (
            TS,
            "interface On { new (event: string): Store }",
            "interface On { new (event: number): Store }",
            "On",
            (true, false),
        ),
        (
            TS,
            "interface On { [event: string]: number }",
            "interface On { [event: string]: Date }",
            "On",
            (true, false),
        ),
        (
            TS,
            "type On = { [Event in Events]: string };",
            "type On = { [Event in Events]: number };",
            "On",
            (true, false),
        ),
        (
            TS,
            "class On { [event: string]: number }",
            "class On { [event: string]: Date }",
            "On",
            (true, false),
        ),
        // Only the running program knows the name of this one.
        (
            TS,
            "class On { [event](a: string) {} }",
            "class On { [event](a: number) {} }",
            "On",
            (true, false),
        ),
        (
            TS,
            "class On { [event] = 1; }",
            "class On { [event] = 2; }",
            "On",
            (false, true),
        ),
        // A comment says nothing, wherever it stands.
        (
            TS,
            "interface On { (event: string): void }",
            "interface On { // one\n (event: /* two */ string): void /** three */ }",
            "On",
            (false, false),
        ),
        (
            TSX,
            "const on = () => <p><b /></p>;",
            "const on = () => <p>\n  {/* one */}\n  <b />\n</p>;",
            "on",
            (false, false),
        ),
        (
            TS,
            "function f(own: Store) {}",
            "function f(own: /* one */ Store) {}",
            "f",
            (false, false),
        ),
        // What a namespace holds is told by itself, and what it runs is its body.
        (
            TS,
            "namespace On { import At = Far.At; export const a = 1; }",
            "namespace On { export const a = 1; ; export let b = 2; namespace In {} }",
            "On",
            (false, false),
        ),
        (
            TS,
            "namespace On { export const a: number; }",
            "namespace On { export const a: number; declare const b: number; \
             declare function c(): void; export declare class D {} }",
            "On",
            (false, false),
        ),
        (
            TS,
            "namespace On { go(1); }",
            "namespace On { go(2); }",
            "On",
            (false, true),
        ),
        // A member with a name is told by itself.
        (
            TS,
            "interface On { size: number }",
            "interface On { size: string; open(): void }",
            "On",
            (false, false),
        ),
        // A decorator stands before what it says something of, and not in it.
        (
            TS,
            decorated,
            "@At('people') export class Users { @Get('/list') list() {} }",
            "Users",
            (true, false),
        ),
        (
            TS,
            decorated,
            "@At('users') export class Users { @Get('/all') list() {} }",
            "Users::list",
            (true, false),
        ),
        (
            TS,
            decorated,
            "@At('users') export class Users { @Get('/all') list() {} }",
            "Users",
            (false, false),
        ),
    ];
    hold(rows.map(|(file, before, after, name, expected)| {
        let (one, other) = (digests(file, before, name), digests(file, after, name));
        let changed = (one.0 != other.0, one.1 != other.1);
        (format!("{name} in {after}"), changed, expected)
    }));
}

/// A budget that is over before anything was read.
struct Over;

impl Budget for Over {
    fn stop(&self) -> Option<StopReason> {
        Some(StopReason::Time)
    }
}

#[test]
fn a_file_that_cannot_be_read_whole_states_nothing_but_that() {
    let slow = "function a() { b(); }\n".repeat(5000);
    for (what, facts) in [
        ("binary", facts_of(TS, b"const a = 1;\0")),
        ("slow", facts_within(TS, slow.as_bytes(), &Over)),
    ] {
        let reasons: Vec<_> = facts.gaps.iter().map(|gap| gap.reason).collect();
        assert_eq!(reasons, [GapReason::GrammarError], "{what}");
        assert!(facts.declarations.is_empty(), "{what}");
    }
}

#[test]
fn no_text_is_nested_too_deep_or_chained_too_long() {
    let depth = 10_000;
    // What stands behind the deep part is read as if it were not there.
    for (file, start, open, inner, close, end) in [
        (TS, "", "{ ", "go();", " }", ""),
        (TS, "go", "(go", "()", ")", ";"),
        (TS, "const a = ", "[", "go()", "]", ";"),
        (TS, "const a = ", "{ a: ", "go()", " }", ";"),
        (TS, "", "function f() { ", "go();", " }", ""),
        (TS, "const a = ", "() => ", "go()", "", ";"),
        (TS, "", "if (a) { ", "go();", " }", ""),
        (TS, "let a; ", "while (a) { a = 1; ", "go();", " }", ""),
        (TS, "", "namespace m { ", "go();", " }", ""),
        (TS, "const a = b", ".with(1)", "", "", "; go();"),
        (TS, "const a = b", " && b", "", "", "; go();"),
        (TS, "const a = b", " as A", "", "", "; go();"),
        (TS, "type A = ", "A<", "B", ">", "; go();"),
        (TS, "type A = ", "A | ", "B", "", "; go();"),
        (TS, "const ", "{ a: ", "b", " }", " = go();"),
        (TS, "", "class A { a = ", "go()", " }", ""),
        (TSX, "const a = ", "<A>", "{go()}", "</A>", ";"),
        (JS, "/** @type {", "Array<", "B", ">", "} */ let a; go();"),
        (
            JS,
            "",
            "/** @param {A} a */ function f(a) { ",
            "go();",
            " }",
            "",
        ),
    ] {
        let text = format!(
            "{start}{}{inner}{}{end}\nfunction last() {{}} last();",
            open.repeat(depth),
            close.repeat(depth)
        );
        let facts = facts_of(file, text.as_bytes());
        let last = facts.references.last().map(|one| one.name.as_str());
        assert_eq!(last, Some("last"), "{start}{open}");
        assert!(
            facts.references.iter().any(|one| one.name == "go"),
            "{start}{open}"
        );
    }
}

#[test]
fn a_module_that_no_fact_can_hold_is_nowhere() {
    let text = format!("import {{ a }} from './{}';", "b/".repeat(200));
    assert_eq!(leads_from(TS, &text, "a"), "nowhere (a)");
}
