#!/usr/bin/env python3
"""The plant library's collector: `crates/core/data/plants/library.json.gz` built from open sources.

    python3 -I tools/plants/collect.py --fetch    downloads into tools/plants/.cache/ (git-ignored)
    python3 -I tools/plants/collect.py --build    makes the library from the cache and usda.json.gz alone, offline

A dev tool: never shipped, no part of the cargo build. Every value in the library comes from a source named in
its `sources`, or is worked out of measures by a rule SOURCES.md writes down; a field no source gives stays null. See
README.md here and crates/core/data/plants/SOURCES.md.
"""

import argparse
import csv
import datetime
import glob
import gzip
import hashlib
import io
import json
import math
import os
import re
import statistics
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import http.client
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
CACHE = os.path.join(HERE, ".cache")
DATA = os.path.normpath(os.path.join(HERE, "..", "..", "crates", "core", "data", "plants"))
# A generic client name and the project's repository, never a person or an address.
AGENT = "BIMCraft-plant-library-collector/1.0 (+https://github.com/IPedrax/BIMCraft)"

USDA = "https://plantsservices.sc.egov.usda.gov/api/"
GBIF = "https://api.gbif.org/v1/"
WIKIDATA_SPARQL = "https://query.wikidata.org/sparql"
WIKIDATA_API = "https://www.wikidata.org/w/api.php"
WCVP = "https://sftp.kew.org/pub/data-repositories/WCVP/wcvp.zip"

# The languages the app is translated to, which every entry's common names are counted in.
APP_LANGUAGES = ["en", "cs", "de", "es", "fr", "it", "nl", "pl", "pt", "tr", "vi", "zh", "zh-tw"]

# The sources of the world's plants (heights, crowns and ages), each as SOURCES.md says.
ZENODO = "https://zenodo.org/api/records/"
FILES = [
    # name in the cache, where it is
    ("austraits/austraits.zip", ZENODO + "24543275/files/austraits-8.0.0.zip/content"),
    ("ukrtrait/literature.csv", ZENODO + "10607076/files/database-literature-traits.csv/content"),
    ("brot/BROT2_dat.csv", "https://ndownloader.figshare.com/files/11194784"),
    ("dantas/final_dataset.csv", ZENODO + "4968442/files/final_dataset.csv/content"),
    ("palms/PalmTraits_1.0.txt", ZENODO + "4979621/files/PalmTraits_1.0.txt/content"),
    ("tallo/Tallo.csv", ZENODO + "6637599/files/Tallo.csv/content"),
    # The Forest Service's own archive answers no program (403); this is the Internet Archive's copy of its file.
    ("utd/RDS-2016-0005.zip", "https://web.archive.org/web/20250404070330id_/https://www.fs.usda.gov/rds/archive/products/RDS-2016-0005/RDS-2016-0005.zip"),
    ("backbone/simple.txt.gz", "https://hosted-datasets.gbif.org/datasets/backbone/current/simple.txt.gz"),
]
BERLIN = "https://gdi.berlin.de/services/wfs/baumbestand"

LAST = {}


def get(url, name, pause, data=None, headers=None, binary=False, tries=8):
    """`url`'s body, from the cache when it is there; else fetched, no faster than one request a `pause` seconds a host,
    with a backoff on failure, and kept."""
    path = os.path.join(CACHE, name)
    if os.path.exists(path):
        with open(path, "rb") as f:
            raw = f.read()
        return raw if binary else raw.decode("utf-8")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    host = urllib.parse.urlparse(url).netloc
    for attempt in range(tries):
        wait = LAST.get(host, 0) + pause - time.time()
        if wait > 0:
            time.sleep(wait)
        LAST[host] = time.time()
        req = urllib.request.Request(url, data=data, headers={"User-Agent": AGENT, **(headers or {})})
        try:
            with urllib.request.urlopen(req, timeout=180) as r:
                raw = r.read()
            with open(path + ".part", "wb") as f:
                f.write(raw)
            os.replace(path + ".part", path)
            return raw if binary else raw.decode("utf-8")
        except (OSError, http.client.HTTPException) as e:  # URLError, socket.timeout and a dropped connection are all OSError
            code = getattr(e, "code", None)
            if code == 404:
                with open(path, "wb") as f:
                    f.write(b"null")
                return b"null" if binary else "null"
            time.sleep(min(60, 2 ** attempt * 3))
            last = e
    raise SystemExit(f"{url}: {last}")


def download(url, name, tries=8):
    """A large file into the cache, going on from where a dropped connection left it."""
    path = os.path.join(CACHE, name)
    if os.path.exists(path):
        return
    os.makedirs(os.path.dirname(path), exist_ok=True)
    part = path + ".part"
    for attempt in range(tries):
        have = os.path.getsize(part) if os.path.exists(part) else 0
        headers = {"User-Agent": AGENT, **({"Range": f"bytes={have}-"} if have else {})}
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=180) as r:
                goes_on = have and r.status == 206
                want = (have if goes_on else 0) + int(r.headers.get("Content-Length") or 0)
                with open(part, "ab" if goes_on else "wb") as f:
                    while True:
                        block = r.read(1 << 20)
                        if not block:
                            break
                        f.write(block)
            if os.path.getsize(part) < want:
                raise OSError("the connection was dropped")
            os.replace(part, path)
            print(f"  {name}: {os.path.getsize(path):,} bytes", flush=True)
            return
        except (OSError, http.client.HTTPException) as e:
            last = e
            time.sleep(min(60, 2 ** attempt * 3))
    raise SystemExit(f"{url}: {last}")


def cached(name, default="null"):
    """What the cache holds under `name`, as text; `default` when the fetch kept nothing there."""
    path = os.path.join(CACHE, name)
    if not os.path.exists(path):
        return default
    with open(path, "rb") as f:
        return f.read().decode("utf-8")


def plain(name):
    """A scientific name as USDA writes it, without its markup."""
    return re.sub(r"<[^>]+>", "", name or "").strip()


# ---------------------------------------------------------------- fetch


def fetch():
    os.makedirs(CACHE, exist_ok=True)
    stamp = os.path.join(CACHE, "fetched.txt")
    if not os.path.exists(stamp):
        with open(stamp, "w") as f:
            f.write(datetime.date.today().isoformat())
    if usda_answers():
        fetch_usda()
    else:
        print("USDA PLANTS does not answer: --build keeps the plants the library has from it", flush=True)
    print("WCVP: the archive (88 MB)", flush=True)
    download(WCVP, "wcvp/wcvp.zip")
    fetch_world()
    print("fetched", flush=True)


def usda_answers():
    """Whether USDA's service answers, or its list is in the cache already."""
    if os.path.exists(os.path.join(CACHE, "usda", "list.json")):
        return True
    try:
        req = urllib.request.Request(USDA + "characteristicSearchResults", headers={"User-Agent": AGENT})
        with urllib.request.urlopen(req, timeout=60) as r:
            return r.status == 200
    except (OSError, http.client.HTTPException):
        return False


def fetch_usda():
    """USDA PLANTS: every plant with characteristics, then each one's; and what GBIF and Wikidata say of those plants."""
    plants = json.loads(get(USDA + "characteristicSearchResults", "usda/list.json", 1.0))
    print(f"USDA: {len(plants)} plants with characteristics", flush=True)
    for i, p in enumerate(plants):
        get(USDA + f"PlantCharacteristics/{p['id']}", f"usda/c{p['id']}.json", 1.0)
        if i % 200 == 0:
            print(f"  USDA characteristics {i}/{len(plants)}", flush=True)
    names = sorted({p["scientificNameWithoutAuthor"] for p in plants if p.get("scientificNameWithoutAuthor")})
    # GBIF: each name matched to the backbone, then how many living specimens (botanic gardens) of its species.
    keys = {}
    for i, n in enumerate(names):
        q = urllib.parse.urlencode({"name": n, "kingdom": "Plantae", "strict": "false"})
        m = json.loads(get(GBIF + "species/match?" + q, f"gbif/m-{slug(n)}.json", 1.0))
        k = (m or {}).get("acceptedUsageKey") or (m or {}).get("speciesKey") or (m or {}).get("usageKey")
        if k and (m.get("rank") in ("SPECIES", "SUBSPECIES", "VARIETY", "FORM")):
            keys[n] = k
        if i % 300 == 0:
            print(f"  GBIF match {i}/{len(names)}", flush=True)
    for i, k in enumerate(sorted(set(keys.values()))):
        q = urllib.parse.urlencode({"taxonKey": k, "basisOfRecord": "LIVING_SPECIMEN"})
        get(GBIF + "occurrence/count?" + q, f"gbif/l{k}.json", 1.0)
        if i % 300 == 0:
            print(f"  GBIF living specimens {i}/{len(set(keys.values()))}", flush=True)
    # Wikidata: the item of each GBIF taxon (P846), then its labels, common names, uses, POWO id and sitelinks.
    ids = sorted(set(keys.values()))
    items = {}
    for i in range(0, len(ids), 250):
        values = " ".join(f'"{k}"' for k in ids[i : i + 250])
        query = f"SELECT ?item ?gbif WHERE {{ VALUES ?gbif {{ {values} }} ?item wdt:P846 ?gbif . }}"
        url = WIKIDATA_SPARQL + "?" + urllib.parse.urlencode({"query": query, "format": "json"})
        rows = json.loads(get(url, f"wikidata/q{i}.json", 1.1))["results"]["bindings"]
        for r in rows:
            items.setdefault(r["gbif"]["value"], r["item"]["value"].rsplit("/", 1)[-1])
        print(f"  Wikidata items {i}/{len(ids)}", flush=True)
    qids = sorted(set(items.values()))
    for i in range(0, len(qids), 50):
        q = urllib.parse.urlencode({
            "action": "wbgetentities", "ids": "|".join(qids[i : i + 50]), "props": "labels|claims|sitelinks", "format": "json",
        })
        get(WIKIDATA_API + "?" + q, f"wikidata/e{i}.json", 1.1)
        if i % 500 == 0:
            print(f"  Wikidata entities {i}/{len(qids)}", flush=True)
    with open(os.path.join(CACHE, "wikidata", "items.json"), "w") as f:
        json.dump(items, f)
    # What the uses' items are called, so the mapping to the library's uses is by name and written down.
    uses = set()
    for i in range(0, len(qids), 50):
        for e in json.loads(cached(f"wikidata/e{i}.json", '{"entities": {}}'))["entities"].values():
            for c in e.get("claims", {}).get("P366", []):
                v = c.get("mainsnak", {}).get("datavalue", {}).get("value", {})
                if v.get("id"):
                    uses.add(v["id"])
    uses = sorted(uses)
    for i in range(0, len(uses), 50):
        q = urllib.parse.urlencode({
            "action": "wbgetentities", "ids": "|".join(uses[i : i + 50]), "props": "labels", "languages": "en", "format": "json",
        })
        get(WIKIDATA_API + "?" + q, f"wikidata/u{i}.json", 1.1)


def fetch_world():
    """The heights, crowns and ages of the world's plants, how many living specimens gardens hold of each, and then, of
    the plants chosen from those ([`choose`]), what Wikidata says."""
    for name, url in FILES:
        download(url, name)
    # Berlin's trees, by pages of its own service: only the columns read here.
    for layer in ("strassenbaeume", "anlagenbaeume"):
        start = 0
        while True:
            q = urllib.parse.urlencode({
                "service": "WFS", "version": "2.0.0", "request": "GetFeature", "typeNames": "baumbestand:" + layer,
                "propertyName": "art_bot,pflanzjahr,standalter,kronedurch,stammumfg,baumhoehe", "sortBy": "gisid",
                "count": BERLIN_PAGE, "startIndex": start, "outputFormat": "csv",
            })
            rows = get(BERLIN + "?" + q, f"berlin/{layer}-{start}.csv", 1.0).count("\n") - 1
            if rows < BERLIN_PAGE:
                break
            start += BERLIN_PAGE
    # GBIF's living specimens, counted by species, an order at a time (it lists 11,000 of one question at most).
    ask = GBIF + "occurrence/search?basisOfRecord=LIVING_SPECIMEN&limit=0&facetLimit=1000&"
    orders = json.loads(get(ask + "taxonKey=6&facet=orderKey", "gbif/living-orders.json", 1.0))["facets"][0]["counts"]
    for order in orders:
        for start in range(0, 11000, 1000):
            q = f"taxonKey={order['name']}&facet=speciesKey&facetOffset={start}&facetMincount=2"
            facets = json.loads(get(ask + q, f"gbif/living/{order['name']}-{start}.json", 1.0))["facets"]
            if not facets or len(facets[0]["counts"]) < 1000:
                break
    base = base_entries()[0]
    w, _, _, _, anew = put_right(base)
    chosen = choose(w, base)[0]
    ids = sorted({str(c["gbif"]) for c in chosen if c["gbif"]} | {str(made["ids"]["gbif"]) for _, made in anew.values() if made["ids"].get("gbif")})
    print(f"  Wikidata: {len(ids)} plants chosen", flush=True)
    items = {}
    for part in chunks(ids, 250):
        values = " ".join(f'"{k}"' for k in part)
        query = f"SELECT ?item ?gbif WHERE {{ VALUES ?gbif {{ {values} }} ?item wdt:P846 ?gbif . }}"
        url = WIKIDATA_SPARQL + "?" + urllib.parse.urlencode({"query": query, "format": "json"})
        for r in json.loads(get(url, f"wikidata/world/q-{tag(part)}.json", 1.1))["results"]["bindings"]:
            items.setdefault(r["gbif"]["value"], r["item"]["value"].rsplit("/", 1)[-1])
    uses = set()
    for part in chunks(sorted(set(items.values())), 50):
        q = urllib.parse.urlencode({"action": "wbgetentities", "ids": "|".join(part), "props": "labels|claims|sitelinks", "format": "json"})
        for e in json.loads(get(WIKIDATA_API + "?" + q, f"wikidata/world/e-{tag(part)}.json", 1.1)).get("entities", {}).values():
            for c in e.get("claims", {}).get("P366", []):
                v = c.get("mainsnak", {}).get("datavalue", {}).get("value", {})
                if v.get("id"):
                    uses.add(v["id"])
    for part in chunks(sorted(uses), 50):
        q = urllib.parse.urlencode({"action": "wbgetentities", "ids": "|".join(part), "props": "labels", "languages": "en", "format": "json"})
        get(WIKIDATA_API + "?" + q, f"wikidata/world/u-{tag(part)}.json", 1.1)
    with open(os.path.join(CACHE, "wikidata", "world", "items.json"), "w") as f:
        json.dump(items, f)


