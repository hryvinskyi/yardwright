# Find callers and review a change

From a Git checkout, ask about a symbol or compare the current files with a commit.

```sh
yw code census
yw explore 'Transport::send'
yw explore 'Which tests use Transport::send?' --depth 2
yw impact --base HEAD
```

Put a name from your code in the place of `Transport::send`. The first `yw explore` answers like this, here shortened:

```text
Found
  Transport::send  src/lib.rs:2:8

Proven uses
  [test] sends_once  calls  Queue::run  tests/queue.rs:6:22  (2 steps away)

Possible uses
  Queue::run  may call  Transport::send  src/lib.rs:27:24
      because its type is only assumed at src/lib.rs:22:28
```

The first query builds a private SQLite index. Later queries refresh it automatically. No sign-in, service, model,
language server or project build is needed. yw asks a program of your own only when you [allowed
it](#ask-programs-of-your-own) on this machine. The indexer reads Git objects directly for a commit and leaves the
current branch alone.

A team can also [share the graph of a commit](#share-the-graph-with-your-team) through its yw server. Then a machine
reads only the files that differ from it, published code can be asked about without a checkout, and the
[board](#see-it-on-the-board) shows what the branch of an item affects. Agents ask the same questions with
[tools of their own](#let-an-agent-ask).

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
`yw explore 'Catalog::items()'` where the class also has an `items` property. A trailing asterisk selects a prefix, as
in `yw explore 'Transport::se*'`. Quote the pattern to keep the shell from expanding it.

The name of a package, `crate` in Rust and the name of the repository may stand in front: `acme_kit::Wire` finds what
stands at the root of the package. When the definition stands deeper, as when the root passes it on, the answer tells
it and says that nothing of that name stands directly there. A PHP namespace has only what is declared in it.

When the outer part of a name fits nothing, as `billing` in `billing::Queue::run`, the answer tells the definition and
says which part did not fit. Asked for a place, it also says what is not known of the name there.

Several names in one question, as in `yw explore 'Queue::run' 'Transport::send'`, are answered together with the ways
between them.

A question can also be a sentence, as in `yw explore 'where is a refund rounded'`:

- **What asks for a name.** A single word, a name in backticks, one with `()` behind it, and one that looks like code,
  such as `Transport::send`, `taxRate` or `tax_rate`, ask for the definitions of exactly that name. Spell it as the
  source does. Plain words beside such a name are not looked up: put them in backticks too.
- **Several plain words** are names only when each word that names something names one definition, as in
  `yw explore 'from fetch to count'`. Otherwise the answer lists up to ten definitions with some of the words in their
  names or in the names of what holds them, the best match first, and tests last. A word that few definitions hold
  counts for more. None of several is told as proven or with its uses: ask for one of them by its place. Up to 4,000
  matches are looked at, and when that leaves too few outside of tests, the answer says so.
- **Words that only hold an English sentence together**, such as `where`, `is`, `from` and `the`, are left out. To ask
  for a definition with such a name, write the word alone, in backticks or with `()`.
- **Endings.** `refunds` and `refunding` find `refundTotal` too. A word of fewer than four letters is found only whole.
- **No definition fits.** The answer then names the files that hold one of the first 16 words where nothing explains it,
  and says how many words were not looked for. In a published graph it also says of how many files the words are not
  known.

One question takes up to 16 names. Plain words that name definitions count too, and with more the question is refused.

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
| Tests | Tests from which calls lead to the definition, or which a report saw run it. A test that only mentions it is among the uses |
| Said by programs outside, and not checked | With `--verify`, what [programs that you allowed](#ask-programs-of-your-own) say beside the graph |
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
| `configuration changed` | A manifest says something else that is not about a dependency | The files in which a name leads to another module by the new manifest, in the package itself and in those of the repository that are built from it, and those with code under a feature of `Cargo.toml` that switches on something else |
| `configuration changed`, with an operation or a version behind the path | A [document of an interface](#documents-of-interfaces) describes the operation for the first time, no longer or otherwise, or it has another version | The documents of other repositories that describe the same operation. These commands read one checkout, so they name none |
| `evidence changed` | The file is the same in both states, and the builds of the two say something else of it | Nobody: the code is the same |

A use of a package by its full path, without an import, is not listed. A package that several tables of a manifest need
is told once for each import, with all of its requirements and locked versions.

- **`signature changed`** is also told of a definition that more or less of the code may name than before, such as one
  that its file does not export any more.
- **A definition counts as changed though its text did not** when an import or a module gives a name in it another
  meaning. For a type that it states this is `signature changed`, for a name inside it `body changed`. The answer names
  the first such name: "Order leads elsewhere now". A name that is imported by another way and still means the same
  definition does not count. For a package that is not in the repository, and for the standard library of Rust, that is
  the same name in the same module. A name of the standard library that a module of the repository passes on is not
  recognized: it counts when a file imports it from that module instead. A name that stands for a whole module counts
  when it leads to another module. A module whose file was renamed is the same one when the import follows it. In a file
  that moved, a name counts when what it led to stayed behind and the name does not lead there any more. Of a file
  that yw leaves out, such as `data.json`, it is not known where it stands, so that its name does not count then.
- **When the header of an `impl` block changed**, or its type or trait leads elsewhere, those who use its members depend
  on the block.
- **A use leads nowhere** only when nothing that was not read or is not known could still hold its target. Otherwise the
  use is listed without that, and "Not known" names the reason with its place. These count:
  - a file that is new or has another text and was not read whole, wherever it stands, when it may hold code of the
    language. A text file that nothing reads counts when it has the name of the target in it. Files of formats without
    code, such as `.md`, `.json`, `.yaml` and `.sql`, do not count;
  - a directory that yw may not open;
  - a macro that is called outside of functions, when the file with the call or the one that declares the macro is new
    or has another text. The macro has to be given the name of the target or of its type, also under another name that
    an import or a type alias gives the type;
  - for a method of a Rust type, an attribute or a `derive` that neither the type nor the block had before. One of the
    standard library, such as `derive(Clone)`, counts only for the methods of its own trait. An attribute that stood
    there before does not count, also when its arguments or the code of its macro changed;
  - for a member of a class in Python, TypeScript or JavaScript, a new or changed file that names the class and may give
    it the member from outside, as in `Queue.run = other`. A decorator of the class does not count;
  - a file that nothing reads and that did not change, only when the name leads to its place and it may hold code;
  - a manifest or a `tsconfig.json` that gives a name its meaning.

  Two published graphs do not tell whether a file that neither of them read is the same. Such a file counts there.
- **A removal** from a file or a manifest that was not read whole says that it is not certain. When only one of the two
  states of a file could be read, the file is named under "Not known", and nothing in it is told as removed or added.
  This holds for a renamed file too, when Git reports the rename.

An empty answer has two forms. "There is no such definition" means that everything was looked at. "No such definition
was found, and not everything is known" means that a part named under "Not known" may hide one, or that the time ended
first. For changes the two are "Nothing changed that the graph knows of" and "No change was found, and not everything is
known". None of these is a failure: the exit status is 0.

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

An operation counts as changed when one of these changed: its text, a part of the document that it refers to, a security
scheme that it names, or what the document states for all operations, such as `servers`. The `security` of the document
counts only for operations that state none of their own. Moving an operation or putting its keys in another order is no
change. When you rename a parameter of its route, yw tells the operation as changed, and not as removed and added.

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

### Why a use is only possible

A use is proven when the code leaves nothing else that could run there. In these cases it is told as possible:

| Language | What the code does |
|---|---|
| Rust | A type and a trait of it both have a method of the name, and it is called on a value. Both are told. `<Type as Trait>::method` means the one of the trait |
| Rust | `lib.rs` and `main.rs` stand in one directory, and a file is declared with `mod` by both or by neither. A name of the crate root may then be of either. A file that only one of them declares belongs to that one. The same holds when `Cargo.toml` gives the library a file of another name |
| Rust | Several programs declare one file with `mod`, as tests do with `tests/common/mod.rs`. `crate::` and `super::` in it may mean each of them |
| Rust | A file in `tests`, `examples` or `benches` below `src`, or a `build.rs` there, may be a program or a module. yw looks for its modules at both places, and tells both when both hold a file |
| Rust | A block for every type (`impl<T> Trait for T`) has a method of the name, and the type has one itself, called on a value, or by another trait. Both are told where the package of the call is that of the trait or depends on it, directly or through other packages. yw does not look at whether a `use` in the file brings the trait in, nor at whether the type fits the bounds of the block |
| Rust | The only member of the name is private, and the code may not name it there |
| PHP | The nearest member of the name is private or protected, and the code may not name it there. What a class further up has is not told |
| PHP | `static::` names a private member, and a class below has one of the same name. Both are told |
| Python | A value of a tuple is taken after a star, or with a number that is not written out. It may be any of the values. Otherwise a part of a tuple has the type of its place. A tuple type with a star in it, as `tuple[A, *tuple[B, ...]]`, tells no place apart |
| Python | A name is given by `from x import *` under a condition, or only under a condition after such an import. Without a condition, a later `from x import *` replaces a name that the module had before, but not one that a function gives it. A package may also have a file with the name that it takes in so, as `pkg/run.py` beside `from .core import *`. Then the name may be either of the two, unless it comes out of that very file. For a package inside the package, as `pkg/run/`, a file in that directory counts as well. When the module behind the star has the name only under a condition, what the file had before stays possible too. Where the module also gives the name another value, the name stays possible |
| Python | A name is imported and then given another value, by an assignment, a loop, `del`, or a function with `global`, which may also import or declare it. `None` under a condition, as after `except ImportError`, does not count |
| Python | A method checks an attribute of its object, as in `if isinstance(self.store, Shelf)`. From there on the attribute may be a `Shelf`, or whatever its class gives it, and so may what the method assigns to it after a check. When the method makes a value out of an attribute that it checked, as in `self.store = self.store.next()` or `self.db = self.up.make()`, that value is told from what the class gives the attribute and what was checked, and not from what the method assigned to it before. When the class itself says that it is a `Shelf` and nothing else, the use stays proven. `if self.store` and `if self.store is not None` change nothing. A local variable keeps what the check says |
| Python | A module defines or imports a name only under a condition, in a loop, in `try`, `except` or `with`, or in `match`, and another file uses it. In the same file a use under the same condition stays proven, and so does the use of a name that is imported this way, as under `if TYPE_CHECKING` |
| Python | A variable or an attribute that holds a class is used as a type or as the base of a class, as in `Late = Store` and `class Special(Late)`. What such a class has may run in place of what the base has, and is told there as possible. Another name that is stated as a type, as in `Late: TypeAlias = Store`, is the class itself, and the use stays proven |
| Python, TypeScript, JavaScript, PHP | A class has a base that yw could not follow for certain, and a member is found behind that base. This also holds when the base is one of several classes, as after `try` and `except ImportError`, and one of them has no such member |
| TypeScript, JavaScript | A member of an object is written before something that is spread in the object, which may replace it. This also holds for a whole module that is spread |
| TypeScript, JavaScript | A value is taken by its place from a list that is written out, as in `const [a, b] = [...given, new Store()]`, and an empty place or a list that is spread stands before it. It may be any of the values |
| JavaScript | A file passes a default on with `Object.assign(exports, require(…))` or `...require(…)` |
| JavaScript | A file passes on a module that it takes in with `require`, as in `module.exports = { make: require('./make') }`. The name may stand for the default of that module or for all of its names |
| TypeScript, JavaScript | A namespace with the name of a class or an enum adds values to it, and another file uses one of them. "Not known" then says that it may be registered or replaced at run time. A type of such a namespace is found |

**Names of packages.** A name inside an npm package leads only to what its `exports` offers. Without `exports` it is the
path of a file. The aliases of a `tsconfig.json` hold only for the files of its own package. Of several entries or
aliases, only the one that says the most of a name counts, also when nothing stands where it points. Names of a pattern
that takes a name apart, such as `./*-icon`, lead nowhere, and "Not known" says so. An entry with an ending, such as
`./icons/*.js`, speaks only of names that are written with it. yw knows the names of modules without their endings. When
a manifest leads one name to different places, depending on the ending that it is written with, the name leads nowhere.
So it is too when one of the entries for just that name points to nothing, or when an entry for one name, such as
`./home`, stands beside a pattern, such as `./*.js` or `./*`, that leads to another file. `export *` does not pass on
`default`.

**Types inside another type.** The type of a value may stand in a namespace, a class or an enum of another file, as in
`options: Api.Options` after `import { Api } from './api'`. The type is found. The members of the value are not, and
"Not known" says so. A name that such a namespace gives, as in `import Order = Api.Order`, leads nowhere, and that is
told too.

What stands behind the type of an import cannot be read: the brackets in `import('./api').Order[]` and in
`import('./api').Order['total']`, and `<Order>` in `import('./api').Page<Order>`. "Not known" says so where the
definition around it is asked for. A name there is told as no use, but a question for it, such as `total`, names the
file. In the type of a parameter, a result or a field, `Order` itself is no use either. After `<…>` in the type of a
parameter, that function and those behind it may be missing. Otherwise the rest of the file is read.

The name of a Rust package means its library. A `main.rs` beside `lib.rs` is not reached by that name, from a test or
from another package. When a manifest puts the library into a file of another name, such as `src/engine.rs`, the name of
the package does not lead there, and "Not known" says so. A Python directory is a package when `pyproject.toml` or
`setup.cfg` names it or lists what it needs, or when a requirements file stands in it. Without a name it is called as
its directory. Requirements that `setup.cfg` takes from another file are told as not known.

### What the graph does not see

The graph reads what the code states, and runs nothing. In the cases below an answer can differ from what happens when
the program runs, and "Not known" does not say so.

A use is shown as proven, although something else may run in its place:

| Language | What the code does |
|---|---|
| All | One module replaces a function of another while the program runs, for example with `require('./mail').send = other`. The graph still shows the original function as the one that is called |
| TypeScript, JavaScript | An object gets a method from `Object.assign(this, options)`, or a class gets one from an object that is copied onto its prototype |
| Python | An attribute whose type is stated is set through `self.__dict__` |
| Python | A method gives an attribute an object of another type than its class states, and has not checked the attribute before. The graph shows the stated type |
| Python | A module makes its `__all__` while it runs, and lists a name that begins with `_`. Another file takes that name from elsewhere and then has `from x import *`. The graph shows the first one |
| Python | A `with` block sets a variable and swallows an error that comes before that. The graph takes the variable for what the block sets |
| Rust | A type has a method, and a trait from another package that it fulfils has one of the same name that takes the value itself, as `Iterator::count` does. The graph does not read that trait, so it shows the method of the type |
| PHP | A function in another file takes a variable by reference and puts another object into it |

A use or an implementation is not shown:

| Language | What the code does |
|---|---|
| PHP | A function or a method is called with other capital letters than it is declared with |
| Python | An object is called that is an attribute of another object or comes from another file, as in `other.handler(1)`, or in `handler(1)` after `from .app import handler`. The use of `__call__` is not shown. The same holds for such an object as a decorator |
| Python | A class is named in a string that is given to a function, as in `TypeVar('T', bound='Store')`. In an annotation and in `cast` such a name is shown |
| TypeScript | A class has all members of an interface and does not name it with `implements`. A class that names it is shown, also when only its `static` members fit |
| All | The file is in UTF-16. It counts as data |

`yw impact` does not tell when only the visibility of a Rust module or of a re-export changes, as from `pub mod queue;`
to `mod queue;` or from `pub use` to `pub(crate) use`. The compiler does.

Between repositories, a use that only the index of a build knows, under another name than the definition has, is not
found. Two documents of interfaces are compared by method and route alone: the address and the base path in `servers`
do not count.

### Get more or less

| Option | Effect |
|---|---|
| `--depth <0-8>` | How many steps away from the start are shown. The default is 2 |
| `--limit <1-200>` | How many definitions one part of the answer holds. The default is 40 |
| `--time <1-600>` | How many seconds the question is worked on. The default is 3. Reading changed files is not counted |
| `--continue <text>` | Go on where the answer ended. Repeat the question and its other options with the text that the answer gave |
| `--no-text` | Leave out the code |
| `--verify` | Ask the [programs that you allowed](#ask-programs-of-your-own) about what the code leaves open. Waiting for them is not counted in `--time` |

The answer says which limit ended it. When the time ends before a further part begins, the answer gives the same text
for `--continue` back. A continuation holds for the same question over the same files. After a change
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
- `address.qualified` of a node is `<file>` for the code of a file that stands in no definition, such as an import.
- `base` is the published commit that the files lie on, when one was [restored](#start-from-a-published-commit), and
  `restored` says how they differ: `head` is `same`, `after`, `before`, `apart` or `unknown`, `commits` counts what each
  side has alone, and `differing` counts the files.
- `result.implementations[]` has `chosen_by`, and `result.fragments[]` the code. A fragment has `local` when the
  working tree differs: its `state` is `changed`, `definition_missing`, `file_missing` or `not_compared`.
- In an impact answer, `result.changes[]` holds what changed, and `result.consumers[]` the uses. `side` says whether a
  use is of the state before or after the change, and `broken` that it leads nowhere now.
- An `evidence` entry with the `kind` `adapter` is the word of a program outside, with its `id`, its `version` and the
  `revision` it answered for. `local` says that it saw local files over that revision.
- `said[]` holds what programs outside say beside the graph. It is there only after `--verify`.
- `gaps[]` holds what is not known, `stopped` the limit that ended the answer, and `more` the text for `--continue`.

In the text form, control characters and characters that change the direction of text are written out, such as
`⟨U+202E⟩`. In JSON they are escaped, and a program reads the text as it is in the file.

## Share the graph with your team

This needs a yw server of 0.10.0 or later that keeps graphs, and a checkout with a `.yw.toml` in which you are signed
in. The settings of the project say who reads the graph of a repository (`readers`, see [the API](api.md#settings)).
Only commits are published, never working files. What builds and [programs that you allowed](#ask-programs-of-your-own)
said of the commit is published with it. What a program said of your working files is not.

### Publish a commit

```sh
yw code publish
yw code publish --rev v1.2.0
yw code publish --target feature/refunds
yw code publish --require rust=semantic
```

Without options, the commit at `HEAD` is published as the default branch. An admin and the importer publish every
branch. A member publishes the branches of their live claims, but never the default branch, also when a claim records
it.

- `--target <branch>` publishes the commit as this branch. For a branch other than the default one, the commit at which
  it left the default one is published first when the server does not have it, because `impact` compares the two.
- Without `--target`, the commit has to be on the default branch, as far as your clone knows. Any other commit is
  refused with exit status 2, so that nobody publishes a change as the default branch before it was merged. When you
  mean the default branch all the same, name it: `--target main`.
- `--require <language>=<level>` publishes only when every file of the language is covered so well.
- `--texts` sends the texts of the files too, but not of those of which [only the words are
  known](#what-is-kept-of-files-that-nothing-reads). The settings of the repository have to allow it. Without texts the
  graph has names, paths, places and digests.

Only facts are sent that the server does not have. When a publication breaks off, run the same command again within 24
hours: it goes on with the same publication. Publishing the same snapshot twice gives the same generation. When the
branch leaves the default one at another commit by then, as after a merge, the generation gets the new base. What
builds, programs and reports of coverage said is a part of a snapshot, so the same commit with other evidence is another
one. While the server has no room, `publish` and `restore` wait and ask again.

**An older commit does not replace a newer one.** yw compares the commit with the published one in the history of your
clone:

| The commit | What happens |
|---|---|
| Is the published one or comes after it | It is published |
| Comes before the published one | Nothing is published, both commits are named, and the exit status is 0 |
| Went apart from the published one | It is refused with exit status 1. For a branch other than the default one, it is published when the branch stands at it now, as after a rebase |
| Cannot be compared, because the clone does not have the published commit or its history is cut off | It is refused with exit status 1. Fetch the history first. For a branch other than the default one, it is published when `origin` says that the branch stands at it at this moment |

A branch stands at what your clone last fetched of it from `origin`, or at a commit of yours that follows that. Push a
rebased branch before you publish it. When `origin` has to be asked, it has 10 seconds to answer, and Git does not ask
you for a password. Without an answer the commit stays refused.

`--replace` publishes the commit all the same. It asks you first, at a terminal. A job has nobody to ask, so it names
the commit that it replaces: `--replace <published commit>`. When somebody publishes while your commit is being sent,
the two are compared once more.

### See what is published, and go back

```sh
yw code catalog
yw code publications
yw code publications --give-up <id>
yw code back main 3
```

- `catalog` lists the repositories that are open to you, their branches with the generations that are kept, and who
  moved a branch to which commit. It needs no checkout.
- `publications` lists those that have not ended. You can have two of one repository. `--give-up` ends one of yours.
- `back` makes a branch stand at an earlier generation.

`publications` and `back` take `--repo` outside of a checkout.

### Start from a published commit

```sh
yw code restore
```

This takes the last published commit of the default branch that `HEAD` contains, and puts your files over it. Only files
that differ are read here, and those of which [only the words are known](#what-is-kept-of-files-that-nothing-reads). The
words of builds that came with the commit count as they would for [a build of your own](#bindings-and-local-changes).
What a build or a report told your machine of the commit at `HEAD` comes before them. What only a program said of it
does not. `--target <branch>` looks among the commits of another branch, and `--rev <commit>` begins at another commit
than `HEAD`.

After that, every answer from your files names the published commit, how `HEAD` stands to it, and how many files differ.
The restored commit stays until you restore another one. When no published commit is one that your checkout lies on, the
command says which one there is, and reads your files as always.

A snapshot is not trusted because the server sent it. Every part is checked against its digest, and every file against
the commit in your clone. When something does not fit, all of it is refused, and what was there before stays. What was
restored is kept apart from what your machine read. `yw code sync --force` reads every file here all the same, and a
commit that you publish is always read on your machine.

In a [worktree of a pool](#in-a-worktree-of-a-pool) that nobody holds, nothing is kept, so nothing is restored. Take the
worktree first. Publishing works there.

### Ask without a checkout

```sh
yw explore --repo api 'Transport::send'
yw explore --repo acme/api 'Transport::send' --branch feature/refunds
yw impact --repo api --branch feature/refunds
yw explore --repo api 'Transport::send' --across all
```

`--repo` takes the id of the repository in the settings, or the end of its address. The default branch answers, unless
`--branch` or `--rev` names another state; `--rev` takes the full name of a published commit. `impact` needs `--branch`.
The default branch is compared with nothing by itself: give `--base <commit>` with it.
It compares the published branch with the commit it left, or with `--base <commit>`, and names the live claims that work
on the same places. With `--rev` beside `--branch`, `impact` tells what an earlier published commit of that branch
changed. When the commit that the newest one of the branch left is not published, the answer says which command
publishes it.

`--across all` goes on into every other repository that you read, at its default branch.
`--across web@<commit>,docs@<commit>` does the same, and reads these two at these published commits. The answer names
the commit that was read of each, and says of every definition outside of the repository you asked in which one it
stands.
What fulfils a contract is looked for in the other repositories too, whether the contract is here or there.

When the words of [a sentence](#pick-the-code-to-inspect) are no names, as in `yw explore --repo api 'where a refund is
worked out'`, the answer lists definitions with some of them in their names, tests last. A server that [matches by
meaning](operations.md#matching-by-meaning) adds those whose names mean something close, and marks them *found by
meaning*. It reads what a definition is, the words of its name and of what holds it, and the name of its package, and
neither the code nor a comment. Fields, private definitions and tests are left out. That a definition is close in
meaning does not say that it is related, so ask for one of the list by its place. The answer says whether meaning was
used, is off on the server, or was not ready. The newest commit of the default branch is ready some time after it was
published. Other branches and older commits are searched by words only, and so is your own checkout.

The server decides how long it works on a question, so `--time`, `--verify` and `--staged` are not for `--repo`. When an
answer cannot be gone on with, because the snapshots changed meanwhile, it begins anew and says so.

### See it on the board

While somebody holds an item, its window on the board has the section **What it affects**, when graphs are published
for a repository in which the claim records a branch and you read that repository. The default branch is not shown
there. The changes of a run have the same section, folded.

- Each branch is compared with the commit at which it left the default one. The section lists the definitions that
  changed, who uses each of them, proven and possible apart, and the tests.
- **Other items at the same places** names the live claims whose branches meet this one.
- A place leads to its line on the forge, at the commit that was read.
- When several commits of the branch are published, the buttons beside its name choose between them.
- When nothing is published of the branch, or of the commit at which its newest one left the default branch, the section
  gives the command that publishes it.
- The uses in every other repository that you read are shown too, each read at its default branch.
- A line at the end says how many things are not known. Open it to see each with its place.

The page asks for the section when you scroll to it. After that it stays as it was read until you press **Read again**.

### Publish from continuous integration

Let a job publish the default branch after each merge, and each branch after a push. It needs the whole history, since a
shallow clone does not know which of two commits is newer. Give it the token of an importer as the secret `YW_TOKEN`:

```sh
git fetch --unshallow origin || git fetch origin
git fetch origin main:refs/remotes/origin/main

# On the default branch
yw code publish --rev "$COMMIT"

# On any other branch
yw code publish --rev "$COMMIT" --target "$BRANCH"
```

- `$COMMIT` and `$BRANCH` stand for what your service calls the commit and the branch of the job.
- Import what a build says of the commit before you publish it, with [`yw code
  import-scip`](#add-semantic-bindings-for-a-commit), and ask for it with `--require`.
- A job of an older commit that ends late publishes nothing and succeeds.
- A job that builds a proposed change, such as one of a pull request, names the branch with `--target`. Without it the
  commit is refused, because it is not on the default branch.
- After a force push, the job's clone does not have the commit that was published before. The job then asks `origin`
  where the branch stands, so Git needs access to it there. The job of the last commit publishes. A repeated job of an
  earlier commit fails and names the published one.
- After a force push of the default branch, or when `origin` cannot be asked, pass `--replace <published commit>`.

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
  ambiguous names, unsupported languages, incomplete parses, a file in a directory that yw may not open and an abstract
  method without an implementation.

The command reports each entry in input order. For automation, read `all_unchanged` in the JSON report.
A successful exit means the comparison ran. Review each paragraph with a changed, missing or uncertain entry.
The comparison is of what the code says, in every language: comments and the spacing between tokens do not count. What
stands in a literal does, and so does the indentation of a block in Python. A statement of Python that is only a text,
such as a docstring, does not count, neither here nor for `yw impact`, also where the program reads it through
`__doc__`. A `;` in PHP, TypeScript and JavaScript counts where leaving it out could change where a statement ends. This
check covers the local declaration. Imports, dispatch, dependencies and configuration can change behavior while the
declaration stays the same.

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
  option for more languages. When a [published commit](#start-from-a-published-commit) would have saved work, it says so
  in one line. `--force` reads every file here, whatever is kept or was restored.
- `status` names the requested commit and the indexed one and says whether the graph is current. It shows the coverage
  of each language, the builds and the reports of coverage that were imported, the files that a build no longer covers,
  and why files were last read anew. It counts the places that a file does not tell by itself, by reason. Where a name
  leads in other files is settled only when a question asks for it, so `status` does not count those. When a program
  outside is allowed, "No allowed program is asked for" names the operations that none of them does, for each language.
  In a checkout with a yw server it also shows what is published: the commit of the default branch, its age, its
  coverage, how many commits `HEAD` is ahead of it or behind it, and the publications that have not ended. The server is
  waited for 2 seconds at most. Without its answer this part is left out.
- `index` forces a fresh parse. An imported binding stays while the files at both of its ends give the same facts as
  before. It also writes everything that is kept of these files again, so it repairs a damaged cache. A failed parse
  pass or interrupted transaction leaves the previous complete view available.
- `prune` refreshes the selected view and compacts SQLite, discarding other cached views and their imported semantics.
  Without `--rev` or `--staged` it keeps the working files and the restored commit under them. The repository and build
  artifacts stay intact. It also deletes the files that earlier versions of yw kept directly in `code/<worktree-key>`,
  and what is kept there for holds that are over. A snapshot that is being restored stays for a day from its beginning.

The cache lives under the client's state directory, in `code/<worktree-key>/own`. In a
[worktree of a pool](#in-a-worktree-of-a-pool) each hold has a directory of its own instead. Set `YW_STATE_DIR` to
choose a different private location. One worktree keeps its working view, its staged view, the eight commits that were
asked about last, and the commit at `HEAD` once it was asked about. A commit that a question is about stays until the
question is answered. When another process gives it up meanwhile, yw reads it in again. Equal file contents at the same
path share the parsed facts across those views. SQLite reuses freed pages. Allow extra temporary disk space during a
rebuild or compaction.

The built-in parsers cover Rust, PHP, Python, TypeScript, TSX, JavaScript and JSX. Hidden paths, symbolic links,
dependency and build directories listed by `census` and source files over 2 MiB are skipped or marked incomplete.
A file with invalid UTF-8, binary content, a syntax error or more than 60,000 facts is marked incomplete.
The cache contains identifiers, paths, coordinates, fingerprints and relationships. Treat it as private even
though it does not store full source files. Keep sensitive source outside any checkout you expose to a client.

Files whose names keys and passwords are kept under are never read, such as `.env`, `production.env`, `auth.json`,
`*.pem`, `*.tfvars`, `*.tfstate`, `secrets.yml` and `credentials.yml`. The same holds for a copy or a template of such a
file, as `server.pem.bak` and `secrets.yml.erb`: endings such as `bak`, `old`, `dist`, `example`, `tmpl`, `j2` and `erb`
are taken off first, and the name in front of them decides. A program, a page, a template of pages, a style or a schema
is not left out because its name begins with `secret`, `credentials`, `id_` or `auth.json`, as `SecretStore.java`,
`credentials.html` and `auth.json.ts` do. A file with settings that is filled in by the means of a page is no page:
`secrets.yml.mustache`, `secrets.yml.example.hbs` and `production.env.hbs` are not read.

A directory that yw may not open is named as a gap, because new files in it are not known. A directory that is left out
anyway, such as `vendor`, is not named.

#### What is kept of files that nothing reads

Of a text file that no adapter reads, such as a YAML or a shell file, yw knows only the words. The same holds for a
source file whose [program](#ask-programs-of-your-own) failed on it. An answer from your own files names such a file
when it holds the name that was asked for.

The words may be secrets, so they stay in the cache of the machine that read the file. They are never published, and
neither is the text of such a file, also not with `--texts`. An answer from a published graph says of how many files the
words are not known, when a name leads to no definition and beside the uses of a definition.

Of a [document of an interface](#documents-of-interfaces) in YAML the operations are read too, and the answer says that
only these are.

### Measure the graph

```sh
yw code measure crates/code-graph/tests/examples/measure/yardwright.json
```

This command is for people who work on yw, and `yw code --help` does not list it. It reads the commit that the file of
examples names, holds the answers against the labels of the file, and takes times and sizes. Run a release build: the
times of a debug build mean nothing, and the report says so.

- A question of the file has an `id`, a `query` and what it `asks`: `used_by`, `uses`, `implementations`, `type` or
  `search`. `used_by` and `uses` also have a `relation`, which is `calls` or `references`.
- `expected` lists the definitions that belong to the answer. `proven` says whether the code alone proves each of them.
  `tolerated` lists those that are right to tell and right to leave out. They count nowhere.
- A definition is written as `path#name`, or as `sha256:` with the SHA-256 of that text. `why` is for the reader of the
  file.
- `--runs` says how many times each question is asked for the times, 20 without it. `--scip` with `--manifest` takes in
  the [index of a build](#add-semantic-bindings-for-a-commit) of the commit first.
- The report lists each wrong and each missed definition by the id of its question. What it lists under "Proven and
  wrong" is a defect of yw or a wrong label.
- The graph is kept in a temporary directory, which is deleted at the end. The checkout and its cache stay as they were,
  and no program that you allowed is asked. The report ends with what its numbers do not cover.

### In a worktree of a pool

A worktree that `yw worktree take` lends goes from one holder to the next. What one session has not committed is never
told to another:

| The worktree | What `yw explore`, `yw impact` and `yw code` do |
|---|---|
| Your session holds it | They keep what they learn in `code/<worktree-key>/<hold>`. The name `<hold>` is made of the session, the agent and the time of the take. |
| Another session holds it | They refuse with exit status 1 and say who holds it. |
| Nobody holds it, this machine has no record of the hold, or the worktree is still being reset | They answer, keep nothing on the disk, and say so on standard error. Each command reads the files anew. |

Your session is the one that `yw worktree take` acts as in the same shell. In a run of `yw run` it is the session of the
run. All agents of one session may ask in a worktree that one of them holds.

When a worktree is taken or given back, or its hold ends in another way, yw deletes what earlier holds left. A take that
gives the same holder their worktree back deletes nothing of that hold. The deletion also works when the directory of
the worktree is gone. When the record of the hold does not say where its code was kept, yw says that it could not be
looked for. What cannot be deleted is named, and is never read again, because its name is that of another hold. On
Windows this happens while a program still has the cache open. The next change of the hold deletes it.

The programs that you allowed, in `code.toml`, belong to the machine and stay.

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
them. Files of the index that yw does not read as code, such as those below `vendor`, are passed over and counted.
Conflicting targets remain ambiguous. An import goes with its commit, once eight others were asked about after
it. The commit at `HEAD` keeps its imports.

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
yw explore 'Queue::run' --rev HEAD
```

- `project_root`, `result`, `tests` and `files` are optional. `project_root` is needed when the report names whole
  paths of another machine.
- The name of a test is the `TN` line of the report. A report without test names says only that a definition ran.
- `tests` says how each test ended, and `result` how the whole run ended: `passed` or `failed`. A test that `tests`
  does not name has passed when the whole run passed. When the run failed, its result is unknown.

Under "Tests", `sends_once  ran Queue::run: passed` comes from a report. When several reports speak of the same test and
definition, each line ends with `in the report` and the first twelve letters of the report's digest, as `yw code status`
shows them. A test that is there only because calls lead
from it to the definition says that nothing shows that it ran it. A line that two functions share counts for neither,
unless the report counts the functions themselves and they begin on different lines. For a working or staged view, a
report counts for each file that is the same as in the commit at `HEAD`.

## Ask programs of your own

Some questions the text of the code does not settle. A program on your machine may know more: a language server, or an
index of your own. You can allow such a program for a repository. yw then uses it in two ways:

- A program that gives **facts** reads the files of a language. Its facts are used in every question. What follows
  from them is told as the word of the program, with its name and version, and not as stated by the code.
- A program that answers where a name leads is asked only with `--verify`. yw answers the question, asks the program
  about the uses that are only possible, and answers once more.

```sh
yw explore 'Transport::send' --verify
yw impact --base main --verify
```

A use that a program settles is a proven use, and its line ends with whose word it is, such as `as guide 1.2 says`. When
the program and a build name different targets, the use stays possible, and "Not known" says so.

Without `--verify`, an answer with possible uses ends with a line that says so when an allowed program could settle
them. `--continue` asks no program.

`yw impact` asks about each of the two states by itself, because a use of a definition that changed is a use in the
state before the change. A language server sees only the files on the disk. So for the state before the change it is
asked only when the checkout is clean and at that very commit. Otherwise "Not known" counts the places that stay
unverified.

### Allow a program

A person allows a program, at a terminal:

```sh
yw code adapters allow guide --program /opt/guide/bin/guide
yw code adapters
```

yw shows the file, its SHA-256 and its arguments, and waits for `yes`. Then it starts the program once to hear its
version and what it can do, and writes an entry. `yw code adapters` lists the entries and says for each whether it can
be started. Neither command needs a server.

After an update of the program its SHA-256 differs, and yw does not start it. Answers say so under "Not known". Run
`yw code adapters allow guide` again to allow the new file. The rest of the entry stays as it is.

| Option of `allow` | Effect |
|---|---|
| `--program <file>` | The file, as an absolute path that is no link |
| `--language <name>` | A language it is asked about. Without any, those that it says it knows. A language server needs at least one |
| `--operation <name>` | What it is used for. Without any, all that it says it can do |
| `--ending <text>` | An ending of the files of a language that yw does not read by itself, without the dot |
| `--argument <text>` | An argument it is started with. Name a script by its absolute path |
| `--environment <name>` | A variable that it gets beside `PATH` and `HOME` |
| `--prefer` | Put it before what else does the same for the same language |
| `--language-server` | It speaks the language server protocol |
| `--trust-checkout` | Let it run code of this repository, whatever branch is checked out. A language server needs that. Any other program is started in the checkout then |

Repeat `--language`, `--operation`, `--ending`, `--argument` and `--environment` for several values.

**What you agree to.** An allowed program runs with your rights: it can read and change what you can. These things limit
who can choose it, and not what it does:

- The entry is in `.git/yw/code.toml` on your machine, which all worktrees of the repository share. Nothing in a branch
  can add one.
- yw compares the SHA-256 right before each start. It covers the file of the program alone. When you allow an
  interpreter with a script as its argument, the script can change without a word. The facts that the old script gave
  stay too, until the script states another version or you run `yw code index`.
- yw starts a program in the directory of its own file, and tells it the root of the checkout. Only with
  `trust_checkout = true` is it started in the checkout. A relative argument then names a file of whatever branch is
  checked out, and an interpreter may read settings and modules from there.
- Name a script by its absolute path. When that path leads into the checkout, a branch can change the script, and yw
  runs it all the same. Keep such scripts outside the repository.
- yw refuses a file that is a link, that belongs to another user than you or root, or that others may write.
- `allow` refuses to work without a terminal, so that an agent does not allow a program by mistake. That is no
  protection from an agent that writes files: one that can write under `.git` can write the entry too.

### The entry

```toml
[[adapter]]
id = "guide"
program = "/opt/guide/bin/guide"
sha256 = "<lowercase SHA-256 of the file>"
version = "1.2"
languages = ["php"]
operations = ["definition", "references"]
```

These keys are needed. The others are optional:

| Key | Meaning |
|---|---|
| `kind` | `facts` for a program that speaks [the contract](#the-contract), which is the default, or `language-server` |
| `arguments` | What it is started with |
| `endings` | The endings of the files of a language that yw does not read by itself. Such a language needs an entry of its own |
| `environment` | The names of variables that it gets beside `PATH` and `HOME`. It gets no others. Names that begin with `YW_` or `DIBS_` are refused |
| `timeout_ms` | How long it has for one answer. The default is 10,000 |
| `start_ms` | How long it has to begin. The default is 60,000 |
| `prefer` | Whether it is put before what else does the same |
| `initialization` | A table that a language server is given as `initializationOptions` |
| `trust_checkout` | Whether it may run code of this repository. A language server is started only then. Any other program is started in the checkout then, and otherwise in the directory of its own file |

The operations are `facts`, `definition`, `references`, `implementations`, `consumers` and `overview`. Answers to the
last three stand beside the graph, in a part of their own, and prove nothing.

When two entries do the same operation for the same language, exactly one of them needs `prefer = true`. yw does not
choose. A language that yw reads by itself is read by a program only when its entry has `prefer = true`.

An unknown key, or an entry that cannot be used, stops every question with the exit status 2 until the file is
corrected.

### Language servers

A language server often runs code of the project to understand it: build scripts, macros, plugins. That is code of
whatever branch is checked out. So yw starts one only when its entry has `trust_checkout = true`. Set it for
repositories whose branches you would also build.

```sh
yw code adapters allow rust --program /opt/rust-analyzer/rust-analyzer --language-server \
  --language rust --trust-checkout
```

Some servers can be told not to run such code. For rust-analyzer these are the documented settings:

```toml
[adapter.initialization]
cargo = { buildScripts = { enable = false } }
procMacro = { enable = false }
checkOnSave = false
```

These settings do not make a strange branch safe. The
[documentation of rust-analyzer](https://rust-analyzer.github.io/book/security.html) says that it assumes all code to be
trusted, and names other ways, such as a `.cargo/config` that replaces the compiler. Read the documentation of your
server for its settings.

A language server does `definition`, `references` and `implementations`. `references` needs `definition` beside it,
which confirms each place. The server sees the files on the disk, so it is not asked about another commit or about the
staging area while the disk has other files. yw waits until it has finished reading the project, for `start_ms` at most.
For a large project give it more.

### What yw does with an answer

A word of a program is taken only when it names exactly a reference and a definition that the graph has, in the same
bytes that the graph was made of. What else it names is dropped, and "Not known" counts it. A path outside the
repository, an answer for another commit and a file that changed meanwhile are dropped too.

What a program said of a commit is kept with that commit, and goes with it when another process gives it up. "Not
known" says so when that happens while programs are asked. What it said of local files is forgotten with the first
change of any file. Two questions that ask programs at the same time both keep what they were told, as long as the files
are the same.

All of that counts only for exactly the program that the entry allows now: its id and version, its file and that file's
SHA-256, its `kind`, its `arguments`, its `environment` names, its `initialization` and `trust_checkout`. When one of
them changes, or the entry goes, the next question forgets where the program said that names lead, and the files that it
read are read anew. `yw mcp` and `yw code mcp` read the entries when they open the graph and when the hold of their
worktree changes, so start them again after a change.

yw cannot see any other change, such as one in a script, in the value of a variable or in a file of settings. After such
a change run `yw code index`, which reads every file of the selected view anew. With `--rev` or `--staged` it does so
for that view. Where the program said that names of a commit lead stays, until it states another version.

| Limit | Value |
|---|---|
| Places that are asked about for one question, in each state that it is about | 200 |
| Time for all answers to one question together, in each state, without the time that programs take to begin | 60 seconds |
| Places that a program is told to have named beside the graph, for one operation | 50 |
| Characters of a text that it gives | 4,000 |
| One message | 4 MiB |
| Kept of its standard error | 64 KiB |

When one of the first two limits is met, "Not known" says which one, and how many of the places were asked about. An
answer that yw is waiting for at that moment may still take its `timeout_ms`.

A program that is missing, has another SHA-256 or version, speaks another version of the contract, breaks off or gives
no answer in time is named under "Not known", with the reason. It is not asked again until the next command, or for as
long as `yw mcp` or `yw code mcp` runs under the same hold. Files that it was to read are read without it.

What such a program wrote to its standard error is told when you allow it, and when `--verify` asks it. It may hold text
of your files, so the graph does not keep it, and it is not published.

Programs run in a process group of their own. yw ends them, and what they started, at the end of the command, when they
take too long, and when yw itself is interrupted. A process that puts itself into another group can escape when the
program ends within half a second after that.

On Windows yw reads and lists the entries and starts no program.

### The contract

A program that is no language server speaks JSON-RPC 2.0 over its standard input and output, one JSON text on each line.
It has to end when its input ends.

| Method | Parameters | Result |
|---|---|---|
| `initialize` | `protocol` (1), `host`, `root`, `revision`, `layer`, `languages`, `granted`, `deadline_ms` | `protocol`, `adapter` with `id` and `version`, `languages`, `operations` |
| `facts/version` | `revision` | `revision`, the commit that its index is of |
| `facts/fetch` | `files`, one of them, with `path` and `digest` | `files`, with `path`, `digest`, and `facts` or `error` |
| `definition/at`, `references/of`, `implementations/of`, `consumers/of` | `address` with `path`, `digest`, `span`, `place` and, for a definition, `qualified` | `locations`, and `revision` when it can say it |
| `overview` | `question` | `text` |
| `shutdown` | none | anything |

- `digest` is the SHA-256 of the bytes of the file that are meant. An answer repeats the digest of the bytes that it was
  made from. A location without one is not taken.
- `span` has `start` and `end`, in bytes from the beginning of the file. `place` has `line` and `column`, which start at
  1.
- A location has a `path` and a `digest`, and either `span` or `place` with `encoding`, which is `utf8`, `utf16`
  or `utf32` and says what the column counts.
- `granted` holds the operations that the entry allows. The program is asked for nothing else.
- `facts` has the form of `FileFacts` in the crate `yw-code-model`.
- `error` says why there are no facts. It becomes a part of the graph and is published with it, so put no text of the
  file in it.
- Facts are kept by the `version` that the program states. A program that would state other facts of the same file has
  to state another version.
- `root` is the root of the checkout. The program is not started there unless its entry has `trust_checkout = true`, so
  it finds the files by `root` and not by its working directory.
- The error -32001 says that the program is still at work on its index. After `facts/version` yw asks again until
  `start_ms` is over. -32002 says that it does not do this, and -32003 that it knows another commit.

## Let an agent ask

Two servers of tools have `yw_explore` and `yw_impact`, both over standard input and output:

- `yw mcp`, which your agent has with the other `yw_*` tools. A question to the checkout asks no server: it is answered
  without a sign-in and while the server is away. The other tools go on during a question.
- `yw code mcp`, which has these two tools and no other, for an agent that is to have no part in the coordination of
  your project. Start it with the checkout as its working directory. It does not start when the graph cannot be read.

Both give the same JSON as `yw --json explore` and `yw --json impact`:

| Field | What it does |
|---|---|
| `query` | What `yw_explore` looks up. |
| `base` | What `yw_impact` compares with: HEAD without it. |
| `revision`, `staged`, `verify` | As `--rev`, `--staged` and `--verify`. |
| `repo`, `branch`, `across` | As `--repo`, `--branch` and `--across`: what the team published answers, and `revision` and `base` are full names of commits. |
| `depth`, `limit` | As the options, with 2 and 16 when they are left out. |
| `continue` | What `more` of the part before says, with every other field as it was. |

Without `repo`, `branch` and `across` are refused, and with `repo`, `staged` and `verify` are. `yw_impact` needs
`branch` beside `repo`. A refusal names the field and says what to pass.

One part of an answer is at most 32 KiB. The code of the first definitions comes on top: at most eight, with 2,000 bytes
each. When an answer cannot be gone on with, because the code or what the agent may read changed, the tool says so and
asks for the question again without `continue`. It does not begin anew by itself.

The tools read working files, including uncommitted changes, and bring the private cache up to date before each answer.
A call can start only a program that you allowed, and the programs end with the server. The tools run no build and
change no source. A call that the agent gives up asks no further programs. Keep a server for one trusted session, and
stop it before you hand the worktree to another person.

In a [worktree of a pool](#in-a-worktree-of-a-pool) the hold is looked at before each question. While the same hold
stands, the cache and the programs stay. When the hold is another one, or none, the server ends the programs, forgets
what it read, and answers as the table above says. A refused question does not end the server.
