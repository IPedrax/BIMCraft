# bimcraft-cowork

Co-Work's transport: a host's window and its guests over TCP, everything encrypted under the join code, and hosts found on the
LAN. It carries JSON messages (each an object with an `op`) and knows nothing of what they say; the desktop builds and reads
them. The design is in [COWORK-PLAN.md](../../COWORK-PLAN.md), what is built in [Co-Work](../../docs/areas/cowork.md). Only the
desktop depends on it (`network_offenders` in `crates/update` reads every manifest).

It talks only to peers the user chose, by a code or an address, never to a server, and what comes in is hostile:

- **The handshake is Noise `NNpsk0_25519_ChaChaPoly_SHA256`** (`noise.rs`), written on `ring`, with the code's key mixed in
  first. `the_handshake_is_noise_nnpsk0_as_the_published_vectors_say` holds it to cacophony's vector for that protocol byte for
  byte (fixed ephemeral keys through `ring::test::rand::FixedSliceRandom`); a change to it keeps that test passing, or it is no
  longer Noise. Don't change the protocol name, the prologue or the order of the tokens.
- **Every length is checked before anything is read** (`wire.rs`): a handshake message at most 1 KB, a frame at most
  `MAX_FRAME`. A host's message longer than a frame (a big whole model) goes in parts, the first saying the whole's length; only
  a guest reads parts, held to the memory its machine has free (the core's `memory.rs`), and a host refuses them (issue #438).
  A message is packed (deflated) once when it's queued, and every writer only splits and seals what it shares. A welcome is the
  same for everyone who joins on one model (each is told `you` first), made once a pass and held to the host's budget, as a
  resync's whole model is, so a host never runs out sending its project. A frame that fails to open, isn't JSON or has no `op` ends the connection.
- **A host's big message goes in the background** (`wire::writer`, slice 10): longer than a frame or 1 MB, its start
  (`BG_START`, its number and length) goes in order and its parts (`BG_PART`) between the live messages; a guest gathers them
  (`wire::read_host`, at most `MAX_GATHERING` at once, each held to its budget) and its reader says when one begins, how far
  it has got and that it is in (`parts coming`, `parts progress`, `parts done`). A guest's writer never does (a host reads
  whole frames only). Keep `BG_START` in order with what is live: a guest knows from it that what comes next may be after it.
- **A guest is dropped** when it floods (`MAX_RATE` messages a second), falls silent for `Timing::silence`, or stops taking what
  it is sent (`QUEUE`). An address that gets the code wrong `LOCKOUT_AFTER` times waits `Timing::lockout`. At most
  `MAX_GUESTS` are in, and `MAX_PENDING` in their handshake.
- **Each side pings** when it has said nothing for `Timing::ping`, so silence means a broken line; a guest tells a host that
  said `ended` (`GuestEvent::Ended`) from one that vanished (`GuestEvent::Lost`).
- **A knock** (`knock.rs`) is the same handshake under a public key, then a commitment, two nonces and six digits both people
  compare: keep the guest's commitment before the host's nonce, or someone in between can search for digits that agree.
- **The host's threads never wait for the window.** Presence is relayed by the guest's own thread, as the latest of each sender
  (`wire::Latest`: one place in a queue a sender, never one a move), and every event calls the
  `Wake` the window gave, its `request_repaint`, so a minimised window answers too.

- **`live.rs` is the session on the core's `Session`** (the crate depends on `bimcraft-core`; the core never on it): the host's
  (`Hosting`) and a guest's (`Joined`), which the window pumps, and the others each keeps (`Other`, with their `Presence`). A new kind of message (the chat) is answered there, and
  tested in `live_tests.rs`, which runs a host's session on a thread and a guest's on the test's, with no window.

Tests run on this machine's address only, with short `Timing`s (`tests::quick`), and take a few seconds:
`cargo test -p bimcraft-cowork`. A test against a window that hosts uses the default `Timing`, as the window does: a guest that
expects pings sooner than the host sends them takes the line for broken.

## Module map

`code.rs` the join code; `noise.rs` the handshake and the ciphers; `wire.rs` frames and the writer thread; `host.rs` and `guest.rs` the two sides; `discovery.rs` finding hosts on the LAN; `knock.rs` asking to join without the code, by six digits both compare; `live.rs` a session on a `Session`, the host's and a guest's, which the window pumps.
