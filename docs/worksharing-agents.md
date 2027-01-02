# Worksharing for agents: Central (prototype)

Agents can edit separate copies of one model and submit batches to an authority. The authority can live in
one process or in a shared folder. Both use the same commands, conflict checks and Co-Work deltas. The core
lives in `crates/core/src/central.rs` and `central/folder.rs`. Project files keep their existing format.

## The shape

`Central` holds the head model, its version (0 when made, one more for each batch it takes), a log of the batches it took,
and the models of the latest versions. An agent submits a `Batch` (commands as JSON pairs, or a script) together with the
version it last saw (its *base*). `Central::submit_in` then:

1. Refuses a base later than the head (`Rejected::Base`) or older than the log reaches (`Rejected::Stale`).
2. Admits the batch, command by command (`Rejected::Refused`): only the core's own commands (no plugin or unknown ones), params
   that are a JSON object, nothing that replaces the project, saves, undoes or redoes, nothing that works on Edit Group's
   state (`cowork::ON_HOST`), nothing that names or touches a file (the same rule as a dry run, `dry_run_refuses`), and in a
   script no reference among the top-level params of a command that may touch a file. Folder replicas additionally
   admit the portable file reads described under Shared files. The scratch session checks the paths again after
   resolving any script references.
3. Replays the batch on a scratch session that adopted a copy of the **head** (never the base), as one transaction, with
   the submitting author and the phase and option the agent makes things in (`MadeIn`). A failing command, or a panic,
   ends here (`Rejected::Invalid`). When the base is behind the head, `Invalid` lists the batches taken since, so the
   agent can tell its own mistake from a stale view (for example, a wall someone else deleted).
4. Works out what the replay changed with `Model::diff` against the head: the element ids whose element or GUID differs,
   turned into GUIDs (both GUIDs when an element got a new one), and whether anything besides the elements changed.
   Nothing changed: accepted at the current version, with no new version and no log entry.
5. Ownership: when anything is borrowed (`Central::borrow`), the borrows fill the scratch session's `Session::held`, the map a
   Co-Work lease fills, and Co-Work's own rule (`cowork::leased`) runs over everything the batch changed, cascade included.
   Something of someone else's is `Rejected::Held`, naming who has it. There is one ownership mechanism: a borrow is a
   lease that lasts until it is released.
6. Works out the result as a Co-Work `Delta` (`cowork::delta`, head to result) and, from it, the settings the batch
   changed, by entry (below).
7. Conflict test: for the batches taken after the base, a shared GUID, or a settings entry both changed, is a
   `Rejected::Conflict` that names those batches (version and author), the shared GUIDs and the shared settings entries.
8. Runs the full `Model::check` on the result (on top of the incremental check every command already ran).
9. Commits: the scratch model becomes the head, the version goes up by one, the log gets the entry with its delta, and the
   model is kept.

`self` changes only in step 9, so every rejection leaves the head, the version and the log as they were. `submit` takes
`&mut self`, so steps 3 to 9 are the compare-and-swap; a front end on threads wraps `Central` in a `Mutex`.

The write-set comes from the replayed result, not from the params: a command's cascade (hosted elements, rooms,
constraints, groups, curtain walls) changes elements the agent never named, and they count.

### Settings by entry

A change besides the elements is keyed by entry, so two agents meet only on the same one:

- `types/<category>/<name>` (`types/wall/Generic 200`);
- `<setting>/<entry>` for the settings that hold entries (`materials/Oak`, `library/-7`, `pinned/<guid>`, line styles,
  view templates, groups' types, parameters, print sets and the rest of `BY_ENTRY`), and Co-Work's heavy ones, which its
  delta already gives by entry (`images/...`, `families/...`);
- `links/<path>` for a linked model;
- the setting's name for one that is a single item (`units`, `phases`, `georeference`);
- `*` for another project or format, which meets everything.

Two agents making two different types, or pinning two different walls, no longer conflict; two making a type of the same
name do.

### The log holds the result

Each entry keeps the Co-Work `Delta` of its result beside the batch. A copy catches up by applying the deltas in turn
(`Central::catch_up`, which is `cowork::apply` per entry), never by replaying the commands, so a later version of BIMCraft
that would run an old command differently can't make two copies differ. The commands stay for history. `Replica` catches up
this way after a pull and after a push, and falls back to the head when an entry no longer keeps its delta.

`Accepted` carries the version made, the touched GUIDs, the settings entries, each command's real reply (the ids the head
gave) and `rebased_over`: the batches taken after the base that this batch was replayed over, which its author never saw.