def chunks(items, size):
    return [items[i : i + size] for i in range(0, len(items), size)]


def tag(items):
    """A name for the answer to a question about `items`: another list of them is another question."""
    return hashlib.sha1("|".join(items).encode()).hexdigest()[:16]


def slug(text):
    return re.sub(r"[^A-Za-z0-9]+", "_", text).strip("_")[:120]


# ---------------------------------------------------------------- the mapping tables (written down in SOURCES.md)

# USDA "Growth Habit" (a profile's, the first that fits) and "Shape and Orientation" to the library's habit.
SHAPES = {
    "Columnar": "tree_columnar", "Conical": "tree_conical", "Oval": "tree_oval", "Rounded": "tree_round",
    "Vase": "tree_spreading", "Irregular": "tree_spreading", "Erect": "tree_oval", "Semi-Erect": "tree_spreading",
    "Climbing": "climber", "Decumbent": "tree_spreading", "Prostrate": "tree_spreading",
}
HABITS = {
    "Tree": "tree", "Shrub": "shrub", "Subshrub": "shrub_dwarf", "Vine": "climber", "Forb/herb": "perennial",
    "Graminoid": "grass", "Lichenous": None, "Nonvascular": None,
}
LEAF = {"Yes": "evergreen", "No": "deciduous"}
RATE = {"Slow": "slow", "Moderate": "moderate", "Rapid": "fast"}
WATER = {"Low": "low", "Medium": "moderate", "High": "high"}
# USDA "Shade Tolerance". Its pages say Tolerant, Intermediate, Intolerant; its service says Low, Medium, High, and read
# against trees whose tolerance foresters agree on, Low is the tolerant end: sugar maple, American beech, eastern hemlock,
# Pacific silver fir and flowering dogwood are Low; quaking aspen, paper birch, jack pine, tamarack and ponderosa pine
# are High; white oak is Medium. So the service's word is the light a plant needs, and is read so here.
SHADE = {
    "Intolerant": ["full_sun"], "Intermediate": ["full_sun", "part_shade"], "Tolerant": ["full_sun", "part_shade", "shade"],
    "High": ["full_sun"], "Medium": ["full_sun", "part_shade"], "Low": ["full_sun", "part_shade", "shade"],
}
SOIL = {"Adapted to Coarse Textured Soils": "sand", "Adapted to Medium Textured Soils": "loam", "Adapted to Fine Textured Soils": "clay"}
# USDA "Bloom Period", by the calendar of the northern hemisphere, which its plants are described in.
BLOOM = {
    "Early Spring": [3], "Mid Spring": [4], "Late Spring": [5], "Spring": [3, 4, 5], "Early Summer": [6], "Mid Summer": [7],
    "Late Summer": [8], "Summer": [6, 7, 8], "Fall": [9, 10, 11], "Winter": [12, 1, 2], "Late Winter": [2],
    "Indeterminate": None,
}
# USDA's colour words as colours to draw in: BIMCraft's own table, the word being the source's.
COLORS = {
    "Green": "#4f7f3a", "Dark Green": "#2f5a2a", "Yellow-Green": "#9ab040", "Gray-Green": "#8a9a80", "White-Gray": "#c9cdc4",
    "Red": "#b03a30", "Blue": "#4a6fb0", "Brown": "#7a5a3c", "Orange": "#d98030", "Purple": "#7a4a9a", "White": "#f2f2ec",
    "Yellow": "#e0c83c", "Black": "#2a2a2a",
}
# Wikidata "has use" items, by their English label, to the library's uses.
USES = {
    "ornamental plant": "ornamental", "ornamental tree": "ornamental", "houseplant": "ornamental", "garden plant": "ornamental",
    "food": "edible", "food plant": "edible", "vegetable": "vegetable", "fruit": "edible_fruit", "edible fruit": "edible_fruit",
    "herb": "herb", "culinary herb": "herb", "spice": "herb", "medicinal plant": "medicinal", "hedge": "hedge",
    "street tree": "street_tree", "timber": "timber", "lumber": "timber", "wood": "timber", "fodder": "fodder",
    "forage": "fodder", "green manure": "green_manure", "ground cover": "groundcover", "groundcover": "groundcover",
    "bonsai": "ornamental", "windbreak": "screen", "shade tree": "ornamental", "crop": "edible", "nut": "edible_fruit",
}
# TDWG level-1 continents as WCVP writes them, to the names the library uses.
CONTINENTS = {
    "EUROPE": "Europe", "AFRICA": "Africa", "ASIA-TEMPERATE": "Temperate Asia", "ASIA-TROPICAL": "Tropical Asia",
    "AUSTRALASIA": "Australasia", "PACIFIC": "Pacific", "NORTHERN AMERICA": "Northern America",
    "SOUTHERN AMERICA": "Southern America", "ANTARCTIC": "Antarctic",
}
# The USDA Plant Hardiness Zones (2012 map's definition): each zone 10 °F wide, zone 1 from -60 °F.
ZONE_FLOOR_F = -60.0
ZONE_STEP_F = 10.0


def read_usda():
    plants = json.loads(cached("usda/list.json", "[]"))
    out = []
    for p in plants:
        rows = json.loads(cached(f"usda/c{p['id']}.json")) or []
        # A species' own characteristics, not a cultivar's.
        c = {r["PlantCharacteristicName"]: r["PlantCharacteristicValue"] for r in rows if not r.get("CultivarName")}
        out.append((p, c))
    return out


def wcvp_readme():
    """What the WCVP archive's own README says of it: its licence's address, its version and the day it was extracted."""
    said = {"licence": None, "version": None, "extracted": None}
    try:
        with zipfile.ZipFile(os.path.join(CACHE, "wcvp", "wcvp.zip")) as z:
            readme = next((n for n in z.namelist() if os.path.basename(n).lower().startswith("readme") and n.lower().endswith(".xlsx")), None)
            if not readme:
                return said
            with zipfile.ZipFile(io.BytesIO(z.read(readme))) as x:
                text = x.read("xl/sharedStrings.xml").decode("utf-8", "replace")
    except (OSError, KeyError, zipfile.BadZipFile):
        return said
    for cell in re.findall(r"<si>(.*?)</si>", text, flags=re.S):
        cell = re.sub(r"<[^>]+>", "", cell).strip()
        if cell.startswith("http") and "creativecommons.org/licenses" in cell:
            said["licence"] = cell
        elif cell.lower().startswith("version"):
            said["version"] = cell.split(None, 1)[-1].strip('"” “')
        elif cell.lower().startswith("extracted"):
            said["extracted"] = cell.split(":", 1)[-1].strip()
    return said


def wcvp_licence():
    """The WCVP's line of the library's licences, by its own README."""
    said = wcvp_readme()
    address = said["licence"] or "(its README names no licence: look before shipping)"
    name = {"http://creativecommons.org/licenses/by/3.0": "CC BY 3.0", "http://creativecommons.org/licenses/by/4.0": "CC BY 4.0"}.get(address.rstrip("/"), address)
    version = f", version {said['version']}" if said["version"] else ""
    extracted = f" (extracted {said['extracted']})" if said["extracted"] else ""
    return f"WCVP: The World Checklist of Vascular Plants{version}{extracted}, Royal Botanic Gardens, Kew. {name}."


def read_wcvp(wanted):
    """Of the names `wanted`: each one's family, life form and where it is native, by TDWG continent and region."""
    path = os.path.join(CACHE, "wcvp", "wcvp.zip")
    names, by_id = {}, {}
    with zipfile.ZipFile(path) as z:
        members = {os.path.basename(n): n for n in z.namelist()}
        with z.open(members["wcvp_names.csv"]) as f:
            for row in csv.DictReader(io.TextIOWrapper(f, encoding="utf-8"), delimiter="|"):
                n = row.get("taxon_name", "")
                if n in wanted and row.get("taxon_status") in ("Accepted", "Synonym"):
                    accepted = row.get("accepted_plant_name_id") or row.get("plant_name_id")
                    # An accepted name before a synonym of the same spelling.
                    if n not in names or row.get("taxon_status") == "Accepted":
                        names[n] = {"id": accepted, "status": row.get("taxon_status"), "family": row.get("family"), "powo": row.get("powo_id")}
        ids = {v["id"] for v in names.values()}
        with z.open(members["wcvp_names.csv"]) as f:
            for row in csv.DictReader(io.TextIOWrapper(f, encoding="utf-8"), delimiter="|"):
                if row.get("plant_name_id") in ids:
                    by_id[row["plant_name_id"]] = {
                        "name": row.get("taxon_name"), "family": row.get("family"), "lifeform": row.get("lifeform_description"),
                        "climate": row.get("climate_description"), "powo": row.get("powo_id"), "native": set(), "regions": set(),
                    }
        with z.open(members["wcvp_distribution.csv"]) as f:
            for row in csv.DictReader(io.TextIOWrapper(f, encoding="utf-8"), delimiter="|"):
                e = by_id.get(row.get("plant_name_id"))
                if e is None or row.get("introduced") == "1" or row.get("extinct") == "1" or row.get("location_doubtful") == "1":
                    continue
                if row.get("continent"):
                    e["native"].add(row["continent"])
                if row.get("region"):
                    e["regions"].add(row["region"])
    return {n: by_id.get(v["id"]) for n, v in names.items() if by_id.get(v["id"])}


def read_wikidata(*folder):
    """What Wikidata said: the item of each GBIF key, the items, and what the uses are called. Of the USDA's plants, or of
    the world's (`world`)."""
    path = os.path.join(CACHE, "wikidata", *folder)
    items = json.load(open(os.path.join(path, "items.json")))
    entities, use_names = {}, {}
    for name in sorted(os.listdir(path)):
        if re.fullmatch(r"e(\d+|-[0-9a-f]+)\.json", name):
            entities.update(json.load(open(os.path.join(path, name))).get("entities", {}))
        elif re.fullmatch(r"u(\d+|-[0-9a-f]+)\.json", name):
            for q, e in json.load(open(os.path.join(path, name))).get("entities", {}).items():
                use_names[q] = e.get("labels", {}).get("en", {}).get("value", "")
    return items, entities, use_names


def names_and_uses(entity, use_names, known, common, sources):
    """A Wikidata item's common names, put into `common` where it has none of a language (its taxon common names, then its
    labels), with their source; its uses, and how many sites link it. `known` are the plant's botanical names: a label
    that is one of them is no common name."""
    uses, sitelinks = [], 0
    if entity:
        sitelinks = len(entity.get("sitelinks", {}))
        for claim in entity.get("claims", {}).get("P1843", []):
            v = claim.get("mainsnak", {}).get("datavalue", {}).get("value", {})
            lang, text = v.get("language"), (v.get("text") or "").strip()
            if lang and text and lang not in common:
                common[lang], sources[f"common.{lang}"] = text, "wikidata"
        for lang, label in entity.get("labels", {}).items():
            text = (label.get("value") or "").strip()
            if text and lang not in common and text.lower() not in [k.lower() for k in known]:
                common[lang], sources[f"common.{lang}"] = text, "wikidata"
        for claim in entity.get("claims", {}).get("P366", []):
            v = claim.get("mainsnak", {}).get("datavalue", {}).get("value", {})
            use = USES.get(use_names.get(v.get("id"), "").lower())
            if use and use not in uses:
                uses.append(use)
    return uses, sitelinks


def number(text):
    try:
        v = float(str(text).replace(",", ""))
        return v if math.isfinite(v) else None
    except (TypeError, ValueError):
        return None


