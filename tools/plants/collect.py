#!/usr/bin/env python3
"""The plant library's collector: `crates/core/data/plants/library.json.gz` built from open sources.

    python tools/plants/collect.py --fetch    downloads into tools/plants/.cache/ (git-ignored)
    python tools/plants/collect.py --build    makes the library from the cache alone, offline

A dev tool: never shipped, no part of the cargo build. Every value in the library comes from a source named in
its `sources`; a field no source gives stays null. See README.md here and crates/core/data/plants/SOURCES.md.
"""

import argparse
import csv
import datetime
import gzip
import io
import json
import math
import os
import re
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
    # USDA PLANTS: every plant with characteristics, then each one's.
    plants = json.loads(get(USDA + "characteristicSearchResults", "usda/list.json", 0.4))
    print(f"USDA: {len(plants)} plants with characteristics", flush=True)
    for i, p in enumerate(plants):
        get(USDA + f"PlantCharacteristics/{p['id']}", f"usda/c{p['id']}.json", 0.35)
        if i % 200 == 0:
            print(f"  USDA characteristics {i}/{len(plants)}", flush=True)
    names = sorted({p["scientificNameWithoutAuthor"] for p in plants if p.get("scientificNameWithoutAuthor")})
    # GBIF: each name matched to the backbone, then how many living specimens (botanic gardens) of its species.
    keys = {}
    for i, n in enumerate(names):
        q = urllib.parse.urlencode({"name": n, "kingdom": "Plantae", "strict": "false"})
        m = json.loads(get(GBIF + "species/match?" + q, f"gbif/m-{slug(n)}.json", 0.12))
        k = (m or {}).get("acceptedUsageKey") or (m or {}).get("speciesKey") or (m or {}).get("usageKey")
        if k and (m.get("rank") in ("SPECIES", "SUBSPECIES", "VARIETY", "FORM")):
            keys[n] = k
        if i % 300 == 0:
            print(f"  GBIF match {i}/{len(names)}", flush=True)
    for i, k in enumerate(sorted(set(keys.values()))):
        q = urllib.parse.urlencode({"taxonKey": k, "basisOfRecord": "LIVING_SPECIMEN"})
        get(GBIF + "occurrence/count?" + q, f"gbif/l{k}.json", 0.12)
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
    # WCVP: accepted names, life forms and native distributions, one archive.
    print("WCVP: the archive (88 MB)", flush=True)
    get(WCVP, "wcvp/wcvp.zip", 1.0, binary=True)
    print("fetched", flush=True)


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


def read_wikidata():
    path = os.path.join(CACHE, "wikidata")
    items = json.load(open(os.path.join(path, "items.json")))
    entities, use_names = {}, {}
    for name in sorted(os.listdir(path)):
        if re.fullmatch(r"e\d+\.json", name):
            entities.update(json.load(open(os.path.join(path, name))).get("entities", {}))
        elif re.fullmatch(r"u\d+\.json", name):
            for q, e in json.load(open(os.path.join(path, name))).get("entities", {}).items():
                use_names[q] = e.get("labels", {}).get("en", {}).get("value", "")
    return items, entities, use_names


def number(text):
    try:
        v = float(str(text).replace(",", ""))
        return v if math.isfinite(v) else None
    except (TypeError, ValueError):
        return None


def build():
    fetched = open(os.path.join(CACHE, "fetched.txt")).read().strip()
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
        habit = habit_of(shape, form, lifeform, height_ft, family_known, (botanical or "").split(" ")[0])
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
        entity = entities.get(qid) if qid else None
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
                # A label that is the botanical name again is no common name.
                if text and lang not in common and text.lower() not in (botanical.lower(), name.lower()):
                    common[lang], sources[f"common.{lang}"] = text, "wikidata"
            for claim in entity.get("claims", {}).get("P366", []):
                v = claim.get("mainsnak", {}).get("datavalue", {}).get("value", {})
                use = USES.get(use_names.get(v.get("id"), "").lower())
                if use and use not in uses:
                    uses.append(use)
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
    entries.sort(key=lambda e: e["botanical"])
    library = {
        "version": fetched,
        "licences": {
            "usda": "USDA, NRCS. The PLANTS Database (plants.usda.gov), National Plant Data Team, Greensboro, NC, USA. Plant information not copyrighted.",
            "gbif": "GBIF Secretariat. GBIF Backbone Taxonomy, https://doi.org/10.15468/39omei, and counts of living specimen records, through GBIF.org. CC BY 4.0.",
            "wcvp": wcvp_licence(),
            "wikidata": "Wikidata (wikidata.org). CC0 1.0.",
        },
        "hardiness_zones": {"source": "USDA Plant Hardiness Zone Map, 2012: each zone 10 °F of average annual extreme minimum temperature", "floor_f": ZONE_FLOOR_F, "step_f": ZONE_STEP_F},
        "entries": entries,
    }
    os.makedirs(DATA, exist_ok=True)
    raw = json.dumps(library, ensure_ascii=False, separators=(",", ":"), sort_keys=True).encode("utf-8")
    with open(os.path.join(DATA, "library.json.gz"), "wb") as f:
        with gzip.GzipFile(fileobj=f, mode="wb", mtime=0, compresslevel=9) as g:
            g.write(raw)
    report(library, left_out, conflicts, len(usda), len(raw))
    print(f"{len(entries)} entries, {len(left_out)} left out, {os.path.getsize(os.path.join(DATA, 'library.json.gz'))} bytes")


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