### Reading what happened

- `changes_since(v)`: the log entries after `v`, oldest first (version, base, author, `MadeIn`, batch, replies, touched,
  settings entries, delta); none for a version later than the head or older than the log reaches. Agents poll this.
- A view on a sheet that a batch moves only for its drawing to stay still (`sheet::keep_still`) is nobody's edit
  (`sheet::Along`): it isn't in `touched`, never conflicts and isn't borrowed, as the head that takes the batch works it out
  again. One that someone else holds is left where it stands. A view moved by hand is an edit like any other.
- `history()`: the whole log, so each version's author is known.
- `model_at(v)` and `diff(from, to)`: a kept version's model, and what changed between two kept versions by GUID (made,
  changed, removed, and the settings entries). Something made and taken away in between is in neither list.

### Limits on memory

`Limits` (defaults `RETAIN` 256 models, `FULL` 1024 full entries, `LOG_LIMIT` 65,536 entries). Models share their
unchanged parts. Log entries older than the full ones keep only what conflict detection needs (version, base, author,
touched, settings) and drop their batch, replies and delta; a copy older than the full entries reads the head instead. Past the log limit the oldest quarter is dropped and the floor moves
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
- **Settings that are one item stay one item.** `units`, `phases`, `classification`, `georeference` and the like conflict
  as a whole. An entry name holding `/` can meet another it is not (`materials/A` and `materials/A/B`): a false conflict,
  never a missed one.
- **In-memory borrows** last until released. The shared folder also supports recovery through writer heartbeats.
- **The full check costs a pass over the model** on every submit.
- **No undo through Central.** Each version is a kept model; the scratch's undo step is dropped.
- **A number, or a string of digits, in pending params that happens to equal the id of an element the pending work made**
  is sent as a reference to it, coordinates and text values included (a text value then arrives as a number). Ids start
  at 100000, so it takes a value of exactly that id.
- **A pull past the floor** is refused while work is pending: the batches in between are gone, so the pending work cannot
  be checked against them. Drop it, or read the head and redo it.
- **Plugins** are not allowed in a batch, and a phase or option a batch sets lasts only for that batch on the authority.

## Two modes

Choose **Collaborate → Co-Work** (shortcut **CW**) in the desktop. A window uses one mode at a time.

- **Live session** hosts the project or joins another person's session by code. Everyone sees changes as they happen.
- **Central model** opens a private working copy on a shared filesystem. Each attached project has its own writer ID,
  even when two people enter the same name. The first edit to an existing element borrows it.

### Working with a central model in the desktop

1. Close family documents and finish any sketch or group edit. Enter your name and choose a trusted shared
   folder with **Browse…** or enter its full path. Avoid folders replicated by cloud sync.
2. **Create Central** publishes a snapshot of the current project, including unsaved edits, in a new or
   empty folder. The original project file stays as it was. **Open Central** opens an existing folder.
   Save any changes to the current project before opening another one.
3. Edit as usual. Another person's borrow can block an edit, including a change to a dependent element.
   A batch or script succeeds as a unit and counts as one Undo step. Only unpublished steps can be undone.
   Redo is unavailable. Save or undo pending changes before switching the phase or design option used for edits.
4. **Save** (Ctrl+S) submits pending commands, adopts the accepted model and gives back borrowed elements.
   With no pending edits, Save refreshes the copy. A rejected submission keeps your work in the window.
   If a write is uncertain, retry Save in this window. If publishing succeeded but release failed,
   Save retries the release without sending the edits again.
5. Use **CW** to see the folder, writer name, base version and number of unpublished steps.
   **Leave Central** keeps an independent copy in the window. If asked, choose **Save** to publish your
   edits or **Don't Save** to discard them. After leaving, save the copy to a separate file.

Opening a project in another tab keeps the central copy open. Each central project keeps its own edits,
undo history and borrowed elements when you switch tabs. Save acts on the active project. Closing a
central project returns any elements it still holds, even after Undo. If the folder cannot be reached to
release them, the project stays open. Leave all central projects before starting a live session.

Local autosave protects the working model like an untitled project. A recovered snapshot opens as a
standalone copy and has no central writer or pending command log. Desktop control clients, the assistant
and Python add-ins have read-only access while attached. Run shared scripts from **Manage → Run Script**.
A paste in a separate command needs the clipboard text. A script can also copy and paste in one operation.

