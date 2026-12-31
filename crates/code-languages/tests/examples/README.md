# Labelled examples

Each `.txt` file is one small repository and what the graph has to answer about it.

- `==> path` starts a file of the repository. `==> path crlf` writes it with `\r\n` line ends.
- A line that starts with `~ ` is a mark of the code line above it and is not a part of the file.
  `~ name relation path#Qualified::name` says where the first `name` on that line leads; `name@2` is the second one.
- `==> answers` holds what is asked of a declaration and not of a line.

| Mark | Meaning |
|---|---|
| `calls` | A proven call of exactly this declaration |
| `may_call` | A possible call; several lines name several possible targets |
| `references` | A use that is no call: a value, an import, a field read, a type |
| `gap reason` | The place leaves this gap |
| `type A \| null` | The variants of the type there |
| `nowhere` | The name leads to no declaration of the repository |

The name after `#` holds the inline modules and the containers inside the file. A method of an implementation of a trait is
`<Type as Trait>::method`. A trailing `()` says that the function is meant where a field has the same name.

Calls of a declaration that a mark names are exactly the marked ones: one more is as wrong as one less. The same holds for the
references to functions, methods, fields and constants. References to types are checked where they are marked.

The examples say what is right, not what the code does today. A failing mark is a defect of the code, unless the language's
own rules say otherwise.
