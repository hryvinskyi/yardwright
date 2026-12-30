# Find callers and review a change locally

From a Git checkout, ask about a symbol or compare the current files with a commit.

```sh
yw code census
yw explore 'Transport::send'
yw explore 'Which tests use Transport::send?' --depth 2
yw impact --base HEAD
```

The first query builds a private SQLite index. Later queries refresh it automatically. No sign-in, service, model,
language server or project build is needed. The indexer reads Git objects directly for a commit and leaves the
current branch alone.

## Pick the code to inspect

| Command | Input |
|---|---|
| `yw explore send` | Files on disk, including untracked files that Git has not ignored |
| `yw explore send --staged` | Files in the Git index |
| `yw explore send --rev v1.2.0` | A specific local commit or tag |
| `yw explore 'src/lib.rs:32:9'` | A declaration or reference under that position |
| `yw impact --staged` | Changes staged for the next commit, compared to HEAD |
| `yw impact --base main --rev feature` | The two commits at the tips of those branches |

Paths start at the Git root. Lines and columns start at 1. A column counts UTF-8 bytes from the beginning of the line.
The JSON `start` and `end` fields count bytes from the beginning of the file, starting at 0 and excluding the end.
The `extent` of a definition includes its body, and `site` is its name. The key of a node stays the same in every answer
while its file does not change.

When a name matches several definitions, use a position to choose one. Add `()` to select a callable, for example
`yw explore 'Catalog::items()'` where the class also has an `items` property. Questions work by looking up names
in the text. Include the spelling in the source. A trailing asterisk selects a prefix, as in
`yw explore 'Transport::se*'`. Quote the pattern to keep the shell from expanding it.

Several names in one question, as in `yw explore 'Queue::run' 'Transport::send'`, are answered together with the ways
between them.

## Read the answer

`yw explore` prints these parts, each only when there is something in it:

| Part | What it holds |
|---|---|
| Found | The definitions that the question names |
| Proven uses | Who uses them and what they use, where every step is stated by the code or by a build |
| Possible uses | Uses that fit and are not proven, each with the reason |
| Ways between them | The shortest way of uses from one name of the question to another |
| What may run in its place | The implementations of a contract, and what chooses among them |
| What may run in its place, for tests only | Implementations that only tests have |
| Tests | Tests from which calls lead to the definition, or which a report saw run it |
| Code | The first lines of the definitions |
| Not known | What the graph could not settle, with the place |

What chooses an implementation is the type of a value. The answer names up to three callers and where each takes that
value from: a field, a variable or parameter, or the result of a call, with its place. When the code does not tell,
the answer says that the graph does not name the value.

The graph does not follow what a caller passes on. So for a variable or a parameter the answer adds up to four fields
and constants that keep values of the type, and how many more there are. It says that it does not know which of them
reaches the caller.

`yw impact` prints what changed, the uses that lead nowhere now, who else depends on the change, and the same parts
for implementations, tests and code. Besides definitions, these can be changed:

