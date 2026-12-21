# The plant library's collector

`collect.py` makes `crates/core/data/plants/library.json.gz`, the plant library BIMCraft ships, from open sources. It is
a developer's tool: it is never shipped, the cargo build never runs it, and BIMCraft itself never reaches these sources.
It needs Python 3.9 or later and nothing else.

```sh
python3 tools/plants/collect.py --fetch    # download the sources into tools/plants/.cache/ (git-ignored)
python3 tools/plants/collect.py --build    # make the library from the cache alone, offline
```

- `--fetch` asks each host no faster than its limits, keeps every answer in the cache, and picks up where it stopped: run
  it again after a dropped connection. It sends the collector's name and the project's repository as its user agent.
  About 240 MB and half an hour.
- `--build` reads only the cache, so a rebuild is the same wherever it is run. It writes:
  - `crates/core/data/plants/library.json.gz`, the library;
  - `crates/core/data/plants/SOURCES.md`, each source, what its licence says and what was taken from it;
  - `tools/plants/REPORT.md`, what came of it: the counts by habit, region and field, the names by language, the
    conflicts between sources, and each plant left out with why.

Commit the collector and what it writes, never the cache.

## Sources

Open licences only: USDA PLANTS (the characteristics: height, growth rate, moisture, shade, cold, soil, pH, colours,
bloom), Kew's World Checklist of Vascular Plants (life form, native range), GBIF's Backbone Taxonomy (accepted names; and
how many living specimens gardens hold, for a plant's popularity) and Wikidata (common names in every language, uses).
`SOURCES.md` has each one's licence as it was read.

Not to be used, however reachable: the Royal Horticultural Society, Missouri Botanical Garden's Plant Finder, Plants For
A Future, Dave's Garden, nurseries' catalogues, Wikipedia's text, anything behind a login. Facts from an allowed source
are fine; no prose is copied.

## What is this project's own

The sources' words are turned into the library's by the tables at the top of `collect.py` (a habit, the months of a
bloom period, a colour to draw in, the light a plant bears), each with what it rests on. A value no source gives is left
none: nothing is guessed, and `REPORT.md` shows how much of each field there is.

## Changing it

A new source is a function that fetches into the cache, a key in the library's `licences`, a section of `SOURCES.md`, and
its place in the order a field is taken in. Check its licence page first and write down what it says. Then run the
core's tests: `the_plant_library_is_valid` holds the library to its own rules, and `spot_checks_hold` to a few plants
everyone knows.