## Central folder

The core can persist one authority in an existing directory. Call `Folder::create_at` once with a model, then
`Folder::open_at` from each process. Use `refresh` to poll and `submit_in` to publish a batch. There is no server,
network client or watcher. The CLI offers the share probe and headless MCP sessions.

Give write access only to trusted people and agents, and keep backups of the entire directory. Any writer can edit
or delete history, use another author's name, or publish a result inconsistent with its commands. The digests
catch accidental damage. They cannot authenticate a writer. Use a project directory with suitable group permissions
and inherited access rules on all its subdirectories. On Unix, staging requests group read and write access subject
to the directory ACL and process umask. Avoid cloud-sync directories, which can accept conflicting offline writes.

```text
<folder>/
  HEAD                                 replaceable JSON hint
  log/00000000000000000001.json/       one immutable entry per accepted change, in entry.json
  snapshots/00000000000000000000.bimc/ ordinary project at zero and every 100 versions, in entry.bimc
  snapshots/00000000000000000000.json/ immutable build, project digest and log anchor, in entry.json
  files/<sha256>.<extension>/          immutable imports and heavy model data, in entry.<extension>
  links/                               shared projects and linked files
  live/<writer>.json                   heartbeat counter and display name
  tmp/<writer>-<random>                staged files and folders
  tmp/probe/                           isolated trials during the probe
```

