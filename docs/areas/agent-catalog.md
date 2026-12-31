# The command catalog: search, schemas and capabilities

An agent, or a new user, looks for a command by the words of the task. Three read-only answers serve that, the same in the MCP
server, the CLI, the assistant and scripts; none changes the model.

- **Search** (`catalog/mod.rs`, `filter_catalog`): `list_commands {filter}` and `bimcraft-cli commands --search`. A command is found by
  its id, label, menu or shortcut, then by its `keywords`, `phrases` and localized keywords (`translations/ru.json`), then by
  `see_also`, and with `docs: true` by its parameters' text. The command whose id the words are comes first
  and whole, the others as headings; with no such command, over 40 matches come as headings (`listed`); `brief: true` keeps id, label and menu, `details: true` gives all of it.
  This `brief` is the catalog's: `assets {brief}` and the family library's own search are other commands' and look for library
  entries, not commands.
- **Schema** (`schema.rs`): `schema {category}` for the fields `modify` takes, with a table for walls and glazing held to the `Wall`
  struct by a test; `schema {command}` for any command. A command without a table of its own gets its parameters from the braces its
  doc opens with (`doc_parameters`), so the doc's form, `{id, at?: [x,y] | wall: id, …} what it does`, is what agents read.
- **Capabilities** (`capabilities.rs`): questions in task words, the commands that answer them and the docs that explain them.
  `docs/capabilities.md` is written from it: `BIMCRAFT_WRITE_CAPABILITIES=1 cargo test -p bimcraft-core the_capability_doc` writes
  it again.

A new command needs a row in `capabilities.rs` (its own or another's: `every_command_is_in_the_capability_index` asks for it) and, where
its id doesn't say what people call it, `.keywords(…)`, `.phrases(…)` and `.see_also(…)` in `commands.rs`, with the keywords' translation in
`translations/ru.json`. The search is held to `catalog/evals.rs`: what people ask and what must be among the first three.

A field `modify` doesn't know is an error that names the nearest one it does.
