# The plant library's collector

`collect.py` makes `crates/core/data/plants/library.json.gz`, the plant library BIMCraft ships, from open sources. It is
a developer's tool: it is never shipped, the cargo build never runs it, and BIMCraft itself never reaches these sources.
It needs Python 3.9 or later and nothing else.

```sh
python3 -I tools/plants/collect.py --fetch    # download the sources into tools/plants/.cache/ (git-ignored)
python3 -I tools/plants/collect.py --build    # make the library from the cache alone, offline
```

- `--fetch` asks each host once a second at most, keeps every answer in the cache, and picks up where it stopped: run
  it again after a dropped connection. It sends the collector's name and the project's repository as its user agent.
  About 1 GB, nearly half of it GBIF's backbone. Where USDA's service answers, its plants are read one by one, which takes
  longest.
- `--build` reads only the cache and `usda.json.gz`, so a rebuild is the same wherever it is run. It takes about two
  minutes, and writes:
  - `crates/core/data/plants/library.json.gz`, the library;
  - `crates/core/data/plants/SOURCES.md`, each source, what its licence says and what was taken from it, how each height,
    spread and age is derived, and the sources read and not used, with why;
  - `tools/plants/REPORT.md`, what came of it: the counts by habit, region and field, the names by language, the
    conflicts between sources, and what was left out with why.
- `usda.json.gz` is what USDA PLANTS gave (collected on the day it names), with what was left out of it: its service does
  not always answer, and the library's first plants must not depend on that. Where `--fetch` found it answering, `--build`
  reads the cache instead and writes this file anew.

Commit the collector and what it writes, never the cache. `NOTICE`, at the repository's root, credits the sources that
ask for it, and is written by hand: a new source adds its lines there.

## Which plants

1. Every plant of USDA PLANTS with a mature height, a habit and an accepted name. They came first, and none is renamed or
   dropped: a plant's GUID is made of its name. Where USDA's name is another species by Kew's checklist (`whose_values`),
   the entry stays and everything of USDA's in it goes: it is made anew from the other sources, with no height where none
   gives one.
2. Of the plants another source gives a height of, those gardens grow: 20 living specimens or more by GBIF, a species with
   an accepted name and a habit. Where a region has fewer than 200 plants by that, its most held, down to 5 specimens.

The numbers are constants at the head of the collector's second part, each with why.

## Sources

Open licences only (public domain, CC0, CC BY or as free). `SOURCES.md` has each one's licence as it was read. USDA's
word on a height is kept over any other's; the others' is logged where it is far from it.

- **Names, habits, ranges:** Kew's World Checklist of Vascular Plants, GBIF's Backbone Taxonomy and its counts of living
  specimens, Wikidata.
- **Heights:** USDA PLANTS; AusTraits, UkrTrait, BROT and Dantas and Pausas (what floras say); PalmTraits (stems); Tallo
  and Berlin's tree register (trees measured).
- **Spreads and years to maturity:** the Urban Tree Database, Berlin's tree register, Tallo: trees measured one by one. No
  open source found gives them for plants that are no trees.

Not to be used, however reachable: the Royal Horticultural Society, Missouri Botanical Garden's Plant Finder, Plants For
A Future, Dave's Garden, nurseries' catalogues, Wikipedia's text, anything behind a login, anything share-alike or for
non-commercial use only. Facts from an allowed source are fine; no prose is copied.

## Rules

- **Never invent a value.** A field no source gives is null, and every other names its source in the entry's `sources`.
  What is turned into the library's words (USDA's habits, colours, months, light) is turned by the tables in
  `collect.py`, each with a comment saying what it rests on; what is worked out of many measures is worked out by the
  rules SOURCES.md writes down.
- `plants::check` in the core holds the file to that, and to ranges in order and in bounds; `the_plant_library_is_valid`
  and its neighbours in `crates/core/src/plants.rs` run it.

## Changing it

A new source is a function that fetches into the cache, a key in the library's `licences`, a section of `SOURCES.md`, and
its place in the order a field is taken in. Check its licence page first and write down what it says. Then run the
core's tests: `the_plant_library_is_valid` holds the library to its own rules, and `spot_checks_hold` to a few plants
everyone knows.
