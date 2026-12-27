# bimcraft-geofetch

Fetches OpenStreetMap buildings (Overpass), the map tiles of the area picker, the ground's heights (Terrain Tiles on AWS) and, when the user ticks Show a picture in the
Plant Database, a plant's picture (Wikipedia, then DuckDuckGo) for the desktop app, behind the core's `GeoSource`
hook (`bimcraft_core::geo`). The root rule lists what may reach the network: of this crate, the desktop's `main` attaches it, and the
core, the CLI and the MCP server do not depend on it (a test in `lib.rs` reads their manifests). A command a plugin or a Co-Work
guest runs never fetches; the user's tools and scripts, an agent on the control port and the assistant may ask `fetch_osm`. It depends on the core (for `Bbox`,
`GeoSource`), never the other way. What it takes from the network is hostile: a request goes only to a host and path `net::Allow`
names (HTTPS, no port or credentials, no `..` or escapes, **no query string** but the one `pictures.rs` asks DuckDuckGo's
answers with, built by `net::answer_query` from a name alone; a server of the user's own is added by name and only
if it is https with a host name), a redirect is followed by hand under the same rule, a reply is read to an exact cap, a PNG is
decoded under limits after its header is checked, and what is kept on disk is checked again when it is read. The write-up is
[geofetch](../../docs/areas/geofetch.md); the modules are below.

- The network stays behind `net::Net` (`testing::Fake` for a table of answers; `net::Ureq::loopback` against a server on this
  machine). **No test touches a real service**, and the sandbox cannot reach them: `examples/fetch.rs` (buildings) is how a person tries them.
- Credits are part of the data: `GeoSource::attribution`, and `fetch_osm` puts it in its reply. Read OpenStreetMap's own terms (the
  ODbL, the tile usage policy) before shipping.
- What a server says is hostile, and is still the best clue: an error status keeps its number and carries a short reason made of the
  first bytes of its page (`net::reason`, one line of plain text), so a 400 names the parameter it did not like.
- Time is injected (`Cache::with_clock`, `Overpass::with_pause`), so no test waits or depends on the date.
- `cargo test -p bimcraft-geofetch` runs in a few seconds.

## Modules

`net.rs` HTTPS to named hosts, `cache.rs`, `overpass.rs`, `tiles.rs` (the picker's map), `heights.rs` (the ground's heights, Terrarium PNGs), `pictures.rs` (a plant's picture by its
botanical name: Wikipedia's page summary, else DuckDuckGo's Instant Answer; a JPEG or PNG read under caps, brought down to 512 px,
kept a month, never put in a project), `testing.rs` (a fake network).