def usda_entries():
    """The plants of USDA PLANTS, from the cache."""
    usda = read_usda()
    wanted = {p["scientificNameWithoutAuthor"] for p, _ in usda if p.get("scientificNameWithoutAuthor")}
    wcvp = read_wcvp(wanted)
    items, entities, use_names = read_wikidata()
    entries, left_out, conflicts = [], [], []
    seen = set()
    for p, c in usda:
        name = p.get("scientificNameWithoutAuthor") or ""
        why = None
        match = json.loads(cached(f"gbif/m-{slug(name)}.json")) if name else None
        accepted = bool(match) and match.get("matchType") in ("EXACT", "FUZZY") and match.get("rank") in ("SPECIES", "SUBSPECIES", "VARIETY", "FORM")
        w = wcvp.get(name)
        if not name or len(name.split()) < 2:
            why = "not a species"
        elif not accepted and not w:
            why = "no accepted name in GBIF or WCVP"
        # The accepted name: GBIF's species, else WCVP's, else the name as USDA has it.
        botanical = (match or {}).get("species") if accepted and match.get("status") != "ACCEPTED" and match.get("species") else name
        if accepted and match.get("status") == "ACCEPTED" and match.get("canonicalName"):
            botanical = match["canonicalName"]
        sources = {"botanical": "gbif" if accepted else "wcvp"}
        synonyms = [name] if botanical != name else []
        profile_habits = []  # the list's rows carry none; the shape and the height say what it is
        height_ft = number(c.get("Height, Mature (feet)"))
        if why is None and (height_ft is None or height_ft <= 0):
            why = "no mature height in any source"
        shape = c.get("Shape and Orientation")
        form = c.get("Growth Form")
        lifeform = (w or {}).get("lifeform") or ""
        family_known = ((match or {}).get("family") if accepted else None) or (w or {}).get("family") or p.get("familyName")
        habit = habit_of(shape, form, lifeform, height_ft, family_known, botanical or "")
        if why is None and habit is None:
            why = "no habit: neither a WCVP life form nor a USDA shape says what it is"
        if why is None and botanical in seen:
            why = "a second USDA row of the same accepted name"
        if why:
            left_out.append((name or p.get("symbol", "?"), why))
            continue
        seen.add(botanical)
        e = {"botanical": botanical, "synonyms": synonyms}
        family = (match or {}).get("family") if accepted else None
        for value, source in ((family, "gbif"), ((w or {}).get("family"), "wcvp"), (p.get("familyName"), "usda")):
            if value:
                if "family" in e and e["family"] != value:
                    conflicts.append((botanical, "family", e["family"], f"{source}: {value}"))
                if "family" not in e:
                    e["family"], sources["family"] = value, source
        e.setdefault("family", None)
        e["habit"] = habit
        sources["habit"] = "wcvp+usda" if lifeform else "usda"
        if habit.startswith("tree_") and not crown_told(shape):
            sources["habit"] += "+default"
        e["leaf"] = LEAF.get(c.get("Leaf Retention"))
        mm = round(height_ft * 304.8)
        e["mature_height"] = [mm, mm]
        sources["mature_height"] = "usda"
        e["mature_spread"] = None
        e["years_to_mature"] = None
        e["growth_rate"] = RATE.get(c.get("Growth Rate"))
        e["water_need"] = WATER.get(c.get("Moisture Use"))
        e["water_mm_week"] = None
        f = number(c.get("Temperature, Minimum (°F)"))
        e["min_temp_c"] = round((f - 32.0) * 5.0 / 9.0, 1) if f is not None else None
        e["hardiness_zone"] = zone(f) if f is not None else None
        e["light"] = SHADE.get(c.get("Shade Tolerance"))
        soil = [SOIL[k] for k in SOIL if c.get(k) == "Yes"]
        e["soil"] = soil or None
        lo, hi = number(c.get("pH, Minimum")), number(c.get("pH, Maximum"))
        e["ph"] = [lo, hi] if lo is not None and hi is not None and 3.0 <= lo <= hi <= 10.0 else None
        e["foliage_color"] = COLORS.get(c.get("Foliage Color"))
        conspicuous = c.get("Flower Conspicuous") == "Yes"
        e["flower_color"] = COLORS.get(c.get("Flower Color")) if conspicuous else None
        e["bloom"] = BLOOM.get(c.get("Bloom Period"))
        for k in ("leaf", "growth_rate", "water_need", "min_temp_c", "hardiness_zone", "light", "soil", "ph", "foliage_color", "flower_color", "bloom"):
            if e[k] is not None:
                sources[k] = "usda"
        # Common names: USDA's English one, then every language Wikidata has, its label and its taxon common names.
        common = {}
        if p.get("commonName"):
            common["en"], sources["common.en"] = p["commonName"], "usda"
        gbif_key = (match or {}).get("acceptedUsageKey") or (match or {}).get("speciesKey") or (match or {}).get("usageKey")
        qid = items.get(str(gbif_key)) if gbif_key else None
        uses, sitelinks = names_and_uses(entities.get(qid) if qid else None, use_names, (botanical, name), common, sources)
        e["common"] = dict(sorted(common.items()))
        e["uses"] = uses or None
        if uses:
            sources["uses"] = "wikidata"
        native = sorted({CONTINENTS[x] for x in (w or {}).get("native", ()) if x in CONTINENTS})
        e["native"] = native or None
        e["native_regions"] = sorted((w or {}).get("regions", ())) or None
        if native:
            sources["native"] = "wcvp"
            sources["native_regions"] = "wcvp"
        e["invasive"] = None
        e["toxic_pets"] = "unknown"
        living = json.loads(cached(f"gbif/l{gbif_key}.json", "0")) if gbif_key else 0
        living = living if isinstance(living, int) else 0
        e["popularity"] = round(sitelinks + math.log(living + 1.0), 2)
        sources["popularity"] = "wikidata+gbif"
        e["sources"] = dict(sorted(sources.items()))
        e["ids"] = {k: v for k, v in (("gbif", gbif_key), ("wikidata", qid), ("powo", (w or {}).get("powo")), ("usda", p.get("symbol"))) if v}
        entries.append(e)
    return entries, left_out, conflicts, len(usda)


# ---------------------------------------------------------------- the world's plants: heights, crowns and ages