| Told as | What it means | Who depends on it |
|---|---|---|
| `dependency changed` | A package was added or removed, or its version changed. The versions are the locked ones. They are the required ones when none is locked, or when the lock file holds the same version before and after | The imports that lead to the package, in the files of the package whose manifest needs it |
| `configuration changed` | A manifest says something else that is not about a dependency | The files in which a name leads to another module by the new manifest, and those with code under a feature of `Cargo.toml` that switches on something else |
| `configuration changed`, with an operation or a version behind the path | A [document of an interface](#documents-of-interfaces) describes the operation for the first time, no longer or otherwise, or it has another version | The documents of other repositories that describe the same operation. These commands read one checkout, so they name none |
| `evidence changed` | The file is the same in both states, and the builds of the two say something else of it | Nobody: the code is the same |

A use of a package by its full path, without an import, is not listed.

An empty answer has two forms. "There is no such definition" means that everything was looked at. "No such definition
was found, and not everything is known" means that a part named under "Not known" may hide one. Neither is a failure:
the exit status is 0.

A test in the answer is a candidate for review. Unless a report of coverage saw it run, nothing shows that it covers
the change. The graph never changes a work item, claim or required check.

### Documents of interfaces

yw reads documents that describe an HTTP interface or events:

| Format | Names of the files | What is read |
|---|---|---|
| OpenAPI 3 | `openapi.json`, `openapi.yaml`, `openapi.yml`, or a name of its own before that, as in `shop.openapi.yaml` | The operations under `paths`, each by its method and route |
| AsyncAPI 2 and 3 | `asyncapi.json`, `asyncapi.yaml`, `asyncapi.yml`, or a name of its own before that | The events that the application sends or receives, each by its channel and the name of its message |

`yw impact` names each operation that changed, with the version from `info.version`:

```text
Changed
  configuration changed  openapi.yaml  (DELETE /widgets/{id} removed, version 1.4.0)
  configuration changed  openapi.yaml  (GET /widgets/{id} changed, version 1.4.0 -> 2.0.0)
```

An operation counts as changed when its text changed, a part of the document that it refers to, or what the document
states for all operations, such as `security`. Moving it or putting its keys in another order is no change. When you
rename a parameter of its route, yw tells the operation as changed, and not as removed and added.

**Which code serves an operation.** An OpenAPI document does not say whether the repository serves an operation or
calls it. yw takes the repository for the one that serves it when exactly one public definition outside of tests has the
name in `operationId`. When several have it, or the only one is not public, `yw explore` of such a definition says under
"Not known":

```text
the name leads to nothing that was found (GET /widgets/{id}: which code serves it is not known)  openapi.yaml:5:5
```

An AsyncAPI document says itself whether an event is sent or received. In version 2, `subscribe` stands for the events
that the application sends and `publish` for those it receives.

**How sure it is.** A document says what should be there, not what the code calls. So a link that rests on one is always
possible and never proven. Two documents describe the same request when the method and the route are the same. The names
of the parameters do not count, and an equal `operationId` alone links nothing.

**What is not read.** `yw code census` lists each of these under "Not known", with its place:

- a `$ref` to another file or address: yw opens neither;
- what a YAML table takes over with `<<`;
- a document over 16 MiB, one nested more than 128 levels deep, and what is behind the first 5,000 operations of one
  document;
- a document that is broken, or of another version of its format, such as Swagger 2;
- a document that is a symbolic link.

When one of these may hide an operation, such as a broken document or a path that is a `$ref` to another file, `yw code
census` also says that the document may describe more operations than were read. yw calls an operation removed, and its
users broken, only when it read the whole document after the change, or when the document is gone. It calls an operation
added only when it read the whole document before the change. Otherwise it says what it cannot tell:

```text
Changed
  configuration changed  openapi.yaml  (GET /widgets/{id}: it is not known whether the document still describes it)
```

Webhooks, callbacks, replies and channels without an operation are not read, and nothing is said of them.

A change inside a JSON document that yw could not read whole, neither before nor after it, is not told either, unless it
concerns an operation that yw knows.

### Get more or less

| Option | Effect |
|---|---|
| `--depth <0-8>` | How many steps away from the start are shown. The default is 2 |
| `--limit <1-200>` | How many definitions one part of the answer holds. The default is 40 |
| `--time <1-600>` | How many seconds the question is worked on. The default is 3. Reading changed files is not counted |
| `--continue <text>` | Go on where the answer ended. Repeat the question and its other options with the text that the answer gave |
| `--no-text` | Leave out the code |

The answer says which limit ended it. A continuation holds for the same question over the same files. After a change
of either, yw refuses it: ask the question again.

The code of up to eight definitions is shown, 12 lines and 2,000 bytes of each at most. It comes from the checkout, or
from Git for a commit or the staging area. When the file is no longer the one that was read, the answer has no text.

With `--rev` or `--staged`, the answer compares each shown definition with the working tree. When the working tree has
another text, both are shown. When the file or the definition is not there, or could not be compared, the answer says
so. It does not look for a definition that moved to another file. Nothing is said when both texts are the same.

### Find a type

```sh
yw code type src/lib.rs:32:9
```

This prints the types that the value at that place may have, each with its declaration, and the steps that say so. It
takes `--rev`, `--staged` and `--time`.

### Read the answer in a program

```sh
yw --json explore 'Transport::send' --depth 1 --limit 20
yw --json impact --base main
```

- `found` is `yes`, `no`, `ambiguous` or `incomplete`.
- `result.links[]` joins `from` and `to`, which are keys of `result.nodes[]`. The place in `at` and `path` belongs to
  `from`. `distance` counts steps from the start. `confidence` is `proven`, `observed` or `possible`, and `evidence`
  holds the steps.
- `result.implementations[]` has `chosen_by`, and `result.fragments[]` the code. A fragment has `local` when the
  working tree differs: its `state` is `changed`, `definition_missing`, `file_missing` or `not_compared`.
- In an impact answer, `result.changes[]` holds what changed, and `result.consumers[]` the uses. `side` says whether a
  use is of the state before or after the change, and `broken` that it leads nowhere now.
- `gaps[]` holds what is not known, `stopped` the limit that ended the answer, and `more` the text for `--continue`.

In the text form, control characters and characters that change the direction of text are written out, such as
`⟨U+202E⟩`. In JSON they are escaped, and a program reads the text as it is in the file.

## Check code cited by a note

Use the commit you reviewed as the base. Put the references in a JSON file such as `citations.json`. Give several
entries the same `id` when one paragraph relies on several declarations. An Obsidian block address works as an ID.

```json
[
  {"id":"Delivery.md#^timing","path":"src/mail.rs","symbol":"Mail::send","part":"signature"},
  {"id":"Delivery.md#^timing","path":"src/queue.rs","symbol":"enqueue","part":"definition"}
]
```

```sh
yw code check-anchors citations.json --base v1.2.0
yw --json code check-anchors citations.json --base v1.2.0 --rev HEAD
```

The default comparison uses files on disk. Use `--staged` to inspect the Git index. The command reads the
selected source files without building a database or writing to the notes. It accepts up to 4,096 entries in
a 2 MiB file. Use an exact path from the Git root and a function name or a qualified method name.

- `signature` checks the declaration up to the body. `definition` includes the implementation and requires a body.
- A unique match on both sides gives `unchanged` or `changed`. The report includes both source locations and
  fingerprints. References to a different method in the same file are checked independently.
- `missing` means a declaration present at the base is absent from the selected input. Check the path and the
  Git view before deciding whether the declaration was removed.
- `uncertain` means the base could not be established or the comparison lacks evidence. Examples include
  ambiguous names, unsupported languages, incomplete parses and an abstract method without an implementation.

The command reports each entry in input order. For automation, read `all_unchanged` in the JSON report.
A successful exit means the comparison ran. Review each paragraph with a changed, missing or uncertain entry.
Rust and PHP comparisons ignore ordinary spacing between tokens and preserve literal contents. Other supported
languages compare the selected bytes. This check covers the local declaration. Imports, dispatch, dependencies
and configuration can change behavior while the declaration stays the same.

## Keep the index small

```sh
yw code census --rev HEAD
yw code sync
yw code status
yw code index
yw code prune --rev HEAD
```

- `census` lists the languages, the packages with their manifests, the adapters with their versions and what they can
  state, the files left out by reason, and how much will be known of each language. It writes nothing.
- `sync` reuses unchanged per-file facts. A reference records a symbolic target once. Queries resolve it against
  the chosen set of files, so adding a second definition can make an old call ambiguous without reparsing its file.
  With `--require <language>=<level>`, such as `--require rust=semantic`, it names each file of the language that is
  covered below the level, and the exit status is 1. The levels are `syntax`, `declared` and `semantic`. Repeat the
  option for more languages.
- `status` names the requested commit and the indexed one and says whether the graph is current. It shows the coverage
  of each language, the builds and the reports of coverage that were imported, the files that a build no longer covers,
  and why files were last read anew. It counts the places that a file does not tell by itself, by
  reason. Where a name leads in other files is settled only when a question asks for it, so `status` does not count
  those.
- `index` forces a fresh parse. A rebuild invalidates imported bindings that use the rebuilt files. Reimport
  them after rebuilding. A failed parse pass or interrupted transaction leaves the previous complete view available.
- `prune` refreshes the selected view and compacts SQLite, discarding other cached views and their imported
  semantics. Without `--rev` or `--staged` it keeps the working files. The repository and build artifacts stay intact.

The cache lives under the client's state directory, in `code/<worktree-key>`. Set `YW_STATE_DIR` to choose a
different private location. One worktree can retain its working view, its staged view, a selected revision and
an impact base. Equal file contents at the same path share the parsed facts across those views. SQLite reuses
freed pages. Allow extra temporary disk space during a rebuild or compaction.

The built-in parsers cover Rust, PHP, Python, TypeScript, TSX, JavaScript and JSX. Hidden paths, symbolic links,
dependency and build directories listed by `census` and source files over 2 MiB are skipped or marked incomplete.
A file with invalid UTF-8, binary content, a syntax error or more than 60,000 facts is marked incomplete.
The cache contains identifiers, paths, coordinates, fingerprints and relationships. Treat it as private even
though it does not store full source files. Keep sensitive source outside any checkout you expose to a client.

Files whose names keys and passwords are kept under, such as `.env`, `*.pem` and `credentials.yml`, are never read.
Of a text file that no adapter reads, such as a YAML or a shell file, only the words are kept. An answer names such a
file when it holds the name that was asked for. Of a [document of an interface](#documents-of-interfaces) in YAML the
operations are read too, and the answer says that only these are.

## Add semantic bindings for a commit

A trusted build can supply an `index.scip` and a JSON manifest captured from the same inputs. Run the import
locally with a full commit ID in the manifest. Each document path must be relative to the repository root.
The project URI must match the one recorded by the indexer.

```json
{
  "revision": "<full Git commit ID>",
  "repository": "example.com/acme/widgets",
  "project_root": "file:///build/example",
  "indexer": "example-indexer",
  "version": "1.0.0",
  "build": "linux-debug",
  "configuration": "--features fast",
  "sha256": "<lowercase SHA-256 of index.scip>",
  "inputs": {
    "Cargo.lock": "<lowercase SHA-256 of the Git blob contents>"
  },
  "files": {
    "src/lib.rs": "<lowercase SHA-256 of the Git blob contents>"
  }
}
```

Three fields are optional:

- `repository` is the host and the path of the repository. It is compared with the remotes of the checkout, when there
  are any.
- `configuration` is what the build was told apart from its sources. It becomes a part of the build's name, so two
  configurations of one build stand beside each other.
- `inputs` names manifests and lock files that the build read. Each must have the same contents at the commit, and be
  a file that the graph reads.

```sh
yw code import-scip index.scip --manifest build.json
yw explore 'Transport::send' --rev HEAD
```

The importer checks the manifest, tool metadata, source bytes, artifact digest and ranges. It reads one
document at a time with a 16 MiB limit per message and accepts explicit UTF-8, UTF-16 and UTF-32 position
encodings. An index that does not say its encoding is accepted while every line it names up to the column is plain
ASCII. It links exact ranges already recognized by the syntax parser. Unmatched occurrences cannot create
new declarations. The binding count shows how many references matched. A rejected import says why, rolls back and
leaves the earlier bindings. Successful imports replace the same build name and coexist with other builds for the
selected commit. When the new index lacks files that the one before it covered, the import and `yw code status` name
them. Conflicting targets remain ambiguous. Switching the selected revision drops its previous imports.

### Bindings and local changes

Working and staged views use the bindings of the commit at `HEAD`, once that commit was indexed and a build was
imported for it. They count between files that are the same as in that commit. A use in a changed file, or of a
definition in one, is read from the code alone.

Such a binding stays proven until something else changed that its place can depend on: another file of its package or
of a package that this one needs, or a manifest. Then the old target is shown under "Possible uses", and "Not known"
names the commit that the build saw. These changes leave the binding proven:

- a change inside the body of a function whose result type the code states;
- a change in a package that the caller's package does not depend on.

Code that Git tracks in a directory that `census` leaves out, such as a vendored package, is not compared. After a
change there by hand, a binding can still be shown as proven.

## Show which tests ran a definition

A build can also supply an LCOV report of its tests, with a manifest:

```json
{
  "revision": "<full Git commit ID>",
  "build": "linux-debug",
  "tool": "example-coverage",
  "version": "1.0.0",
  "sha256": "<lowercase SHA-256 of lcov.info>",
  "project_root": "/build/example",
  "result": "passed",
  "tests": {
    "sends_once": "passed"
  },
  "files": {
    "src/lib.rs": "<lowercase SHA-256 of the Git blob contents>"
  }
}
```

```sh
yw code import-coverage lcov.info --manifest coverage.json
yw explore 'Transport::send' --rev HEAD
```

- `project_root`, `result`, `tests` and `files` are optional. `project_root` is needed when the report names whole
  paths of another machine.
- The name of a test is the `TN` line of the report. A report without test names says only that a definition ran.
- `tests` says how each test ended, and `result` how the whole run ended: `passed` or `failed`. A test that `tests`
  does not name has passed when the whole run passed. When the run failed, its result is unknown.

Under "Tests", `sends_once  ran send: passed` comes from a report. A test that is there only because calls lead from it
to the definition says that nothing shows that it ran it. A line that two functions share counts for neither, unless
the report counts the functions themselves. For a working or staged view, a report counts for each file that is the
same as in the commit at `HEAD`.

## Give a trusted agent local access

Start `yw code mcp` with the checkout as its working directory and connect over standard input and output.
This separate server exposes only `yw_explore` with a `query` string and `yw_impact` with no arguments.
They inspect working files, including uncommitted changes. Impact compares them to HEAD. Before each request the
tools bring the private cache up to date. They return the same JSON as `yw --json explore` and `yw --json impact`, in
smaller parts. They take no `--continue` text: use the command line for a longer answer. They cannot select another repository, run a build or change source.
Keep the process scoped to one trusted session. Stop it before handing the worktree to another person.
The usual coordination server started by `yw mcp` keeps its existing tool set.