def habit_of(shape, form, lifeform, height_ft, family, genus):
    """The library's habit: a family that is all grasses, ferns, palms or succulents first; then WCVP's life form where
    it has one, a tree's crown by USDA's Shape and Orientation; then USDA's shape and growth form alone."""
    life = (lifeform or "").lower()
    tree = SHAPES.get(shape or "")
    crown = tree if tree and tree.startswith("tree_") else "tree_round"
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


def report(library, left_out, conflicts, read, raw_size):
    entries = library["entries"]
    n = len(entries) or 1
    lines = ["# The plant library: what the collector made", "", f"Fetched {library['version']}. Made by `tools/plants/collect.py --build`; do not edit by hand.", ""]
    lines += ["## Totals", "", f"- USDA plants with characteristics read: {read}", f"- Entries in the library: {len(entries)}", f"- Left out: {len(left_out)}",
              f"- `library.json.gz`: {os.path.getsize(os.path.join(DATA, 'library.json.gz')):,} bytes ({raw_size:,} as JSON)", ""]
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
    lines += ["## Coverage per field", "", "| Field | Entries with a value | Share |", "|---|---:|---:|"]
    for k in fields:
        v = sum(1 for e in entries if e.get(k) is not None)
        lines.append(f"| `{k}` | {v} | {100.0 * v / n:.1f} % |")
    lines += ["", "## Common names per language", "", "The languages the app is translated to first, then the twenty with most names.", "", "| Language | Entries with a name | Share |", "|---|---:|---:|"]
    langs = {}
    for e in entries:
        for lang in e["common"]:
            langs[lang] = langs.get(lang, 0) + 1
    shown = [l for l in APP_LANGUAGES] + [l for l, _ in sorted(langs.items(), key=lambda kv: -kv[1]) if l not in APP_LANGUAGES][:20]
    for lang in shown:
        v = langs.get(lang, 0)
        lines.append(f"| {lang} | {v} | {100.0 * v / n:.1f} % |")
    lines += ["", f"{len(langs)} languages in all.", "", "## Conflicts between sources", "", f"{len(conflicts)} logged; the first source in the order USDA, WCVP, GBIF, Wikidata that gives a field is kept (a family: GBIF, then WCVP, then USDA).", ""]
    for name, field, kept, other in conflicts[:200]:
        lines.append(f"- {name}: `{field}` kept {kept}; {other}")
    if len(conflicts) > 200:
        lines.append(f"- … and {len(conflicts) - 200} more")
    reasons = {}
    for _, why in left_out:
        reasons[why] = reasons.get(why, 0) + 1
    lines += ["", "## Left out, and why", "", "| Why | Plants |", "|---|---:|"]
    for why, v in sorted(reasons.items(), key=lambda kv: -kv[1]):
        lines.append(f"| {why} | {v} |")
    lines += ["", "<details><summary>Each one</summary>", ""]
    lines += [f"- {name}: {why}" for name, why in sorted(left_out)]
    lines += ["", "</details>", ""]
    with open(os.path.join(HERE, "REPORT.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    sources(library, read)


def sources(library, read):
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
            f"{read} plants with characteristics read",
        ),
        "gbif": (
            "GBIF Backbone Taxonomy, and counts of living specimen records",
            "https://api.gbif.org/v1/ (species/match, occurrence/count)",
            "The dataset's own record (api.gbif.org/v1/dataset/d7dddbf4-2cf0-4f39-9b2a-bb099caae36c) gives its licence as "
            "http://creativecommons.org/licenses/by/4.0/legalcode and its citation as: GBIF Secretariat (2023). GBIF Backbone "
            "Taxonomy. Checklist dataset https://doi.org/10.15468/39omei accessed via GBIF.org. A count of records is a number "
            "from GBIF's index: no record's content is taken.",
            "each name matched to its accepted one; the count of LIVING_SPECIMEN records of each",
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
    lines = [
        "# The plant library's sources", "",
        f"`library.json.gz` was made by `tools/plants/collect.py` from what it fetched on {library['version']}. It holds "
        f"{len(entries)} plants. Every value of an entry names its source in the entry's `sources`; this file says what each "
        "source is, what its licence says and where that was read. It is written by the collector: change the collector, not this file.", "",
    ]
    for key in ("usda", "wcvp", "gbif", "wikidata"):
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
        "## What is BIMCraft's own", "",
        "The words the sources use are turned into the library's (a habit, a colour to draw in, the months of a bloom period, the "
        "light a plant bears) by tables in `tools/plants/collect.py`, each with a comment saying what it rests on. They are this "
        "project's reading of the sources' words, and `tools/plants/REPORT.md` counts what came of them.", "",
        "## Not used", "",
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
