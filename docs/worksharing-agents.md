# Worksharing for agents: Central (prototype)

Several agents editing one model at the same time, optimistically, in one process. This is a core-only prototype
(`crates/core/src/central.rs`, tests in `central_tests.rs`): no file format change, no UI, no network. It sits beside
Co-Work (`cowork.rs`), which shares one live session between people; Central instead lets each agent work on its own
copy and send its work in as a batch.

## The shape

`Central` holds the head model, its version (0 when made, one more for each batch it takes), a log of the batches it took,
and the models of the latest versions. An agent submits a `Batch` (commands as JSON pairs, or a script) together with the
version it last saw (its *base*). `Central::submit_in` then:

1. Refuses a base later than the head (`Rejected::Base`) or older than the log reaches (`Rejected::Stale`).
2. Admits the batch, command by command (`Rejected::Refused`): only the core's own commands (no plugin or unknown ones), params
   that are a JSON object, nothing that replaces the project, saves, undoes or redoes, nothing that works on Edit Group's
   state (`cowork::ON_HOST`), nothing that names or touches a file (the same rule as a dry run, `dry_run_refuses`), and in a
   script no reference among the top-level params of a command that may touch a file. The scratch session also has the
   file fence on, as a Co-Work guest's has, as the backstop.
3. Replays the batch on a scratch session that adopted a copy of the **head** (never the base), as one transaction, with
   the submitting author and the phase and option the agent makes things in (`MadeIn`). A failing command, or a panic,
   ends here (`Rejected::Invalid`). When the base is behind the head, `Invalid` lists the batches taken since, so the
   agent can tell its own mistake from a stale view (for example, a wall someone else deleted).
4. Works out what the replay changed with `Model::diff` against the head: the element ids whose element or GUID differs,
   turned into GUIDs (both GUIDs when an element got a new one), and whether anything besides the elements changed.
   Nothing changed: accepted at the current version, with no new version and no log entry.
5. Conflict test: for the batches taken after the base, a shared GUID, or both sides changing something besides the elements,
   is a `Rejected::Conflict` that names those batches (version and author), the shared GUIDs and whether settings clashed.
6. Runs the full `Model::check` on the result (on top of the incremental check every command already ran).
7. Commits: the scratch model becomes the head, the version goes up by one, the log gets the entry, and the model is kept.

`self` changes only in step 7, so every rejection leaves the head, the version and the log as they were. `submit` takes
`&mut self`, so steps 3 to 7 are the compare-and-swap; a front end on threads wraps `Central` in a `Mutex`.

The write-set comes from the replayed result, not from the params: a command's cascade (hosted elements, rooms,
constraints, groups, curtain walls) changes elements the agent never named, and they count.

`Accepted` carries the version made, the touched GUIDs, the settings flag, each command's real reply (the ids the head
gave) and `rebased_over`: the batches taken after the base that this batch was replayed over, which its author never saw.

### Reading what happened

- `changes_since(v)`: the log entries after `v`, oldest first (version, base, author, `MadeIn`, batch, replies, touched,
  settings); none for a version later than the head or older than the log reaches. Agents poll this.
- `history()`: the whole log, so each version's author is known.
- `model_at(v)` and `diff(from, to)`: a kept version's model, and what changed between two kept versions by GUID (made,
  changed, removed, and the settings flag). Something made and taken away in between is in neither list.

### Limits on memory

`Limits` (defaults `RETAIN` 256 models, `FULL` 1024 full entries, `LOG_LIMIT` 65,536 entries). Models share their
unchanged parts. Log entries older than the full ones keep only what conflict detection needs (version, base, author,
touched, settings) and drop their batch and replies. Past the log limit the oldest quarter is dropped and the floor moves
up; a base below the floor is `Stale`, so conflict detection never works on a partial log.

## Agents' copies: Replica

`Replica` is an agent's local copy. `run` and `script` run on the copy straight away (refused at once if a shared batch
could not hold them) and keep what changed the copy, or the phase and option it makes things in, as pending lines.
Reads are not kept. The pending lines are rewritten so that they replay faithfully on another head:

- every line is named (`@r3 = ...`), and a script's own names are kept apart from other scripts' (`@a` becomes `@s0_a`),
  so two scripts may both use `@a`;
- in a command run with `run`, a string that begins with `@` or `$` is escaped (`@@`, `$$`), so text such as a mark `@home`
  is not read as a reference;
- a number or GUID that names an element the pending work made is sent as a reference to the reply that gave it
  (`@r0.ids.0`), since the authority will give that element another id and GUID; one that no reply holds is refused.

`push` sends the pending lines as one script at the copy's version, with the `MadeIn` the copy had when the pending work
began. Accepted: the copy takes the head and nothing is pending. Rejected: nothing changes and nothing is resent. On a
conflict the agent reads `changes_since`, decides whether its work still holds, and calls `pull` (which takes the head
and replays the pending lines on it, or leaves the copy as it was and says why it no longer runs) before pushing again,
or `discard`. A conflict is never turned into last-writer-wins behind the agent's back.

## Determinism, and why the authority's replay is the truth

- New elements' ids depend on the model they are made in (`Model::fresh_id`), so a batch rebased on a newer head gives
  other ids; new GUIDs are random. The agent's local replies are speculative and never sent; the accepted replies carry the
  real ones, and the copy takes the head after every push.
- Batches name what they make themselves with references (`@name`, `$last`, `$-n`); existing elements by id or GUID
  (GUID preferred), and library entries by GUID, which the engine turns into the entry's current name.
- Session state that is not in the model: the author is set on the scratch session, the phase and option travel with the
  batch, and the clipboard, Edit Group and the undo history are absent or refused.

## Known limits

- **No read-set.** A batch that relied on something another batch changed (a door placed against a wall since moved, a
  wall type whose thickness changed) is not a write-write conflict. Only `Model::check` on the replay catches broken
  rules; the agent is told through `rebased_over`.
- **Settings are one unit.** Everything `Model::same_settings` compares counts as one: types, materials, the library,
  phases, pins (`pinned`), model and detail groups, title values, print sets, option sets and the rest. Two agents pinning
  different walls, or making two different types, conflict.
- **The full check costs a pass over the model** on every submit.
- **No undo through Central.** Each version is a kept model; the scratch's undo step is dropped.
- **A number, or a string of digits, in pending params that happens to equal the id of an element the pending work made**
  is sent as a reference to it, coordinates and text values included (a text value then arrives as a number). Ids start
  at 100000, so it takes a value of exactly that id.
- **A pull past the floor** is refused while work is pending: the batches in between are gone, so the pending work cannot
  be checked against them. Drop it, or read the head and redo it.
- **Plugins** are not allowed in a batch, and a phase or option a batch sets lasts only for that batch on the authority.

## Out of scope, and the order of the follow-ups

Nothing here is saved, sent over a network, or shown in the desktop. The follow-ups, in order:

1. **History persistence:** keep the log (and versions) beside a project, without changing what a `.bimcraft` file holds,
   or with a format step when it must.
2. **MCP wiring:** `submit` and `changes_since` tools for agents, with each agent's identity on the control port.
3. **Notifications:** push the log's new entries to subscribed agents instead of polling.
4. **Optional borrowing for people:** elements a person holds while editing them, refused to agents' batches meanwhile.
5. **Network transport:** `Batch` and `Changeset` over the wire, and `cowork::delta` to bring remote copies up to date.

Further work after those: finer conflict keys (per setting, per library entry, a read-set from `Model::check_changed`'s
affected elements), a seeded GUID source so local results equal the authority's, plugin commands and per-author undo in
batches.
