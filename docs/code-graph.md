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
The `span` of a definition includes its body. A node ID identifies a declaration inside one answer. Use the revision,
snapshot, file and range to identify the code again.

When a name matches several definitions, use a position to choose one. Add `()` to select a callable, for example
`yw explore 'Catalog::items()'` where the class also has an `items` property. Questions work by looking up names
in the text. Include the spelling in the source. A trailing asterisk selects a prefix, as in
`yw explore 'Transport::se*'`. Quote the pattern to keep the shell from expanding it.

## Read the evidence

`yw explore` walks back from declarations to their possible consumers and shows the immediate outgoing references
of each root. `yw impact` compares declarations by file, owner, kind, name and occurrence order. It follows
consumers of removed symbols in the old view and consumers of new symbols in the new view. Renames appear as
removal and addition. A file with edits outside declarations may appear as `<file>`. A changed body can be a
formatting change. An edit that only changes dependency resolution can affect an unchanged consumer.

Use `--depth 0` for just the matching declarations. Traversals default to two hops and 40 edges. `--depth` accepts
0 through 8 and `--limit` accepts 1 through 200. The limit applies separately to roots and edges in each view.
The walk checks a three-second budget between steps. `truncated` signals a cut within the requested walk.
An empty result can mean a missing declaration, unsupported code or an unresolved reference.

```sh
yw --json explore 'Transport::send' --depth 1 --limit 20
yw --json impact --base main
```

In JSON, follow `edges[].from` and `edges[].to` into `nodes`. The position on an edge belongs to its source.
`distance` counts hops from a root. `before` and `after` in an impact report have independent node maps.

| Evidence | Meaning |
|---|---|
| `syntax` | A spelling and a compatible syntactic role |
| `receiver_hint` | A possible target based on a type, receiver or declared implementation |
| `unknown_receiver` | A member spelling with an unknown receiver type |
| `ambiguous` | Several declarations or builds could supply the target |
| `scip` | A matched occurrence and declaration from an imported build |

A syntactic call is a `may_call`. A unique semantic binding at a call site gives `calls`. A function passed as a
value is a reference. A spelling alone matches declarations in the same language. A verified SCIP binding can
connect languages, for example a JavaScript caller and a TypeScript function. Dispatch at runtime, macros,
package versions, conditional compilation and framework wiring can change the result. Test paths and attributes
mark candidates for review. They do not prove that a test ran or covered that change. The graph never changes
a work item, claim or required check.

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

- `census` lists the root, languages, exclusions and file counts before any database is created.
- `sync` reuses unchanged per-file facts. A reference records a symbolic target once. Queries resolve it against
  the chosen set of files, so adding a second definition can make an old call ambiguous without reparsing its file.
- `status` compares the requested view to the last complete view and shows the cache path, allocated size, counts
  and a sample of incomplete files. `--json` includes the exact snapshot identifiers.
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

## Add semantic bindings for a commit

A trusted build can supply an `index.scip` and a JSON manifest captured from the same inputs. Run the import
locally with a full commit ID in the manifest. Each document path must be relative to the repository root.
The project URI must match the one recorded by the indexer. Use a distinct build name per configuration.

```json
{
  "revision": "<full Git commit ID>",
  "project_root": "file:///build/example",
  "indexer": "example-indexer",
  "version": "1.0.0",
  "build": "linux-debug",
  "sha256": "<lowercase SHA-256 of index.scip>",
  "files": {
    "src/lib.rs": "<lowercase SHA-256 of the Git blob contents>"
  }
}
```

```sh
yw code import-scip index.scip --manifest build.json
yw explore 'Transport::send' --rev HEAD
```

The importer checks the manifest, tool metadata, source bytes, artifact digest and ranges. It reads one
document at a time with a 16 MiB limit per message and accepts explicit UTF-8, UTF-16 and UTF-32 position
encodings. It links exact ranges already recognized by the syntax parser. Unmatched occurrences cannot create
new declarations. The binding count shows how many references matched. A rejected import rolls back. Successful
imports replace the same build name and coexist with other builds for the selected commit. Conflicting targets
remain ambiguous. Switching the selected revision drops its previous imports. Working and staged views use
syntax alone.

## Give a trusted agent local access

Start `yw code mcp` with the checkout as its working directory and connect over standard input and output.
This separate server exposes only `yw_explore` with a `query` string and `yw_impact` with no arguments.
They inspect working files, including uncommitted changes. Impact compares them to HEAD. The tools refresh
the private cache and return bounded JSON. They cannot select another repository, run a build or change source.
Keep the process scoped to one trusted session. Stop it before handing the worktree to another person.
The usual coordination server started by `yw mcp` keeps its existing tool set.