The snapshot JSON companion extends the proposed layout in [discussion #705](https://github.com/IPedrax/BIMCraft/discussions/705).
At version zero there is no log entry to identify the build or the project digest if `HEAD` is missing or torn.
The companion supplies both. At later versions it also ties the snapshot to the SHA-256 of that version's entry.
If creation stops after the version-zero `.bimc` appears but before its `.json` companion, keep the directory
intact. Retry creation with the identical project bytes and build. A different project cannot replace it.
If those bytes cannot be reproduced, retain the incomplete folder and create the project in a new directory.
A snapshot has the ordinary project format. Unload linked projects before creation because project files hold only
the paths of links. The reader uses the budgeted project parser and restores library names without migrating or
repairing current-build data. It checks each loaded snapshot once.

The folder records its layout in `HEAD`, in every snapshot record and in every log entry. Layout 2 is the one above, and
every new folder gets it. In layout 1 the names under `log/`, `snapshots/` and `files/` are the files themselves. A
folder in layout 1 goes on working and stays in layout 1. A build that only knows layout 1 refuses layout 2.

While model format 21 is in development, every client needs the same format, package version and build identifier.
The `min_app` field holds the exact build identifier for this layout. A clean Git build uses its commit. A
checkout with modified core inputs adds a fingerprint of those inputs, including new source files. An archive uses the
source fingerprint. An explicit `BIMCRAFT_BUILD_ID` overrides either source. Use this only for equivalent builds. A
mismatched hint, snapshot record or log entry stops the client.
There is no automatic upgrade. Joining checks this gate before probing or cleaning staging.

A client starts at the snapshot named by the hint, or at zero if the hint or its checkpoint is absent. It reads
consecutive versions past the hint until the first missing name. If the hint already advertises a missing version,
the client retries and then reports the gap. `BIMCRAFT_CENTRAL_WAIT_MS` sets the visibility window to 2–60 seconds
(default 10 seconds, in milliseconds). A known occupied slot gets a second window. It never fills the gap from a stale local copy. Version one
records the SHA-256 of the original project bytes in `prev`. Later entries record the hash of the preceding entry's
exact bytes. An older submission base can still recover conflict information across a checkpoint, within the
authority's log limit. Recovery reads at most 1,024 entries, with a 64 MiB history budget. Beyond either bound,
the client must pull a fresh base. The directory retains all entries. Read limits are 16 KiB for HEAD and heartbeats, 16 MiB for a snapshot companion or log
entry and 1 GiB each for packed and expanded project data.

A writer prepares a result without changing its local head. It writes the entry into a folder of its own under `tmp/`,
syncs it and renames the folder to the version's name. A rename never replaces a folder that has something in it, and
the server itself decides which of two writers got the name. The entry arrives together with the name, so nobody reads
half an entry. Only this exclusive publication commits the version. It needs no hard links, and so works on FAT and exFAT
and from a Mac over SMB. The other ways do not hold everywhere. Samba can tell writers on two machines that both
succeeded in renaming a file without replacing. Hard links are safe, but FAT, exFAT and macOS over SMB have none. An
empty file created to claim a name would block that version for good if its writer stopped there.

A rename can replace an empty folder, so a writer first checks that nothing has the name. If the entry disappears from
its folder, the version is still taken, and readers stop with an error. Layout 1 publishes by hard link and needs a
filesystem that has them.

If the server reports that the name exists or loses the reply, the writer reads the winner and checks its writer ID,
nonce and exact bytes. A different winner triggers catch-up and a fresh conflict check on the new head. If the
outcome stays unknown, `SubmitError::Unknown` identifies the version and nonce. On the same folder handle, retry
the identical request or refresh and call `take_recovered` for its accepted result. A retry republishes the original
bytes in the same slot. After restarting, inspect the recorded writer and nonce at that version before resubmitting.
An error during local staging precedes publication and is safe to retry. Rewriting `HEAD` and saving a checkpoint
are best effort after publication. A failed result check also checks the previous head to identify a pre-existing
failure by version and author.

### Borrowing elements

A lease is identified by the writer ID of the process that took it and the version that granted it. Two clients
with the same display name cannot edit or release each other's elements. A request takes all selected GUIDs or none.
Giving an empty selection to `release` gives back all of the caller's grants. Naming an unheld GUID returns an
error. After an unknown release outcome, retry with the same author and selection on the same folder handle.
The retry resolves the original release, including after a refresh, and only considers its original grants.
Deleting a borrowed element also removes its grant. Release outstanding grants before closing the session.
Closing stops the heartbeat and leaves grants in the log until another writer recovers them.

Each `lease`, `release` and `break` consumes one version and one slot in the conflict window, just like a
`commit`. These entries change no elements or settings. Readers replay them in order and restore current grants
from the snapshot companion. A kind filter returns just that kind. Writers and readers check changes against
other writers' grants, including elements changed as side effects of a command.

The first lease starts a heartbeat in `live/<writer>.json` with the writer ID, current display name and an
increasing counter. The writer publishes a first beat before taking a lease and updates it every 15 seconds.
A failed heartbeat or 45 seconds without a successful renewal is reported by `heartbeat_health`, refresh and
submission. A holder can still release grants or request the lease again to restart a stopped worker.
Closing does not wait on a stalled filesystem write.

A contender can break a lease after seeing the same counter on the same grant for five minutes by its own
monotonic clock. A consistently missing or malformed beat or a record naming the wrong writer follows the
same rule. A changed observation or a new grant restarts the full five minutes. A filesystem read error discards
only that writer's observations. A request containing one of that writer's GUIDs remains blocked. No shared
timestamp or user-specified expiry interval is needed.

An interrupted or sleeping writer may lose a lease. Its next refresh records which grants were broken, available
through `take_breaks`. Its pending edits still have their original base. An overlapping edit accepted in the
meantime causes a conflict, including when a replacement writer has already given the element back.

### Automatic borrowing for a person

Use `central::BorrowingReplica::create_at(path, author, model)` to initialize a folder and join it with
the same writer, or `open_at(path, author)` to join an existing folder. Each copy has its own writer ID.
Use `replica()` to read the working model and pending lines, and `folder()` for the last observed head and grants.
The ordinary `Replica` used by MCP still edits optimistically.

A command (`run`) or a whole `script` runs once in a local transaction. Before keeping the result the copy asks
for all existing elements that changed, including deletions, replaced GUIDs and changes to dependent elements.
For example, if someone holds a door, deleting its wall fails before the wall disappears from the working copy.
The refusal leaves the previous pending lines, results, model, phase, option and clipboard intact. A read, a no-op,
a settings-only change or work on a locally created element needs no grant. Settings still use the ordinary
conflict check at sync.

A first borrow needs access to the folder. The folder checks for overlapping commits since the copy's base,
including after a lost publication race. A grant advances the log. The copy keeps the version of the model
it actually saw. Further edits covered by its known grants can continue locally during an outage. Those edits
remain provisional. Poll `refresh()` for broken grants and check `folder().heartbeat_health()` for renewal failures.
Polling leaves pending edits on their original base. Use `reborrow()` to request their grants again.

- `undo_pending()` drops one line and retains grants. It checks any edits that become active again before
  adopting the result. `release(guids)` returns clean grants. An empty selection means all grants, so any
  outstanding change to an existing element blocks that request.
- `sync()` replays the batch on the latest head. Every existing element changed by that replay must still
  belong to the writer, including a new dependent element that the local copy never saw. A rejection keeps the
  pending work. If publication is uncertain, retry `sync()` on the same copy before editing or releasing.
- On acceptance the copy adopts the committed model and clears pending work. `Synced::accepted` records
  the commit. `Synced::release` separately reports the result of returning this writer's grants. If only
  that step failed, retry `release(&[])` without resending the edits.
- `discard()` drops pending work, takes the latest observed model and releases the grants. A release failure
  leaves the edits discarded. If a first borrow had an uncertain outcome, release resolves that log entry
  before reporting success. Retry any uncertain release with the same selection on the same copy.

### Working through MCP

Start each headless server with `bimcraft-cli mcp`. One process owns one replica and one writer ID. Use a
clean session and the same build on all machines. Create the folder with `central_create` or join an existing
one with `central_open`. Creation publishes the initial snapshot and companion together. If creation stops
before publication, retry `central_create` with the same project. After publication, `central_open` can finish
preparing the directories. Commands still use the ordinary `execute` and `script` tools. Scripts run atomically.
A local result is provisional until the authority accepts the batch. If a push has an unknown outcome, check
`central_status` and retry `central_push` from the same process. This acknowledges an edit that landed or
retries its original publication. Resolve this before changing, pulling or discarding the pending batch.

| Tool | Arguments and effect |
| --- | --- |
| `central_create` | `folder`, `author`, optional `from` project file. Create version zero in a new or empty directory and join it. Its parent must exist. |
| `central_open` | `folder` and `author`. Check the build, recover the head and join. |
| `central_status` | Compare the replica version with the latest head. Report pending lines, the state of an uncertain push, heartbeat errors, leases and broken grants. |
| `central_push` | Submit the pending lines as one batch. A rejection keeps the local work. |
| `central_pull` | Catch up and replay any pending work. If replay fails the previous copy stays intact. |
| `central_changes` | `since` and optional `kind`. List the version, author, GUIDs and settings changed after that version. |
| `central_discard` | Drop pending work and take the latest head. |
| `central_lease` | `guids`. Borrow all requested elements or report the conflicting holder. The heartbeat governs recovery, so there is no `seconds` argument. |
| `central_release` | Optional `guids`. Give back the requested grants or all of this writer's grants. |

For a conflict, inspect the other versions and the affected GUIDs before pulling. A pull can replay an edit on
a different model. Use `execute` with `undo` to remove one pending line. The replica rebuilds the remaining
lines and their references before accepting the undo. Elements created by the replay get new GUIDs. To
abandon all pending work use `central_discard`.
A central session refuses project replacement, saving, plugins and other operations that would bypass the log.
Release any outstanding grants before leaving. A client with pending work must first push or discard it.

### Shared files

An importing replica copies its inputs into a private temporary directory and records portable names as
`files/<sha256>.<extension>`. Only a push publishes these copies. A failed command, a failed script, a dry run,
undo or discard leaves no new files on the share. The original stem supplies the default display name. Co-Work
uses the same digest function for temporary storage and keeps the guest's sanitized file name.

Put shared links under `links/`, for example `links/structure.bimc`. When reloading from a different file, put
the replacement under `links/` first and pass its relative path. The same file checks apply during a dry run and
during replay. Each command streams immutable imports from the share into
private temporary copies while verifying their SHA-256 digests. Path-based readers use those same bytes.
Absolute link paths
and paths outside the allowed directories are refused. Point clouds are embedded without an external scan index.
Meshes must be self-contained. For an OBJ with material libraries or a glTF with external resources, export a
`.glb` with its buffers, materials and textures embedded.

Before publishing a log entry the authority publishes changed images, PDFs, scans, CAD drawings, families and
linked models by content. The in-memory log retains references. Catch-up verifies and restores one delta at a
time, including after a source moves. Change listings return metadata alone. A snapshot companion records the
content paths of loaded links. Each imported file and each heavy delta item is limited to 256 MiB, with up to
1 GiB of restored data per change. A rejected push or an interrupted publication can leave unused content on
the share. There is no automatic garbage collection. Keep the entire folder together when backing it up or moving it.

### Testing a share

Run `bimcraft-cli central probe FOLDER` against an existing directory on the mount each participant will use.
Joining runs the same test. Two handles in one process on one mount race 24 times to publish the same name.
Every round requires one winner and both readers must see the complete winning bytes within two seconds.
A failure refuses the join. The client's cache or local locks may settle a race before the server sees it. A pass
cannot establish cross-host exclusion or cache coherence. Test independently from each participating host.
The probe passed on Samba from Linux while entries were still published by renaming files, yet two clients on separate
mounts could both win a version.

The JSON report lists up to 1,024 staged files and folders and leftover `tmp/probe/race-*` directories, relative to
`tmp/`. The probe preserves them. Writer IDs are random per process. A joining writer can clear what it staged itself,
but will normally have a different ID after a restart. Review the report and remove what is abandoned manually only
after confirming the original process has stopped.

For each run, create an ordinary staged file under `tmp/` before invoking the CLI. Check the exit status, look
for the file in `leftovers`, confirm its bytes are unchanged and check that `tmp/probe/` is empty after the run.
The network tests with Linux 6.8 used one client container and a separate server on a private bridge. The client
mounted the share and dropped its mount privileges before starting the CLI. The other ones used real and virtual machines.

| Client and share | Probe | Writers racing for each version |
| --- | --- | --- |
| Windows 11, local NTFS, exFAT and FAT32 | Passed | Three processes, 600 versions on each disk |
| Windows 11, SMB with Samba 4.22.11 | Passed | Against a Linux machine, 5,630 versions |
| Windows 11, its own share through `\\localhost` | Passed | Two processes, 300 versions |
| macOS 27.0.1, local APFS, exFAT and FAT32 | Passed | Two processes, 900 versions on each disk |
| macOS 27.0.1, SMB with Samba 4.22.11, with and without `fruit` | Passed | Two mounts on one Mac, 290 versions. Without `fruit` also against a Linux machine, 960 versions |
| Linux 6.12, local ext4, exFAT and FAT32 | Passed | Two processes, 600 versions on each disk |
| Linux 6.12 CIFS, SMB 3.1.1 with Samba 4.22.11 | Passed | Two machines, 3,200 versions |
| Linux 6.12 NFSv3 and NFSv4.2, Linux kernel server | Passed | Two machines, 3,150 versions on each |
| Linux 6.8 CIFS, SMB 3.1.1 with Samba 4.19.5 | Passed before layout 2 | Untested |
| Linux 6.8 NFSv4.1, NFS-Ganesha 6.5 with a VFS export | Passed before layout 2 | Untested |
| A separate Windows server and NAS | Untested | Untested |

In every race each version had exactly one winner, every writer read the same whole entry, and nobody was told that it had
won a version another writer got.

The power was also cut while entries were being published. Nothing that a writer had been told was accepted was lost
or damaged on ext4, exFAT and FAT32 in the client, or on an ext4 server behind NFSv4.2 and Samba. On FAT32 this needs
the sync of the renamed folder. Without it, all 3,041 entries of one run were unreadable after the cut.

Some limits depend on the disk or the client:

- A folder on FAT32 holds about 21,800 such names, so a central model there ends at about that many versions.
- Joining takes 24 rounds of the probe. Over SMB a Mac needed 16 to 72 seconds for that.
- FAT and exFAT keep no owners or permissions, so everyone who can write to the disk can change the log.

The NFSv4.1 result used a hard mount and a filesystem-backed export on a private Docker volume. With the
in-memory MEM export the server process exited during the probe on both 4.3 and 6.5. That configuration
did not pass. The successful run applies only to the VFS export.

`central/folder/fake.rs` exercises seeded interleavings of two and three writers against the in-memory authority.
It compares complete models, IDs, settings and log entries, including after a lost reply, an interrupted writer,
a new grant of a slot to another process, torn or stale hints and a visible successor whose predecessor is hidden.
A race during the version-100 checkpoint tests replay with a hidden snapshot or companion. The workspace's
`serde_json` `float_roundtrip` feature preserves floating-point values across serialized log replay.

## Follow-ups

1. **Desktop central mode.** Add dedicated sync, reload and relinquish actions, conflict resolution and
   ownership indicators. Larger lease scopes such as a level or a workset remain open for long jobs.
2. **`bimcraft-server`:** Co-Work's host with no window (#710) running this authority, rather than a second stack. It
   still needs saving, user access and administration without a window, and a change to the rule that Co-Work never uses
   a server.

Further work after those: a read-set from `Model::check_changed`'s affected elements, a seeded GUID source so local results
equal the authority's, plugin commands and per-author undo in batches.