# How many trees a page of Berlin's service holds.
BERLIN_PAGE = 50000
# A plant not of USDA's is taken where gardens hold this many living specimens of it, by GBIF; and, where a region has
# fewer than FLOOR plants by that, its most held down to FLOOR_LIVING.
LIVING, FLOOR, FLOOR_LIVING = 20, 200, 5
# What measured trees say of a species' mature height: this span of the percentiles of all measured, of a sample no
# smaller than SAMPLE. Trees of every age are measured, so the middle ones are half grown; REPORT.md has how each
# percentile stands to the mature height USDA gives, which is what the span was chosen by.
MATURE, SAMPLE = (0.90, 0.98), 50
# A plant's mature spread is the crowns of trees as tall as it is grown: within this share of its mature height, this many
# of them at least, the middle half of them.
WITHIN, CROWNS, MIDDLE = 0.25, 20, (0.25, 0.75)
# A sample of trees tells a mature height by itself only with this many trees of this age, where it tells ages.
OLD, OLD_TREES = 40, 50
# Years to maturity: trees by the years since they were planted, in classes this wide of this many trees at least; the
# first class half of whose trees have reached this share of the mature height.
CLASS_YEARS, CLASS_TREES, REACHED = 10, 20, 0.9
# Heights that differ by more than this, either way, are logged.
APART = 1.5
# Floras whose tallest of a plant are this many times apart do not speak of one thing (a slip of units, most often):
# nothing is taken of them. Nor of a source that has a tree, by its life form, lower than LEAST_TREE, m;
# nor of trees measured, of a plant that is none (a name mistaken).
DISAGREE, LEAST_TREE = 5.0, 3.0
# Whose word on a height is kept, after USDA's. Of a plant not native to Australasia, AusTraits tells what it grows to
# where it has gone wild, so the other floras are asked before it.
HEIGHTS = ("austraits", "ukrtrait", "brot", "dantas", "palmtraits", "tallo", "berlin")
# Growth forms, as AusTraits words them, to the words `habit_of` reads: only where WCVP has no life form.
FORMS = {
    "tree": "tree", "mallee": "tree", "shrub": "shrub", "subshrub": "subshrub", "herb": "herb", "climber": "climber",
    "climber_herbaceous": "climber", "climber_woody": "climber", "shrub tree": "shrub or tree", "tree shrub": "shrub or tree",
}
LEAF_PHENOLOGY = {"evergreen": "evergreen", "deciduous": "deciduous", "semi_deciduous": "semi_evergreen", "summer-green": "deciduous"}
MONTHS = ("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
USDA_KEPT = os.path.join(HERE, "usda.json.gz")

LICENCES = {
    "gbif": "GBIF Secretariat. GBIF Backbone Taxonomy, https://doi.org/10.15468/39omei, and counts of living specimen records, through GBIF.org. CC BY 4.0.",
    "wikidata": "Wikidata (wikidata.org). CC0 1.0.",
    "austraits": "AusTraits: a curated plant trait database for the Australian flora, version 8.0.0, https://doi.org/10.5281/zenodo.3568417. AusTraits contributors. CC BY 4.0.",
    "ukrtrait": "Vynokurov et al. (2024) Ukrainian Plant Trait Database: UkrTrait v. 1.0, https://doi.org/10.5281/zenodo.10607076. CC BY 4.0.",
    "brot": "Tavsanoglu and Pausas (2018) BROT 2.0, a functional trait database for Mediterranean Basin plants, https://doi.org/10.6084/m9.figshare.5280868. CC0 1.0.",
    "dantas": "Dantas and Pausas (2020) Data from: Megafauna biogeography explains plant functional trait variation in the tropics, https://doi.org/10.5061/dryad.3xsj3txc0. CC0 1.0.",
    "palmtraits": "Kissling et al. (2019) PalmTraits 1.0, https://doi.org/10.5061/dryad.ts45225. CC0 1.0.",
    "tallo": "Jucker et al. (2022) Tallo database, version 1.0.0, https://doi.org/10.5281/zenodo.6637599. CC BY 4.0.",
    "berlin": "Baumbestand Berlin, Geoportal Berlin. Datenlizenz Deutschland Zero 2.0.",
    "utd": "McPherson, van Doorn and Peper (2016) Urban tree database, USDA Forest Service, https://doi.org/10.2737/RDS-2016-0005. A work of the United States government, CC0 1.0.",
}


def binomial(name):
    """`name` as genus and species alone, a hybrid's cross left out, as GBIF writes names; none for any other name."""
    words = [w for w in re.sub("×", " ", name or "").split() if w != "x"]
    if len(words) == 2 and re.fullmatch(r"[A-Z][a-zë-]+", words[0]) and re.fullmatch(r"[a-zë-]{3,}", words[1]) and words[1] not in ("spec", "species", "hybrid", "hybride"):
        return " ".join(words)
    return None


def percentile(values, p):
    """The `p`th part of the way up `values`, between the two nearest."""
    v = sorted(values)
    at = p * (len(v) - 1)
    low = int(at)
    return v[low] + (v[min(low + 1, len(v) - 1)] - v[low]) * (at - low)


def rows_of(text, **how):
    csv.field_size_limit(1 << 30)
    return csv.DictReader(text, **how)


def stated(low, high):
    """What floras say of a height, m: the middle flora's top, and its bottom; with no bottom said, the least top."""
    if not high or max(high) > DISAGREE * min(high):
        return None
    top = statistics.median(high)
    return (min(top, statistics.median(low) if low else min(high)), top)


class World:
    """What the sources of the world's plants say, each by the botanical name it uses; and the two taxonomies."""

    def __init__(self):
        self.heights = {s: {} for s in HEIGHTS}  # source: name: (from, to), m
        self.trees = {s: {} for s in ("utd", "berlin", "tallo")}  # source: name: [(height, crown, age)], m and years, 0 not told
        self.forms, self.leaves, self.bloom = {}, {}, {}  # name: (value, source)
        self.vouchers = {}  # name: heights of single plants, m, as collectors noted them: a check on the floras', no more
        self.climbers = set()  # those UkrTrait calls lianas, whose height is how long they grow
        self.living = {}  # GBIF species key: living specimens
        self.varieties = {}  # a species' name WCVP takes for a variety of another: the variety's id
        self.namesakes = {}  # a name of several of WCVP's plants: the ids of all it may mean
        self.wcvp, self.wcvp_names = {}, {}  # accepted id: what it is; name: accepted id
        self.gbif, self.gbif_names, self.families = {}, {}, {}  # key: (name, family key); name: key


def read_world():
    w = World()
    read_austraits(w)
    path = lambda name: os.path.join(CACHE, name)
    # UkrTrait: a flora's average height of the whole plant, cm, the months it flowers in, its growth form.
    with open(path("ukrtrait/literature.csv"), encoding="utf-8") as f:
        for r in rows_of(f):
            name = binomial(r["taxon_UkrTrait"])
            if not name:
                continue
            cm = number(r["plantHeight_dobr"])
            climbs = r["lianaWoody"] == "1" or r["lianaHerb"] == "1"
            if climbs:
                w.climbers.add(name)
            if cm and cm > 0:
                w.heights["ukrtrait"][name] = (cm / 100.0, cm / 100.0)
            months = [i + 1 for i, m in enumerate(MONTHS) if r[f"flower{m}_dobr"] == "1"]
            if months:
                w.bloom[name] = (months, "ukrtrait")
            leaf = LEAF_PHENOLOGY.get(r["leafPhenology_golubev"])
            if leaf:
                w.leaves.setdefault(name, (leaf, "ukrtrait"))
            form = next((v for k, v in (("tree", "tree"), ("shrub", "shrub"), ("semishrub", "subshrub"), ("lianaWoody", "climber"), ("lianaHerb", "climber")) if r[k] == "1"), None)
            if not form and r["annual_dobr"] == "1" and r["perennial_dobr"] != "1":
                form = "annual"
            if not form and r["perennial_dobr"] == "1":
                form = "perennial"
            if form:
                w.forms.setdefault(name, (form, "ukrtrait"))
    # BROT: heights from floras and compilations of them, not single plants measured.
    told = {}
    with open(path("brot/BROT2_dat.csv"), encoding="latin-1") as f:
        for r in rows_of(f):
            name, m = binomial(r["Taxon"]), number(r["Data"]) if r["Trait"] == "Height" else None
            if name and m and m > 0 and r["Units"] == "m" and r["Method"] in ("general reference", "compilation"):
                told.setdefault(name, []).append(m)
    w.heights["brot"] = {name: stated([], v) for name, v in told.items() if stated([], v)}
    # Dantas and Pausas: floras' maximum heights of woody plants of the tropics. Each line is quoted as one field.
    with open(path("dantas/final_dataset.csv"), encoding="latin-1", newline="") as f:
        lines = [next(csv.reader([line[0]])) for line in csv.reader(f) if line]
    at = {k: lines[0].index(k) for k in ("species", "hmax", "ref.hmax")}
    told = {}
    for line in lines[1:]:
        name, m = binomial(line[at["species"]]), number(line[at["hmax"]])
        if name and m and m > 0 and line[at["ref.hmax"]]:
            told.setdefault(name, []).append(m)
    w.heights["dantas"] = {name: stated([], v) for name, v in told.items() if stated([], v)}
    # PalmTraits: a stem's greatest height, for palms that stand on one stem or more at least as tall as a leaf is long.
    with open(path("palms/PalmTraits_1.0.txt"), encoding="latin-1") as f:
        for r in rows_of(f, delimiter="\t"):
            name, m, leaf = binomial(r["SpecName"]), number(r["MaxStemHeight_m"]), number(r["Max_Blade_Length_m"])
            if name and m and leaf and m >= leaf > 0 and r["Erect"] == "1" and r["Climbing"] == "0" and r["Acaulescent"] == "0":
                w.heights["palmtraits"][name] = (m, m)
    # Trees measured one by one.
    with open(path("tallo/Tallo.csv"), encoding="utf-8") as f:
        for r in rows_of(f):
            name = binomial(r["species"])
            h = number(r["height_m"]) if r["height_outlier"] == "N" else None
            crown = number(r["crown_radius_m"]) if r["crown_radius_outlier"] == "N" else None
            if name and h and h > 0:
                w.trees["tallo"].setdefault(name, []).append((h, 2.0 * crown if crown and crown > 0 else 0.0, 0.0))
    for page in sorted(glob.glob(path("berlin/*.csv"))):
        with open(page, encoding="utf-8") as f:
            for r in rows_of(f):
                name, h = binomial(r["art_bot"]), number(r["baumhoehe"])
                if name and h and 0 < h <= 60:
                    crown, age = number(r["kronedurch"]) or 0.0, number(r["standalter"]) or 0.0
                    w.trees["berlin"].setdefault(name, []).append((h, crown if 0 < crown <= 50 else 0.0, max(age, 0.0)))
    with zipfile.ZipFile(path("utd/RDS-2016-0005.zip")) as z, z.open("Data/TS3_Raw_tree_data.csv") as f:
        for r in rows_of(io.TextIOWrapper(f, encoding="utf-8", errors="replace")):
            name, h = binomial(r["ScientificName"]), number(r["TreeHt (m)"])
            if name and h and h > 0:
                w.trees["utd"].setdefault(name, []).append((h, max(number(r["AvgCdia (m)"]) or 0.0, 0.0), max(number(r["Age"]) or 0.0, 0.0)))
    for source in ("tallo", "berlin"):
        for name, trees in w.trees[source].items():
            old = source != "berlin" or sum(1 for t in trees if t[2] >= OLD) >= OLD_TREES
            if len(trees) >= SAMPLE and old:
                w.heights[source][name] = tuple(round(percentile([t[0] for t in trees], p), 1) for p in MATURE)
    read_taxonomies(w)
    return w


def read_austraits(w):
    """AusTraits: what floras say of a species' height (a climber's, how high it climbs), its growth form and its leaves.
    Not the heights of single plants and stands, nor its set of heights read from floras in part by a language model."""
    tall, forms, leaves = {}, {}, {}
    with zipfile.ZipFile(os.path.join(CACHE, "austraits", "austraits.zip")) as z:
        with z.open(next(n for n in z.namelist() if n.endswith("/traits.csv"))) as f:
            for r in rows_of(io.TextIOWrapper(f, encoding="utf-8")):
                trait = r["trait_name"]
                if trait not in ("plant_height", "plant_height_climbing_plant", "plant_growth_form", "leaf_phenology"):
                    continue
                name = binomial(r["taxon_name"])
                if name and r["dataset_id"] == "AVH_2026" and trait == "plant_height" and r["value_type"] == "maximum" and r["unit"] == "m":
                    w.vouchers.setdefault(name, []).append(number(r["value"]) or 0.0)
                if not name or r["entity_type"] != "species" or r["dataset_id"] == "Wenk_2025":
                    continue
                if trait == "plant_growth_form":
                    forms.setdefault(name, []).append(r["value"])
                elif trait == "leaf_phenology":
                    leaves.setdefault(name, set()).add(r["value"])
                elif r["unit"] == "m" and r["basis_of_record"] in ("literature", "preserved_specimen") and r["value_type"] in ("minimum", "maximum"):
                    m = number(r["value"])
                    if m and m > 0:
                        kind = tall.setdefault(name, {}).setdefault(trait, {"minimum": [], "maximum": []})
                        kind[r["value_type"]].append(m)
    for name, kinds in tall.items():
        said = [stated(k["minimum"], k["maximum"]) for _, k in sorted(kinds.items())]
        said = [s for s in said if s]
        if said:
            w.heights["austraits"][name] = said[0]
    for name, values in forms.items():
        most = max(sorted(set(values)), key=values.count)
        if most in FORMS:
            w.forms[name] = (FORMS[most], "austraits")
    for name, values in leaves.items():
        if len(values) == 1 and next(iter(values)) in LEAF_PHENOLOGY:
            w.leaves[name] = (LEAF_PHENOLOGY[next(iter(values))], "austraits")


def read_taxonomies(w):
    """WCVP's species (accepted names, life forms, where they are native), GBIF's backbone and its living specimens."""
    synonyms, namesakes = {}, {}
    with zipfile.ZipFile(os.path.join(CACHE, "wcvp", "wcvp.zip")) as z:
        members = {os.path.basename(n): n for n in z.namelist()}
        with z.open(members["wcvp_names.csv"]) as f:
            for r in rows_of(io.TextIOWrapper(f, encoding="utf-8"), delimiter="|", quoting=csv.QUOTE_NONE):
                name = binomial(r["taxon_name"]) if r["taxon_rank"] == "Species" else None
                if name and r["taxon_status"] == "Accepted":
                    w.wcvp[r["plant_name_id"]] = {
                        "name": name, "family": r["family"], "lifeform": r["lifeform_description"], "powo": r["powo_id"], "native": set(), "regions": set(),
                    }
                    w.wcvp_names[name] = r["plant_name_id"]
                elif name:
                    if r["taxon_status"] == "Synonym":
                        synonyms.setdefault(name, set()).add(r["accepted_plant_name_id"])
                    namesakes.setdefault(name, set()).add(r["accepted_plant_name_id"] or r["plant_name_id"])
        # A name two authors gave two plants names neither, whatever became of either (unplaced, illegitimate, misapplied):
        # Acer floridanum Rössig is the silver maple, Acer floridanum (Chapm.) Pax the Florida maple, and a source says
        # only Acer floridanum.
        synonyms = {name: of for name, of in synonyms.items() if len(namesakes[name]) == 1}
        w.namesakes = {name: of for name, of in namesakes.items() if len(of) > 1 and name not in w.wcvp_names}
        for name, of in synonyms.items():
            if len(of) == 1 and name not in w.wcvp_names:
                (w.wcvp_names if next(iter(of)) in w.wcvp else w.varieties)[name] = next(iter(of))
        with z.open(members["wcvp_distribution.csv"]) as f:
            for r in rows_of(io.TextIOWrapper(f, encoding="utf-8"), delimiter="|", quoting=csv.QUOTE_NONE):
                e = w.wcvp.get(r["plant_name_id"])
                if e is None or "1" in (r["introduced"], r["extinct"], r["location_doubtful"]):
                    continue
                if r["continent"]:
                    e["native"].add(r["continent"])
                if r["region"]:
                    e["regions"].add(r["region"])
    synonyms, doubtful = {}, set()
    with gzip.open(os.path.join(CACHE, "backbone", "simple.txt.gz"), "rt", encoding="utf-8") as f:
        for line in f:
            # id, …, status 4, rank 5, …, kingdom 10, …, family 14, genus 15, species 16, …, canonical name 19.
            c = line.rstrip("\n").split("\t")
            if c[10] != "6":
                continue
            if c[5] == "FAMILY" and c[4] == "ACCEPTED":
                w.families[c[0]] = c[19]
            elif c[5] == "SPECIES" and binomial(c[19]):
                if c[4] == "ACCEPTED":
                    w.gbif[c[0]] = (c[19], c[14])
                    w.gbif_names[c[19]] = c[0]
                elif c[4].endswith("SYNONYM"):
                    synonyms.setdefault(c[19], set()).add(c[16])
                elif c[4] == "DOUBTFUL":
                    doubtful.add(c[19])
    for name, of in synonyms.items():
        if len(of) == 1 and name not in w.gbif_names and name not in doubtful and next(iter(of)) in w.gbif:
            w.gbif_names[name] = next(iter(of))
    for page in sorted(glob.glob(os.path.join(CACHE, "gbif", "living", "*.json"))):
        with open(page) as f:
            for facet in json.load(f)["facets"]:
                w.living.update({c["name"]: c["count"] for c in facet["counts"]})


def plants_of(w, by_name):
    """Which plant each of `by_name`'s names is, by WCVP: {accepted id: [name]}, an accepted name first."""
    out = {}
    for name in sorted(by_name):
        plant = w.wcvp_names.get(name)
        if plant:
            out.setdefault(plant, []).append(name)
    for plant, names in out.items():
        names.sort(key=lambda n: (n != w.wcvp[plant]["name"], n))
    return out


# Names two authors gave two plants, where WCVP has neither accepted by that name, so it can't say which is USDA's: which
# of its records is meant (its Kew ID), and what says so.
MEANT = {
    "Acer floridanum": ("1772-2", "(Chapm.) Pax, USDA's southern sugar maple; Rössig's Acer floridanum is the silver maple, another entry"),
    "Bidens coronata": ("32645-2", "Britton's, as GBIF has it; Colla's is Bidens alba"),
    "Rubus laciniatus": ("738594-1", "Willdenow's, as GBIF has it; Tollard's is Rubus ulmifolius"),
    "Schedonorus arundinaceus": ("973267-1", "(Schreb.) Dumort., USDA's tall fescue; Roemer and Schultes's is Scolochloa festucacea, another entry"),
}


def unranked(name):
    """`name` without the words for its rank, as GBIF's canonical names are."""
    return " ".join(x for x in name.split() if x not in ("subsp.", "var.", "f."))


def correct_kew(base):
    """The Kew ID of each of `base` that is another plant's put right, with all that was read by it: where it is native, its
    family where that was WCVP's, and its habit where the life form is another. USDA's plant was looked for in WCVP by
    USDA's name, which may be a name of several plants (`MEANT`), or one GBIF puts under a species WCVP keeps apart: an
    entry goes by its own accepted name, so where WCVP accepts that name, that record is its. An entry with no Kew ID is
    left without. What changed: [(entry, was, is, why, {field: (was, is)})], and {botanical: WCVP's id}."""
    path = os.path.join(CACHE, "wcvp", "wcvp.zip")
    named, by_powo = {e["botanical"] for e in base}, {}
    powo = {e["ids"].get("powo") for e in base} | {k for k, _ in MEANT.values()}
    accepted, about = {}, {}
    with zipfile.ZipFile(path) as z:
        members = {os.path.basename(n): n for n in z.namelist()}
        with z.open(members["wcvp_names.csv"]) as f:
            for r in rows_of(io.TextIOWrapper(f, encoding="utf-8"), delimiter="|", quoting=csv.QUOTE_NONE):
                short = unranked(r["taxon_name"])
                its = r["taxon_status"] == "Accepted" and short in named
                if its or r["powo_id"] in powo:
                    about[r["plant_name_id"]] = {"name": r["taxon_name"], "powo": r["powo_id"], "family": r["family"], "lifeform": r["lifeform_description"], "native": set(), "regions": set()}
                    by_powo[r["powo_id"]] = r["plant_name_id"]
                if its:
                    accepted.setdefault(short, []).append(r["plant_name_id"])
        with z.open(members["wcvp_distribution.csv"]) as f:
            for r in rows_of(io.TextIOWrapper(f, encoding="utf-8"), delimiter="|", quoting=csv.QUOTE_NONE):
                a = about.get(r["plant_name_id"])
                if a and "1" not in (r["introduced"], r["extinct"], r["location_doubtful"]):
                    a["native"].add(CONTINENTS.get(r["continent"]))
                    a["regions"].add(r["region"])
    changed, plants = [], {}
    for e in base:
        now = by_powo.get(e["ids"].get("powo"))
        if not now:
            continue
        name = e["botanical"]
        if name in MEANT:
            right, why = by_powo[MEANT[name][0]], MEANT[name][1]
        elif name in accepted and now not in accepted[name]:
            right, why = accepted[name][0], f"WCVP accepts {name}; the ID was of USDA's name for it, {', '.join(e['synonyms'])}"
        else:
            continue
        plants[name] = right
        if right == now:
            continue
        was, new, fields = about[now], about[right], {}
        e["ids"]["powo"] = new["powo"]
        put = {"native": sorted(x for x in new["native"] if x) or None, "native_regions": sorted(x for x in new["regions"] if x) or None}
        if e["sources"].get("family") == "wcvp":
            put["family"] = new["family"] or None
        middle = sum(e["mature_height"]) / 2.0 / 304.8
        old, other = (habit_of(None, None, a["lifeform"], middle, e["family"], name) for a in (was, new))
        if other and other != old:
            put["habit"] = other
            e["sources"]["habit"] = "wcvp" + ("+default" if other.startswith("tree_") else "")
        for field, value in put.items():
            if e[field] != value:
                fields[field] = (e[field], value)
                e[field] = value
            if value is None:
                e["sources"].pop(field, None)
            elif field != "habit":
                e["sources"][field] = "wcvp"
        changed.append((name, was, new, why, fields))
    return changed, plants


def check_kew(entries):
    """Stops the build where two entries have one Kew ID, unless they are a species and a variety of it WCVP doesn't keep."""
    held = {}
    for e in entries:
        if e["ids"].get("powo"):
            held.setdefault(e["ids"]["powo"], []).append(e["botanical"])
    twice = {k: v for k, v in held.items() if len({" ".join(n.split()[:2]) for n in v}) > 1}
    if twice:
        sys.exit(f"entries of different species with one Kew ID: {twice}")


def plant_of(w, e):
    """WCVP's plant for entry `e`: by its accepted name, else the one its synonyms agree on; none where they name two."""
    if w.wcvp_names.get(binomial(e["botanical"])):
        return w.wcvp_names[binomial(e["botanical"])]
    of = {w.wcvp_names[binomial(n)] for n in e["synonyms"] if binomial(n) in w.wcvp_names}
    return of.pop() if len(of) == 1 else None


def height_told(w, by_source, plant, form, family, botanical):
    """What a source says of how tall WCVP's `plant` grows, m, and what habit it has at that: (source, low, high, habit), of
    the first of HEIGHTS whose word can be so; else none."""
    order = HEIGHTS if "AUSTRALASIA" in w.wcvp[plant]["native"] else sorted(HEIGHTS, key=lambda s: (s in w.trees, s == "austraits"))
    for source in order:
        if plant not in by_source[source]:
            continue
        name = by_source[source][plant][0]
        low, high = w.heights[source][name]
        habit = habit_of(None, None, form, (low + high) / 2.0 / 0.3048, family, botanical)
        tree = bool(habit) and habit.startswith("tree_")
        fits = 0.01 <= low and high <= 150.0 and not (tree and high < LEAST_TREE) and not (source in w.trees and habit and not tree)
        if fits and not (source == "ukrtrait" and name in w.climbers and habit != "climber"):
            return source, low, high, habit
    return None


def spelt(name):
    """A name to look WCVP's up by: no words for a rank, no hybrid's sign or formula, no ending that only agrees with the
    genus's gender or is a spelling of the same (-us, -a, -um; -i, -ii)."""
    words = [x for x in unranked(name.split(" [")[0].replace("ssp.", "subsp.").replace("×", " ")).split()]
    return " ".join(words[:1] + [re.sub(r"(us|a|um|is|e|ii|i)$", "", x) for x in words[1:]])


def whose_values(base):
    """Whether what USDA said of each of `base` is of the plant the entry is named for: {botanical: (verdict, USDA's name, the
    accepted name WCVP has for that, whether an illegitimate use of the name is the entry's)}, of the entries GBIF put USDA's older name under. The verdicts: `same`, a synonym of the
    entry's species or a variety of it; `other`, another species by WCVP; `unknown`, a name WCVP doesn't say."""
    older = {e["botanical"]: e["synonyms"][0] for e in base if e["synonyms"]}
    asked = {x for pair in older.items() for x in pair}
    keys = {spelt(n) for n in asked} | {" ".join(spelt(n).split()[:2]) for n in asked}
    records, names = {}, {}
    with zipfile.ZipFile(os.path.join(CACHE, "wcvp", "wcvp.zip")) as z:
        member = next(n for n in z.namelist() if os.path.basename(n) == "wcvp_names.csv")
        with z.open(member) as f:
            for r in rows_of(io.TextIOWrapper(f, encoding="utf-8"), delimiter="|", quoting=csv.QUOTE_NONE):
                names[r["plant_name_id"]] = r["taxon_name"]
                key = spelt(r["taxon_name"])
                if key in keys:
                    records.setdefault(key, []).append((r["taxon_status"], r["accepted_plant_name_id"]))
    # An accepted name before a synonym, and either before a name that was never good (illegitimate, invalid, misapplied).
    ranks = (("Accepted", "Artificial Hybrid"), ("Synonym",), ("Illegitimate", "Invalid", "Misapplied", "Orthographic"))

    def accepted(name):
        # A variety WCVP has no record of is of its species.
        for key in (spelt(name), " ".join(spelt(name).split()[:2])):
            for rank in ranks:
                of = {names[i] for status, i in records.get(key, ()) if status in rank and i in names}
                if of:
                    return sorted(of)
        return []
    species = lambda of: {" ".join(unranked(n.replace("×", " ")).split()[:2]) for n in of}
    out = {}
    for name, old in older.items():
        its, theirs = accepted(name), accepted(old)
        verdict = "unknown" if not its or not theirs else "same" if species(its) & species(theirs) else "other"
        # The same spelling, published again for the entry's own species but never a good name, is what GBIF may have gone by.
        again = {names[i] for status, i in records.get(spelt(old), ()) if status in ranks[2] and i in names}
        out[name] = (verdict, old, " or ".join(theirs), verdict == "other" and bool(species(its) & species(again)))
    return out


def put_right(base, wikidata=({}, {}, {})):
    """USDA's plants with their own Kew IDs ([`correct_kew`]), and those whose values USDA gave for another species made
    anew from the other sources, as the world's plants are, with nothing of USDA's: where no source gives a height, with
    none. Gives the world read, what of the IDs changed, WCVP's plant of each, and the verdicts with what became of them."""
    kew, meant = correct_kew(base)
    w = read_world()
    verdicts = whose_values(base)
    by_source = {s: plants_of(w, w.heights[s]) for s in HEIGHTS}
    anew = {}
    for i, e in enumerate(base):
        name = e["botanical"]
        if verdicts.get(name, ("",))[0] != "other":
            continue
        plant = meant.get(name) or plant_of(w, e) if w.wcvp_names.get(binomial(name)) else None
        if not plant:
            sys.exit(f"{name} has another species' values, and WCVP accepts no plant of its name to make it anew by")
        key = w.gbif_names.get(name)
        about, family = w.wcvp[plant], w.families.get(w.gbif[key][1]) if key else None
        found = height_told(w, by_source, plant, about["lifeform"], family or about["family"], name)
        source, low, high, habit = found or (None, None, None, habit_of(None, None, about["lifeform"], None, family or about["family"], name))
        made = world_entry(w, {
            "plant": plant, "gbif": int(key) if key else None, "botanical": name, "family": family, "habit": habit, "habit_source": "wcvp",
            "names": sorted({n for s in by_source.values() for n in s.get(plant, ())}), "height": (low, high) if found else None,
            "height_source": source, "living": w.living.get(key, 0),
        }, wikidata)
        # One that had no Kew ID is left without.
        if not e["ids"].get("powo"):
            made["ids"].pop("powo", None)
        anew[name] = (e, made)
        base[i] = made
    return w, kew, meant, verdicts, anew


def choose(w, base):
    """The world's plants the library takes beside `base`, the ones it has: each with a height, a habit and a place in
    gardens. And how many were left out, by why; and, of all, how the sources' heights of a plant differ."""
    taken_names = {n.lower() for e in base for n in [e["botanical"]] + e["synonyms"]}
    taken_keys = {str(e["ids"].get("gbif")) for e in base}
    taken_plants = {w.wcvp_names.get(binomial(n)) for e in base for n in [e["botanical"]] + e["synonyms"] if binomial(n)}
    # A name of several plants takes nothing from a source, but any of them may be the one the library has already.
    taken_plants |= {p for e in base for p in w.namesakes.get(binomial(e["botanical"]), ())}
    by_source = {s: plants_of(w, w.heights[s]) for s in HEIGHTS}
    why, able, seen = {}, [], set()

    def out(reason):
        why[reason] = why.get(reason, 0) + 1

    every = sorted({p for s in by_source.values() for p in s}, key=lambda p: w.wcvp[p]["name"])
    for plant in every:
        about = w.wcvp[plant]
        names = sorted({n for s in by_source.values() for n in s.get(plant, ())})
        key = next((w.gbif_names[n] for n in [about["name"]] + names if n in w.gbif_names), None)
        botanical = w.gbif[key][0] if key else about["name"]
        if plant in taken_plants or key in taken_keys or botanical.lower() in taken_names or about["name"].lower() in taken_names:
            continue
        # GBIF's name for it has to be this plant's by WCVP too, or not be known there.
        if (w.wcvp_names.get(binomial(botanical)) or w.varieties.get(binomial(botanical), plant)) != plant:
            out("GBIF and WCVP mean two plants by its name")
            continue
        living = w.living.get(key, 0)
        if living < FLOOR_LIVING:
            out(f"fewer than {FLOOR_LIVING} living specimens in gardens, by GBIF")
            continue
        form, form_source = about["lifeform"], "wcvp"
        if not form:
            form, form_source = next((w.forms[n] for n in [about["name"]] + names if n in w.forms), ("", ""))
        family = w.families.get(w.gbif[key][1]) if key else None
        found = height_told(w, by_source, plant, form, family or about["family"], botanical)
        if not found:
            out("no height that can be so: under 10 mm or over 150 m, a tree lower than 3 m, trees measured of what is no tree, or how long a stem that is no climber's grows")
            continue
        source, low, high, habit = found
        if habit is None:
            out("no habit: neither WCVP nor AusTraits nor UkrTrait says how it grows")
            continue
        able.append({
            "plant": plant, "gbif": int(key) if key else None, "botanical": botanical, "names": names, "family": family, "habit": habit,
            "habit_source": form_source or "gbif", "height": (low, high), "height_source": source, "living": living,
        })
    # Two of WCVP's plants GBIF calls one: the one gardens hold, once.
    able.sort(key=lambda c: (-c["living"], c["botanical"], w.wcvp[c["plant"]]["name"] != c["botanical"]))
    once = []
    for c in able:
        if c["botanical"].lower() in seen:
            out("a second plant of the same accepted name in GBIF")
        else:
            seen.add(c["botanical"].lower())
            once.append(c)
    chosen = [c for c in once if c["living"] >= LIVING]
    count = {}
    for native in [e["native"] or [] for e in base] + [natives(w, c) for c in chosen]:
        for region in native:
            count[region] = count.get(region, 0) + 1
    for c in once[len(chosen):]:
        short = [r for r in natives(w, c) if r != "Antarctic" and count.get(r, 0) < FLOOR]
        if short:
            chosen.append(c)
            for region in natives(w, c):
                count[region] = count.get(region, 0) + 1
        else:
            out(f"fewer than {LIVING} living specimens in gardens, by GBIF, and native to no region short of {FLOOR} plants")
    return chosen, why


def natives(w, c):
    return sorted({CONTINENTS[x] for x in w.wcvp[c["plant"]]["native"] if x in CONTINENTS})


def mm(metres, step=1):
    return int(round(metres * 1000.0 / step) * step)


def add_measured(w, entries, plants):
    """The spread and the years to maturity trees measured tell, put into `entries`; `plants` is WCVP's plant of each."""
    by_source = {s: plants_of(w, w.trees[s]) for s in w.trees}
    for e, plant in zip(entries, plants):
        if not plant or not (e["habit"].startswith("tree_") or e["habit"] in ("palm", "shrub")):
            continue
        if not e["mature_height"]:
            continue
        mature = sum(e["mature_height"]) / 2000.0
        samples = {s: [t for n in by_source[s].get(plant, ()) for t in w.trees[s][n]] for s in w.trees}
        for source in ("utd", "berlin", "tallo"):
            crowns = [crown for h, crown, _ in samples[source] if crown > 0 and abs(h / mature - 1.0) <= WITHIN]
            if len(crowns) >= CROWNS:
                e["mature_spread"] = [mm(percentile(crowns, p), 100) for p in MIDDLE]
                e["sources"]["mature_spread"] = source
                break
        for source in ("berlin", "utd"):
            years = years_to(samples[source], REACHED * mature)
            if years:
                e["years_to_mature"] = years
                e["sources"]["years_to_mature"] = source
                break


def years_to(trees, height):
    """The years after planting by which half the trees are `height` m tall: the middle age of the first class of ages
    whose middle tree is, where the class after it bears it out and a younger class was not there yet. Else none."""
    classes = {}
    for h, _, age in trees:
        if age > 0:
            classes.setdefault(int(age // CLASS_YEARS), []).append((age, h))
    full = [c for _, c in sorted(classes.items()) if len(c) >= CLASS_TREES]
    there = [statistics.median(h for _, h in c) >= height for c in full]
    for i in range(1, len(full) - 1):
        if there[i] and there[i + 1] and not any(there[:i]):
            return round(statistics.median(a for a, _ in full[i]))
    return None


def world_entry(w, c, wikidata):
    """The library's entry of a plant chosen."""
    items, entities, use_names = wikidata
    about = w.wcvp[c["plant"]]
    names = [about["name"]] + c["names"]
    sources = {"botanical": "gbif" if c["gbif"] else "wcvp", "habit": c["habit_source"] + ("+default" if c["habit"].startswith("tree_") else ""), "popularity": "wikidata+gbif"}
    if c["height"]:
        sources["mature_height"] = c["height_source"]
    step = 100 if c["height_source"] in ("tallo", "berlin") else 1
    e = {k: None for k in ("leaf", "mature_spread", "years_to_mature", "growth_rate", "water_need", "water_mm_week", "min_temp_c", "hardiness_zone",
                           "light", "soil", "ph", "foliage_color", "flower_color", "bloom", "invasive")}
    e.update({
        "botanical": c["botanical"], "synonyms": sorted({n for n in names if n != c["botanical"]}), "family": c["family"] or about["family"] or None,
        "habit": c["habit"], "mature_height": [mm(m, step) for m in c["height"]] if c["height"] else None, "toxic_pets": "unknown", "sources": sources,
    })
    if e["family"]:
        sources["family"] = "gbif" if c["family"] else "wcvp"
    for field, told in (("leaf", w.leaves), ("bloom", w.bloom)):
        value = next((told[n] for n in names if n in told), None)
        if value:
            e[field], sources[field] = value
    qid = items.get(str(c["gbif"]))
    common = {}
    uses, sitelinks = names_and_uses(entities.get(qid), use_names, [c["botanical"]] + names, common, sources)
    e["common"] = dict(sorted(common.items()))
    e["uses"] = uses or None
    if uses:
        sources["uses"] = "wikidata"
    e["native"] = natives(w, c) or None
    e["native_regions"] = sorted(about["regions"]) or None
    for field in ("native", "native_regions"):
        if e[field]:
            sources[field] = "wcvp"
    e["popularity"] = round(sitelinks + math.log(c["living"] + 1.0), 2)
    e["ids"] = {k: v for k, v in (("gbif", c["gbif"]), ("wikidata", qid), ("powo", about["powo"])) if v}
    e["sources"] = dict(sorted(sources.items()))
    return e


def base_entries():
    """The plants of USDA PLANTS: from the cache, and kept in `usda.json.gz`; or, where its service did not answer this
    time, as they were kept. With what was left out, the conflicts, how many were read, and the day."""
    if os.path.exists(os.path.join(CACHE, "usda", "list.json")):
        entries, left_out, conflicts, read = usda_entries()
        kept = {"collected": open(os.path.join(CACHE, "fetched.txt")).read().strip(), "read": read, "entries": entries, "left_out": left_out, "conflicts": conflicts}
        write_gz(USDA_KEPT, kept)
        return entries, left_out, conflicts, read, kept["collected"], len(conflicts)
    with gzip.open(USDA_KEPT, "rt", encoding="utf-8") as f:
        k = json.load(f)
    return k["entries"], [tuple(x) for x in k["left_out"]], [tuple(x) for x in k["conflicts"]], k["read"], k["collected"], k.get("families", len(k["conflicts"]))


def write_gz(path, value):
    """`value` as JSON, compressed the same way every time. How long it is before that."""
    raw = json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode("utf-8")
    with open(path, "wb") as f:
        with gzip.GzipFile(fileobj=f, mode="wb", mtime=0, compresslevel=9, filename="") as g:
            g.write(raw)
    return len(raw)


def height_conflicts(w, entries, plants, said_of):
    """Where another source's height of a plant is far from the one kept."""
    out = []
    for e, plant in zip(entries, plants):
        if not e["mature_height"]:
            continue
        kept = sum(e["mature_height"]) / 2000.0
        for source, (low, high) in said_of(plant):
            other = (low + high) / 2.0
            if source != e["sources"]["mature_height"] and not 1.0 / APART <= other / kept <= APART:
                out.append((e["botanical"], "mature_height", f"{kept:g} m ({e['sources']['mature_height']})", f"{source}: {low:g} to {high:g} m"))
    return out


def calibration(w, base, plants):
    """How the percentiles of measured trees stand to USDA's mature heights: {source: (plants, [the middle ratio])}."""
    out = {}
    for source in ("tallo", "berlin", "utd"):
        of = plants_of(w, w.trees[source])
        ratios = []
        for e, plant in zip(base, plants):
            heights = [t[0] for n in of.get(plant, ()) for t in w.trees[source][n]]
            if len(heights) >= SAMPLE and e["sources"].get("mature_height") == "usda":
                ratios.append([percentile(heights, p) * 1000.0 / e["mature_height"][0] for p in PERCENTILES])
        out[source] = (len(ratios), [statistics.median(r[i] for r in ratios) for i in range(len(PERCENTILES))])
    return out


def vouched(w, entries, plants):
    """AusTraits' floras against its herbarium vouchers, of the plants whose height is the floras': how many have ten
    vouchers or more, and those whose tallest is over three times their 95th percentile, or under a third of it."""
    of, held, off = plants_of(w, w.vouchers), 0, []
    for e, plant in zip(entries, plants):
        seen = [h for n in of.get(plant, ()) for h in w.vouchers[n] if h > 0] if e["sources"].get("mature_height") == "austraits" else []
        if len(seen) >= 10:
            held += 1
            most = percentile(seen, 0.95)
            if not most / 3.0 <= e["mature_height"][1] / 1000.0 <= most * 3.0:
                off.append((e["botanical"], e["mature_height"][1] / 1000.0, most, len(seen)))
    return held, off


PERCENTILES = (0.5, 0.75, 0.9, 0.95, 0.98, 0.99)


def build():
    fetched = open(os.path.join(CACHE, "fetched.txt")).read().strip()
    base, left_out, conflicts, read, collected, families = base_entries()
    wikidata = read_wikidata("world")
    w, kew, meant, verdicts, anew = put_right(base, wikidata)
    chosen, why = choose(w, base)
    base_plants = [meant.get(e["botanical"]) or plant_of(w, e) for e in base]
    new = [world_entry(w, c, wikidata) for c in chosen]
    entries, plants = base + new, base_plants + [c["plant"] for c in chosen]
    check_kew(entries)
    add_measured(w, entries, plants)
    by_source = {s: plants_of(w, w.heights[s]) for s in HEIGHTS}
    said_of = lambda plant: [(s, w.heights[s][by_source[s][plant][0]]) for s in HEIGHTS if plant in by_source[s]]
    apart = height_conflicts(w, entries, plants, said_of)
    checked = vouched(w, entries, plants)
    # What gardens hold most of that no source here gives a height of.
    held = {str(e["ids"].get("gbif")) for e in entries} | {w.gbif_names.get(e["botanical"]) for e in entries}
    here = {p for p in plants if p}
    lacking = []
    for key, living in sorted(w.living.items(), key=lambda kv: (-kv[1], kv[0])):
        name = w.gbif.get(key, (None,))[0]
        if key not in held and name in w.wcvp_names and w.wcvp_names[name] not in here:
            lacking.append((name, living))
        if len(lacking) == 150:
            break
    for e in entries:
        e["sources"] = dict(sorted(e["sources"].items()))
    entries.sort(key=lambda e: e["botanical"])
    library = {
        "version": fetched,
        "licences": {
            "usda": f"USDA, NRCS. The PLANTS Database (plants.usda.gov, {collected}), National Plant Data Team, Greensboro, NC, USA. Plant information not copyrighted.",
            "wcvp": wcvp_licence(),
            **LICENCES,
            "default": "BIMCraft's own default, no source's value: the crown of a tree whose shape no source says, conical for a conifer and round for another, but for a few known to be otherwise.",
        },
        "hardiness_zones": {"source": "USDA Plant Hardiness Zone Map, 2012: each zone 10 °F of average annual extreme minimum temperature", "floor_f": ZONE_FLOOR_F, "step_f": ZONE_STEP_F},
        "entries": entries,
    }
    os.makedirs(DATA, exist_ok=True)
    raw = write_gz(os.path.join(DATA, "library.json.gz"), library)
    made = {
        "read": read, "collected": collected, "families": max(len(conflicts), families), "new": len(new), "why": why, "apart": apart, "vouched": checked, "lacking": lacking, "kew": kew, "verdicts": verdicts, "anew": anew,
        "second": {name for name, reason in left_out if reason.startswith("a second USDA row")},
        "calibration": calibration(w, base, base_plants), "topped_up": sum(1 for c in chosen if c["living"] < LIVING),
    }
    report(library, left_out, conflicts, made, raw)
    print(f"{len(entries)} entries, {os.path.getsize(os.path.join(DATA, 'library.json.gz'))} bytes")


def zone(f):
    """The USDA hardiness zone of a minimum temperature, °F: its table, 1 to 13."""
    return int(max(1, min(13, math.floor((f - ZONE_FLOOR_F) / ZONE_STEP_F) + 1)))


# Families whose every plant is of one habit, whatever its life form is called: the families' own botany.
GRASSES = {"Poaceae", "Cyperaceae", "Juncaceae"}
PALMS = {"Arecaceae"}
FERNS = {
    "Aspleniaceae", "Athyriaceae", "Blechnaceae", "Cyatheaceae", "Cystopteridaceae", "Dennstaedtiaceae", "Dicksoniaceae",
    "Dryopteridaceae", "Equisetaceae", "Gleicheniaceae", "Hymenophyllaceae", "Lygodiaceae", "Marsileaceae", "Onocleaceae",
    "Ophioglossaceae", "Osmundaceae", "Polypodiaceae", "Pteridaceae", "Salviniaceae", "Schizaeaceae", "Thelypteridaceae",
    "Woodsiaceae",
}
SUCCULENTS = {"Cactaceae", "Crassulaceae", "Aizoaceae"}
SUCCULENT_GENERA = {"Agave", "Aloe"}


# The conifers' families, and what a tree's crown is taken for where no source says its shape: BIMCraft's own default, no
# source's, and an entry's `sources` say so (`default`). A conifer is conical, any other tree round; and the few whose
# crown is known for being otherwise: the umbrella of the stone pine, the column of the Italian cypress, the tiers of the
# cedar of Lebanon.
CONIFERS = {"Pinaceae", "Cupressaceae", "Taxaceae", "Araucariaceae", "Podocarpaceae", "Sciadopityaceae"}
CROWN_SHAPES = {"Pinus pinea": "tree_spreading", "Cupressus sempervirens": "tree_columnar", "Cedrus libani": "tree_spreading"}


def crown_told(shape):
    """Whether USDA's Shape and Orientation says what a tree's crown is."""
    return SHAPES.get(shape or "", "").startswith("tree_")


def habit_of(shape, form, lifeform, height_ft, family, name):
    """The library's habit: a family that is all grasses, ferns, palms or succulents first; then WCVP's life form where
    it has one, a tree's crown by USDA's Shape and Orientation, else by default; then USDA's shape and growth form alone."""
    life = (lifeform or "").lower()
    genus = name.split(" ")[0]
    crown = SHAPES[shape] if crown_told(shape) else CROWN_SHAPES.get(name, "tree_conical" if family in CONIFERS else "tree_round")
    height = height_ft or 0
    low = shape == "Prostrate" and height <= 1
    if family in PALMS:
        return "palm"
    if family in FERNS:
        return "fern"
    if family in GRASSES:
        return "grass"
    if "climb" in life or "liana" in life or shape == "Climbing":
        return "climber"
    if family in SUCCULENTS or genus in SUCCULENT_GENERA or "succulent" in life:
        return "succulent"
    if "tree" in life and "shrub" not in life.split(" or ")[0]:
        return crown
    if "tree" in life:
        # "shrub or tree": a tree where it grows taller than a storey.
        return crown if height >= 15 else "shrub"
    if "subshrub" in life:
        return "groundcover" if low else "shrub_dwarf"
    if "shrub" in life:
        return "groundcover" if low else "shrub"
    if "bulb" in life or "tuber" in life or "corm" in life:
        return "bulb"
    if "hydro" in life or "helophyte" in life or "aquatic" in life:
        return "aquatic"
    if "annual" in life:
        return "annual"
    if any(k in life for k in ("perennial", "herb", "biennial", "hemicryptophyte", "chamaephyte", "geophyte")):
        return "groundcover" if low else "perennial"
    # No life form: USDA's own shape and growth form.
    if form == "Single Stem" and height >= 15:
        return crown
    if form in ("Multiple Stem", "Thicket Forming") and height >= 3:
        return "shrub"
    return None


def report(library, left_out, conflicts, made, raw_size):
    entries = library["entries"]
    n = len(entries) or 1
    lines = ["# The plant library: what the collector made", "", f"Fetched {library['version']}. Made by `tools/plants/collect.py --build`; do not edit by hand.", ""]
    lines += ["## Totals", "", f"- Entries in the library: {len(entries)}",
              f"- Of USDA PLANTS, collected {made['collected']}: {len(entries) - made['new']}, of {made['read']} with characteristics read; {len(made['anew'])} of them made anew from "
              f"the other sources, as USDA's values were another species' ({sum(1 for e in entries if not e['mature_height'])} with no height, none giving one)",
              f"- Of the world's plants, by the other sources of heights: {made['new']}, each with {LIVING} living specimens or more in gardens "
              f"by GBIF, but for {made['topped_up']} with {FLOOR_LIVING} or more, taken for the regions short of {FLOOR} plants",
              f"- `library.json.gz`: {os.path.getsize(os.path.join(DATA, 'library.json.gz')):,} bytes ({raw_size:,} as JSON)", ""]
    before = [e for e in entries if "usda" in e["ids"]]
    default = [e for e in entries if e["sources"]["habit"].endswith("+default")]
    crowns = ", ".join(f"{v} `{k}`" for k, v in sorted(((h, sum(1 for e in default if e["habit"] == h)) for h in {e["habit"] for e in default}), key=lambda kv: -kv[1]))

    def table(title, counts, total=None):
        out = [f"## {title}", "", "| | Entries | Share |", "|---|---:|---:|"]
        for k, v in sorted(counts.items(), key=lambda kv: (-kv[1], str(kv[0]))):
            out.append(f"| {k} | {v} | {100.0 * v / (total or n):.1f} % |")
        return out + [""]
    habits, regions = {}, {}
    for e in entries:
        habits[e["habit"]] = habits.get(e["habit"], 0) + 1
        for r in e["native"] or ["(not known)"]:
            regions[r] = regions.get(r, 0) + 1
    lines += table("Entries per habit", habits)
    lines += table("Entries per region they are native to (TDWG level 1; a plant counts in each of its own)", regions)
    fields = ["mature_height", "mature_spread", "leaf", "growth_rate", "water_need", "water_mm_week", "min_temp_c", "light", "soil", "ph", "foliage_color", "flower_color", "bloom", "uses", "native", "years_to_mature"]
    lines += ["## Crowns by default", "", f"No source says the crown of {len(default)} trees, so theirs is BIMCraft's own default ({crowns}), and their `sources` say `default`: "
              "conical for a conifer, round for another, and by the collector's short table for " + ", ".join(sorted(e["botanical"] for e in default if e["botanical"] in CROWN_SHAPES)) + ".", ""]
    lines += ["## Coverage per field", "", "| Field | Entries with a value | Share | Of USDA's plants | Of the others |", "|---|---:|---:|---:|---:|"]
    for k in fields:
        v = sum(1 for e in entries if e.get(k) is not None)
        b = sum(1 for e in before if e.get(k) is not None)
        lines.append(f"| `{k}` | {v} | {100.0 * v / n:.1f} % | {b} | {v - b} |")
    lines += ["", "## Where each measure is from", "", "| Source | `mature_height` | `mature_spread` | `years_to_mature` |", "|---|---:|---:|---:|"]
    measures = ("mature_height", "mature_spread", "years_to_mature")
    for s in ("usda",) + HEIGHTS + ("utd",):
        lines.append(f"| `{s}` | " + " | ".join(str(sum(1 for e in entries if e["sources"].get(k) == s)) for k in measures) + " |")
    lines += ["", "## How measured trees stand to a mature height", "",
              "Each species' percentile of all its trees measured, of every age, over the mature height USDA gives it: the middle species of those "
              f"with {SAMPLE} trees or more. The span taken as mature is the {100 * MATURE[0]:.0f}th to the {100 * MATURE[1]:.0f}th.", "",
              "| Trees of | Species | " + " | ".join(f"{100 * q:.0f}th" for q in PERCENTILES) + " |", "|---|---:|" + "---:|" * len(PERCENTILES)]
    for s, (count, ratios) in made["calibration"].items():
        lines.append(f"| `{s}` | {count} | " + " | ".join(f"{r:.2f}" for r in ratios) + " |")
    lines += ["", "## Common names per language", "", "The languages the app is translated to first, then the twenty with most names.", "", "| Language | Entries with a name | Share |", "|---|---:|---:|"]
    langs = {}
    for e in entries:
        for lang in e["common"]:
            langs[lang] = langs.get(lang, 0) + 1
    shown = [l for l in APP_LANGUAGES] + [l for l, _ in sorted(langs.items(), key=lambda kv: -kv[1]) if l not in APP_LANGUAGES][:20]
    for lang in shown:
        v = langs.get(lang, 0)
        lines.append(f"| {lang} | {v} | {100.0 * v / n:.1f} % |")
    lines += ["", f"{len(langs)} languages in all.", "", "## Conflicts between sources", "", "### Families, of USDA's plants", "", f"{made['families']} logged, 200 of them listed; a family is GBIF's, then WCVP's, then USDA's.", ""]
    for name, field, kept, other in conflicts[:200]:
        lines.append(f"- {name}: `{field}` kept {kept}; {other}")
    if len(conflicts) > 200:
        lines.append(f"- … and {len(conflicts) - 200} more")
    lines += ["", "### Heights", "", f"{len(made['apart'])} plants' heights where another source's middle is more than {APART:g} times the one kept, or less than "
              f"1/{APART:g} of it. The first source in the order {', '.join(('usda',) + HEIGHTS)} is kept; of a plant not native to Australasia, `austraits` after the other floras.", ""]
    lines += [f"- {name}: kept {kept}; {other}" for name, _, kept, other in made["apart"][:400]]
    if len(made["apart"]) > 400:
        lines.append(f"- … and {len(made['apart']) - 400} more")
    wide = [
        e for e in entries if e["mature_spread"] and not 0.2 <= sum(e["mature_spread"]) / sum(e["mature_height"]) <= 1.5]
    lines += ["", "### Kew IDs put right", "", f"{len(made['kew'])} of USDA's plants had the Kew ID of another plant, and where it is native from it. Each has its own now, "
              "by WCVP; its name and GUID are as they were. Whether USDA's values are its own is the next section's.", ""]
    listed = lambda v: ", ".join(v) if isinstance(v, list) else str(v) if v else "none"
    for name, was, new, reason, fields in made["kew"]:
        lines.append(f"- **{name}**: {was['powo']} ({was['name']}) to {new['powo']} ({new['name']}). {reason[0].upper() + reason[1:]}.")
        lines += [f"  - `{field}`: {listed(a)}; now {listed(b)}" for field, (a, b) in fields.items()]
    lines += whose_lines(made)
    held, off = made["vouched"]
    lines += ["", "### Heights of floras against vouchers", "", f"Of the plants whose height is AusTraits' floras', {held} have ten heights or more noted by collectors of herbarium "
              f"specimens too, which are not used but as a check: {held - len(off)} agree within three times (the floras' tallest against the vouchers' 95th percentile). To look at:", ""]
    lines += [f"- {name}: to {top:g} m; vouchers {most:.2g} m ({count})" for name, top, most, count in off]
    lines += ["", "### Spreads to look at", "", "Plants whose spread is under a fifth of their height, or over one and a half times it.", ""]
    lines += [f"- {e['botanical']}: {e['mature_height'][0] / 1000:g} to {e['mature_height'][1] / 1000:g} m tall ({e['sources']['mature_height']}), "
              f"{e['mature_spread'][0] / 1000:g} to {e['mature_spread'][1] / 1000:g} m wide ({e['sources']['mature_spread']})" for e in wide]
    reasons = {}
    for _, why in left_out:
        reasons[why] = reasons.get(why, 0) + 1
    lines += ["", "## Left out, and why", "", "### Of the world's plants a source gives a height of", "", "| Why | Plants |", "|---|---:|"]
    lines += [f"| {reason} | {v} |" for reason, v in sorted(made["why"].items(), key=lambda kv: -kv[1])]
    lines += ["", "### Most held by gardens, with no height in any source read", "", "Species, with their living specimens by GBIF: what an open source of heights would add first.", "",
              ", ".join(f"{name} ({living})" for name, living in made["lacking"]) + "."]
    lines += ["", "### Of USDA's plants", "", "| Why | Plants |", "|---|---:|"]
    for why, v in sorted(reasons.items(), key=lambda kv: -kv[1]):
        lines.append(f"| {why} | {v} |")
    lines += ["", "<details><summary>Each one</summary>", ""]
    lines += [f"- {name}: {why}" for name, why in sorted(left_out)]
    lines += ["", "</details>", ""]
    with open(os.path.join(HERE, "REPORT.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    sources(library, made)


def whose_lines(made):
    """The report's section on whose the values from USDA are: each entry looked at, and what was decided."""
    verdicts, anew, listed = made["verdicts"], made["anew"], {n for n, *_ in made["kew"]}
    count = lambda v: sum(1 for x in verdicts.values() if x[0] == v)
    lines = ["", "### Whose values USDA's are", "", f"GBIF puts {len(verdicts)} of USDA's older names under the name an entry has. By WCVP, {count('same')} are the entry's own species or a "
             f"variety of it, and USDA's values are kept; {count('other')} are another species, and nothing of USDA's is kept: those entries are made anew from the other sources; and of "
             f"{count('unknown')} WCVP says nothing.", "", "Another species' values, dropped:", ""]
    told = lambda v: "none" if v is None else ", ".join(map(str, v)) if isinstance(v, list) else str(v)
    fields = ("mature_height", "habit", "leaf", "growth_rate", "water_need", "min_temp_c", "light", "soil", "ph", "foliage_color", "flower_color", "bloom")
    for name, (old, new) in sorted(anew.items()):
        lines.append(f"- **{name}**: USDA's values were of {verdicts[name][1]}, by WCVP {verdicts[name][2]}."
                     + (" Not certain: WCVP also has an illegitimate name of that spelling, which is this species'; the good name is gone by, and an empty value is better than a wrong one." if verdicts[name][3] else "")
                     + ("" if name in listed else " Its Kew ID was not among those put right: it had none, and has none still."))
        gone = [k for k in fields if "usda" in old["sources"].get(k, "") and new[k] is None]
        put = [f"`{k}` {told(new[k])} ({new['sources'][k]}; was {told(old[k])})" for k in fields if new[k] is not None and (new[k] != old[k] or new["sources"].get(k) != old["sources"].get(k))]
        lines.append(f"  - now none: {', '.join(f'`{k}`' for k in gone) or 'nothing'}")
        lines.append(f"  - now by another source: {'; '.join(put) or 'nothing'}")
        lines.append(f"  - English name: {told(old['common'].get('en'))}; now {told(new['common'].get('en'))}")
    lines += ["", "Kept, of the entries whose Kew ID was put right for USDA's older name:", ""]
    lines += [f"- {name}: USDA's values are of {verdicts[name][1]}, by WCVP {verdicts[name][2]}: the same species" for name in sorted(listed) if verdicts.get(name, ("",))[0] == "same"]
    # Those whose own USDA row was read and left out as the second of its name: only its name was kept.
    second = [n for n in sorted(listed) if n in made["second"]]
    lines += ["", f"USDA has a row of its own for {', '.join(second)}, left out when it was read as the second of one accepted name. `usda.json.gz` kept those rows' names and not their "
              "values, so they are not here; a new reading of USDA's service would bring them.", ""]
    lines += ["", "Not known, and kept as GBIF has them:", ""]
    lines += [f"- {name}: USDA's {old}" for name, (v, old, *_) in sorted(verdicts.items()) if v == "unknown"]
    return lines


WORLD_SOURCES = {
    "austraits": (
        "AusTraits, the traits of Australia's plants, native and naturalised", "https://doi.org/10.5281/zenodo.24543275 (austraits-8.0.0.zip)",
        "Its metadata.yml says: rights: CC-BY-4.0, rights_holder: AusTraits contributors, https://creativecommons.org/licenses/by/4.0/. Zenodo's record says the same.",
        "what floras say of a species' height (`plant_height`, for a climber `plant_height_climbing_plant`: rows of a species, from literature or "
        "from a flora's specimens), its leaves' phenology, and its growth form where WCVP has no life form. Not used: heights of single plants and "
        "stands (the herbarium vouchers' notes among them), and the data set Wenk_2025, whose heights and widths were read from floras "
        "in part by a language model, as its methods say",
    ),
    "ukrtrait": (
        "UkrTrait, the Ukrainian Plant Trait Database", "https://doi.org/10.5281/zenodo.10607076 (database-literature-traits.csv)",
        "Zenodo's record gives its licence as Creative Commons Attribution 4.0 International.",
        "`plantHeight_dobr`, \"Average height of a whole plant (source: Dobrochaeva 1987)\", of wild and cultivated plants of Ukraine; the months they flower in; leaf phenology; growth form where WCVP has none",
    ),
    "brot": (
        "BROT 2.0, plants of the Mediterranean Basin", "https://doi.org/10.6084/m9.figshare.5280868 (BROT2_dat.csv)", "Figshare's record gives its licence as CC0.",
        "`Height`, where its method is a general reference or a compilation (floras), not a measure of single plants",
    ),
    "dantas": (
        "Dantas and Pausas, traits of tropical woody plants of Africa and the Americas", "https://doi.org/10.5061/dryad.3xsj3txc0 (final_dataset.csv, by Zenodo's copy, record 4968442)",
        "Dryad's data are under CC0 1.0, as Zenodo's record of it says.", "`hmax`, the maximum height the floras it names give",
    ),
    "palmtraits": (
        "PalmTraits 1.0, the world's palms", "https://doi.org/10.5061/dryad.ts45225 (PalmTraits_1.0.txt, by Zenodo's copy, record 4979621)", "Dryad's record gives its licence as CC0 1.0.",
        "`MaxStemHeight_m`: the tallest stem recorded, **without the crown on it**, of palms that stand erect on a stem at least as tall as a leaf is long",
    ),
    "tallo": (
        "Tallo, trees measured worldwide", "https://doi.org/10.5281/zenodo.6637599 (Tallo.csv)", "Zenodo's record gives its licence as Creative Commons Attribution 4.0 International, and asks that Jucker et al. (2022), https://doi.org/10.1111/gcb.16302, be cited too.",
        "heights and crown radii of single trees, those it flags as outliers left out. **Most stood in forests, where a crown is narrower than a garden tree's**: at the same height, the middle species measured in both is about two thirds as wide as in Berlin's streets and parks and half as wide as in the Urban Tree Database, so it is asked last",
    ),
    "berlin": (
        "Berlin's tree register (Baumbestand Berlin): street and park trees", "https://gdi.berlin.de/services/wfs/baumbestand (WFS)",
        "The service's own capabilities say: Für die Nutzung der Daten ist die Datenlizenz Deutschland - Zero - Version 2.0 anzuwenden (https://www.govdata.de/dl-de/zero-2-0): any use, with no condition.",
        "height, crown diameter and years since planting of single trees, cultivars left out",
    ),
    "utd": (
        "The Urban Tree Database (USDA Forest Service)", "https://doi.org/10.2737/RDS-2016-0005 (Data/TS3_Raw_tree_data.csv). The Forest Service's archive refuses programs, so the file is read from the Internet Archive's copy of it",
        "Its metadata says: These data were collected using funding from the U.S. Government and can be used without additional permissions or fees; and asks for its citation. The Department of Agriculture's catalogue (agdatacommons.nal.usda.gov, 27006565) gives its licence as CC0.",
        "height, crown diameter and age of street and park trees of 17 cities of the United States",
    ),
}
DERIVED = [
    "## How the heights, spreads and years are derived", "",
    "- **Mature height, from floras** (`austraits`, `brot`, `dantas`): the middle flora's tallest, and its least where floras give one; where none does, the least of their tallest. Nothing where their tallest are more than "
    f"{DISAGREE:g} times apart. "
    "`ukrtrait` and `palmtraits` give one number, kept as both ends (`ukrtrait`'s is an average height, not the tallest).",
    "- **A tree's crown** is USDA's shape of it. No other source read says one, so for every tree with no shape from USDA it is **a default BIMCraft chose, no source's value**, "
    "and the entry's `sources` say `default` beside the source that says it is a tree: `tree_conical` for the conifers' families (" + ", ".join(sorted(CONIFERS)) + "), "
    "`tree_round` for the rest, and " + ", ".join(f"`{v}` for {k}" for k, v in sorted(CROWN_SHAPES.items())) + ".",
    "- **Kew IDs of USDA's plants** are of the entry's accepted name wherever WCVP accepts it; where a name is two plants', of the one a table in the collector says, with why. "
    "Those put right are in tools/plants/REPORT.md.",
    "- **USDA's values are of the entry's own species.** GBIF puts some of USDA's names under an accepted name that WCVP keeps for another species; such an entry has nothing of USDA's, "
    "and what the other sources say of its own species, or none, its height too. A name that is a synonym or a variety of the same species keeps USDA's values. Each is in tools/plants/REPORT.md.",
    "- **Which plant a source means**: names come without their authors, so a name WCVP has for two plants (a synonym, unplaced, illegitimate, "
    "invalid or misapplied one of each) stands for neither, and nothing is taken by it unless one of them is its accepted name.",
    f"- **Mature height, from measured trees** (`tallo`, `berlin`): the {100 * MATURE[0]:.0f}th to {100 * MATURE[1]:.0f}th percentile of a species' trees, {SAMPLE} at least (in Berlin, "
    f"{OLD_TREES} of them {OLD} years old or more). Trees of every age are measured, so the middle tree is about half grown; against the mature heights USDA gives the same species, "
    "it is the percentiles about the 95th that agree (the table in tools/plants/REPORT.md).",
    f"- **Mature spread** (`utd`, `berlin`, `tallo`, the first that can tell): the crown diameters of the species' trees as tall as it is grown (within {100 * WITHIN:.0f} % of the middle of its mature "
    f"height), {CROWNS} trees at least: from the lower quartile to the upper. A plant whose measured trees are all smaller or taller than its mature height has none. Trees, palms and shrubs only: "
    "no open source read gives the spread of other plants.",
    f"- **Years to maturity** (`berlin`, then `utd`): trees in classes of {CLASS_YEARS} years since planting, {CLASS_TREES} trees at least in each; the middle age of the first class whose middle tree has "
    f"reached {100 * REACHED:.0f} % of the plant's mature height, where the next class bears it out and a younger class had not. A plant whose trees did not reach it has none.",
]
NOT_USED = [
    ("GIFT, the Global Inventory of Floras and Traits", "https://gift.uni-goettingen.de", "no licence is given for its data; its authors say it stems from resources with various terms of use. It has heights of 70,000 species: worth asking for."),
    ("Díaz et al. (2022), the global spectrum of plant form and function", "https://doi.org/10.17871/TRY.81", "CC BY, but the TRY File Archive asks for a registration to download; and its height is the mean of all records of a species, which is no mature height of a tree."),
    ("Ecological Traits of New Zealand Flora", "https://datastore.landcareresearch.co.nz/dataset/ecological-traits-of-new-zealand-flora", "CC BY-NC: no commercial use."),
    ("PLANTATT", "https://www.brc.ac.uk/biblio/plantatt-attributes-british-and-irish-plants-spreadsheet", "its page gives no open licence."),
    ("LEDA", "https://uol.de/en/landeco/research/leda/data-files", "its page gives no licence."),
    ("Pladias", "https://www.pladias.cz/en/homepage/rules", "its rules make commercial use subject to approval."),
    ("e-Flora of South Africa", "https://ipt.sanbi.org.za/resource?r=flora_descriptions", "its server refuses programs, and the archived copy found is cut short."),
    ("Flora descriptions of Plants of the World Online, and World Flora Online", "https://powo.science.kew.org, https://www.worldfloraonline.org", "both refuse programs."),
    ("AusTraits' plant widths", "https://doi.org/10.5281/zenodo.24543275", "nearly all are of the data set Wenk_2025, read from floras in part by a language model."),
    ("Buenos Aires' trees (Arbolado)", "https://data.buenosaires.gob.ar", "CC BY 2.5 AR: heights without ages or crowns, so nothing says which trees have grown."),
    ("FloraVeg.EU", "https://floraveg.eu/download/", "its downloads hold no heights."),
]


def sources(library, made):
    """`SOURCES.md`, beside the library: each source, what its licence says and where that was read, the day it was
    fetched, and what the library took from it."""
    entries = library["entries"]
    took = {}
    for e in entries:
        for field, source in e["sources"].items():
            for one in source.split("+"):
                took.setdefault(one, {}).setdefault("common names" if field.startswith("common.") else field, 0)
                took[one]["common names" if field.startswith("common.") else field] += 1
    w = wcvp_readme()
    about = {
        "usda": (
            "USDA PLANTS, the characteristics of its plants",
            "https://plantsservices.sc.egov.usda.gov/api/ (the service behind plants.usda.gov)",
            "USDA's PLANTS Help Document says the plant information (distribution maps, lists and text) is not copyrighted, and its "
            "Citations and Acknowledgements sheet asks for the citation: USDA, NRCS. (year). The PLANTS Database "
            "(http://plants.usda.gov, date). National Plant Data Team, Greensboro, NC 27401-4901 USA. Read through a search of "
            "plants.usda.gov/assets/docs/ (PLANTS_Help_Document.pdf, CitationsandAcknowledgements.pdf), the site itself being "
            "drawn by script: read the two documents again before a release.",
            f"{made['read']} plants with characteristics read, on {made['collected']}. Its service has not answered every time since, so what it gave "
            "is kept in tools/plants/usda.json.gz and read from there",
        ),
        "gbif": (
            "GBIF Backbone Taxonomy, and counts of living specimen records",
            "https://api.gbif.org/v1/ (species/match, occurrence/count)",
            "The dataset's own record (api.gbif.org/v1/dataset/d7dddbf4-2cf0-4f39-9b2a-bb099caae36c) gives its licence as "
            "http://creativecommons.org/licenses/by/4.0/legalcode and its citation as: GBIF Secretariat (2023). GBIF Backbone "
            "Taxonomy. Checklist dataset https://doi.org/10.15468/39omei accessed via GBIF.org. A count of records is a number "
            "from GBIF's index: no record's content is taken.",
            "each name matched to its accepted one (of the world's plants, by the backbone's own file, "
            "hosted-datasets.gbif.org/datasets/backbone/current/simple.txt.gz); the count of LIVING_SPECIMEN records of each species",
        ),
        "wcvp": (
            "The World Checklist of Vascular Plants (Royal Botanic Gardens, Kew)",
            "https://sftp.kew.org/pub/data-repositories/WCVP/wcvp.zip",
            f"The archive's own README_WCVP.xlsx says: Licensed under {w['licence'] or '(nothing)'}; Version {w['version'] or '?'}; "
            f"Extracted: {w['extracted'] or '?'}.",
            "life form, and where each plant is native by TDWG region",
        ),
        "wikidata": (
            "Wikidata",
            "https://query.wikidata.org/sparql and https://www.wikidata.org/w/api.php",
            "Wikidata:Licensing says: \"All structured data (i.e. the main, Property, Lexeme, and EntitySchema namespaces) is "
            "released into the public domain under Creative Commons Zero.\" No text of Wikipedia is taken.",
            "common names in every language it has them in, uses, the POWO id and how many sites link each item",
        ),
    }
    about.update(WORLD_SOURCES)
    lines = [
        "# The plant library's sources", "",
        f"`library.json.gz` was made by `tools/plants/collect.py` from what it fetched by {library['version']}. It holds "
        f"{len(entries)} plants. Every value of an entry names its source in the entry's `sources`; this file says what each "
        "source is, what its licence says and where that was read. It is written by the collector: change the collector, not this file.", "",
    ]
    for key in ("usda", "wcvp", "gbif", "wikidata") + HEIGHTS + ("utd",):
        title, where, licence, what = about[key]
        lines += [f"## {title} (`{key}`)", "", f"- **In the library as:** {library['licences'][key]}", f"- **Fetched from:** {where}",
                  f"- **Its licence, as read:** {licence}", f"- **What was taken:** {what}.", "- **Values in the library from it:**", ""]
        lines += ["  | Field | Entries |", "  |---|---:|"]
        lines += [f"  | {field} | {count} |" for field, count in sorted(took.get(key, {}).items(), key=lambda kv: (-kv[1], kv[0]))]
        lines.append("")
    z = library["hardiness_zones"]
    lines += [
        "## USDA Plant Hardiness Zones", "",
        f"A zone is worked out from the coldest a plant bears, by the zones' definition: {z['source']} (zone 1 from {z['floor_f']:g} °F, "
        f"each {z['step_f']:g} °F wide). The definition is the United States Department of Agriculture's, a federal work.", "",
        *DERIVED, "",
        "## What is BIMCraft's own", "",
        "The words the sources use are turned into the library's (a habit, a colour to draw in, the months of a bloom period, the "
        "light a plant bears) by tables in `tools/plants/collect.py`, each with a comment saying what it rests on. They are this "
        "project's reading of the sources' words, and `tools/plants/REPORT.md` counts what came of them.", "",
        "## Read, and not used", "",
        "Each looked at for heights, spreads or ages when this library was made, and why nothing of it is here:", "",
        *[f"- **{name}** ({where}): {reason}" for name, where, reason in NOT_USED], "",
        "## Never used", "",
        "The Royal Horticultural Society, Missouri Botanical Garden's Plant Finder, Plants For A Future, Dave's Garden, nurseries' "
        "catalogues, Wikipedia's text, and anything behind a login: none was read.", "",
    ]
    with open(os.path.join(DATA, "SOURCES.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines))


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--fetch", action="store_true", help="download the sources into tools/plants/.cache/")
    ap.add_argument("--build", action="store_true", help="make the library from the cache, offline")
    a = ap.parse_args()
    if not (a.fetch or a.build):
        ap.print_help()
        sys.exit(2)
    if a.fetch:
        fetch()
    if a.build:
        build()
