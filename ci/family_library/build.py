"""Writes `library/families/<folder>/<name>.bimf` from the definitions here, through bimcraft-cli, and says what each type makes.

    python3 ci/family_library/build.py [--cli PATH] [--sheets DIR [--first]] [name or folder ...]

`--sheets` also draws every type of every family in plan, from the front and in 3D, a sheet of pictures for each folder:
the last two in 3D with its connectors marked by arrows, from the front
and from behind (from below, where it hangs or is joined there): look at them before committing a family. Building a family again gives its
parts new ids and GUIDs, so name the ones that changed rather than building them all."""
import argparse, base64, importlib, io, json, pathlib, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

HERE = pathlib.Path(__file__).parent
sys.path.insert(0, str(HERE))
import kit

ROOT = HERE.parent.parent / "library" / "families"
# As many bimcraft-cli at once, each with its share of the families
WORKERS = 8


class Cli:
    def __init__(self, path):
        self.p = subprocess.Popen([path, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.n = 0
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "library", "version": "1"}})

    def ask(self, method, params):
        self.n += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params}) + "\n")
        self.p.stdin.flush()
        return json.loads(self.p.stdout.readline())

    def tool(self, name, **a):
        r = self.ask("tools/call", {"name": name, "arguments": a})
        got = r.get("result", {})
        text = "\n".join(c.get("text", "") for c in got.get("content", []))
        if "error" in r or got.get("isError"):
            raise RuntimeError(text or r)
        pic = [c["data"] for c in got.get("content", []) if c["type"] == "image"]
        return base64.b64decode(pic[0]) if pic else text

    def run(self, command, **p):
        return json.JSONDecoder().raw_decode(self.tool("execute", command=command, params=p))[0]


def material(name):
    color, texture, clear = kit.MATERIALS[name]
    m = {"color": list(color)}
    if texture:
        m["texture"] = {"kind": texture, "size": SIZES[texture]}
    if clear:
        m["transparency"] = clear
    return m


SIZES = {"boards": [1200, 1000], "fabric": [100, 100], "metal": [400, 400], "concrete": [1000, 1000], "brick": [250, 150]}


def build(cli, f, sheets, first=False):
    name, said = f["name"], []
    params = dict(name=name, category=f["category"], parameters=f["parameters"], types=f["types"], symbols=f["symbols"])
    params |= {k: f[k] for k in ("operation", "ifc", "kind", "connectors") if k in f}
    cli.run("family", **params)
    for code, options in f["forms"]:
        o = {k: v for k, v in options.items() if k != "visibility" and k != "cuts"}
        r = cli.run("model_by_code", family=name, code=code, **o)
        said += [(t["type"], t["triangles"], t["bounds"]) for t in r["types"]]
        patch = {k: options[k] for k in ("visibility", "cuts") if k in options}
        if patch:
            cli.run("family", name=name, form={"guid": r["form"]["guid"], **patch})
    path = ROOT / f["folder"] / f"{name}.bimf"
    path.parent.mkdir(parents=True, exist_ok=True)
    cli.run("family", name=name, save=str(path))
    v = json.loads(path.read_text())
    named = {p["value"] for p in f["parameters"] if p["kind"] == "material"}
    named |= {x for t in f["types"].values() for x in t.values() if x in kit.MATERIALS}
    named |= {m for m in kit.MATERIALS if any(f'"{m}"' in c for c, _ in f["forms"])}
    v["materials"] = {m: material(m) for m in sorted(named)}
    path.write_text(json.dumps(v, indent=1, ensure_ascii=False) + "\n")
    pictures = []
    if sheets and not said:
        raise RuntimeError("it draws nothing")
    if sheets:
        def draw(file, t, mode, **view):
            return cli.tool("render", file=str(file), type=t, mode=mode, bare=True, width=400, height=300, **view)

        # its connectors marked, on a copy: an arrow the way each faces, seen from the front and from behind
        marked = None
        if f.get("connectors"):
            whole = {}
            for t, _, b in said:
                lo, hi = corners(b)
                old = whole.setdefault(t, (lo, hi))
                whole[t] = ([*map(min, old[0], lo)], [*map(max, old[1], hi)])
            span = min(max(b - a for a, b in zip(*c)) for c in whole.values())
            cli.run("model_by_code", family=name, code=marks(f, min(max(span / 1000, 0.3), 4)))
            marked = pathlib.Path(sheets) / f"marked-{name}.bimf"
            cli.run("family", name=name, save=str(marked))
        for t in [*f["types"]][:1 if first else None]:
            shown = [draw(path, t, "plan"), draw(path, t, "elevation"), draw(path, t, "3d")]
            if marked:
                shown += [draw(marked, t, "3d"), draw(marked, t, "3d", azimuth=130, elevation=-28 if below(f) else 30)]
            pictures.append((t, shown))
        if marked:
            marked.unlink()
    return said, pictures


def corners(bounds):
    return (bounds["min"], bounds["max"]) if isinstance(bounds, dict) else (bounds[:3], bounds[3:]) if len(bounds) == 6 else bounds


def below(f):
    """Whether what matters of it is seen from under it: it's on a ceiling, or something joins it from below."""
    return any(p["name"] in ("Ceiling Height", "Duct Depth") for p in f["parameters"]) or any(c["direction"][2] < 0 for c in f.get("connectors", ()))


def marks(f, size=1):
    """Code for an arrow at each of `f`'s connectors, coloured by what it joins."""
    import connections
    names = {"Width", "Depth", "Height", "Wall Thickness", *(p["name"] for p in f["parameters"])}
    out = [kit.FUNCTIONS["ngon"], kit.FUNCTIONS["port"], "let o = [];"]
    for c in f["connectors"]:
        k = size * (1.8 if c["kind"] == "duct" else 1)
        way = ", ".join(connections.rhai(n, names) for n in c["direction"])
        end = lambda far: ", ".join(f"{connections.rhai(v, names)} + ({connections.rhai(n, names)}) * {far * k}" for v, n in zip(c["at"], c["direction"]))
        look = {"pipe": "Signal Red", "duct": "Pool Water"}.get(c["kind"], "Flame")
        for far, long, r in ((90, 90, 9), (90, 32, 24)):
            out.append(f"for q in port([{end(far)}], [{way}], {long * k}, ngon({r * k}, 12), ngon({r * k}, 12)) {{ o.push(q.material(\"{look}\")); }}")
    return "\n".join(out + ["o"])


def sheet(where, folder, rows):
    from PIL import Image, ImageDraw
    w, h, top = 400, 300, 22
    for page in range(0, len(rows), 6):
        part = rows[page:page + 6]
        im = Image.new("RGB", (w * 5, (h + top) * len(part)), "white")
        d = ImageDraw.Draw(im)
        for i, (title, pics) in enumerate(part):
            d.text((6, i * (h + top) + 2), title, fill="black", font_size=16)
            for k, p in enumerate(pics):
                im.paste(Image.open(io.BytesIO(p)).convert("RGB"), (k * w, i * (h + top) + top))
        im.save(pathlib.Path(where) / f"{re.sub(r'[^A-Za-z]+', '-', folder)}-{page // 6 + 1}.png")


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--cli", default="bimcraft-cli")
    a.add_argument("--sheets")
    a.add_argument("--first", action="store_true", help="draw only each family's first type")
    a.add_argument("only", nargs="*")
    a = a.parse_args()
    for m in sorted(HERE.glob("f_*.py")):
        importlib.import_module(m.stem)
    names = [f["name"] for f in kit.FAMILIES]
    assert len(names) == len(set(names)), [n for n in names if names.count(n) > 1]
    todo = [f for f in kit.FAMILIES if not a.only or f["name"] in a.only or f["folder"].split("/")[0] in a.only or f["folder"] in a.only]

    def work(share):
        cli, out = Cli(a.cli), []
        for m in kit.MATERIALS:
            cli.run("material", name=m, **material(m))
        for f in share:
            try:
                out.append((f, *build(cli, f, a.sheets, a.first)))
            except Exception as e:
                out.append((f, None, str(e)))
        cli.p.stdin.close()
        return out

    with ThreadPoolExecutor(WORKERS) as pool:
        done = [x for part in pool.map(work, [todo[i::WORKERS] for i in range(WORKERS)]) for x in part]
    done.sort(key=lambda x: names.index(x[0]["name"]))
    bad = [(f["name"], e) for f, said, e in done if said is None]
    rows = {}
    for f, said, pics in done:
        if said is None:
            continue
        for t in {t for t, *_ in said}:
            n = sum(k for u, k, _ in said if u == t)
            if n > 12000:
                print(f"heavy: {f['name']} {t}: {n} triangles")
        for t, p in pics:
            rows.setdefault(f["folder"], []).append((f"{f['name']}: {t}", p))
    for folder, r in rows.items():
        sheet(a.sheets, folder, r)
    for n, e in bad:
        print(f"FAILED {n}: {e[:600]}")
    print(f"{len(done) - len(bad)} families, {sum(len(f['types']) for f, s, _ in done if s is not None)} types, {len(bad)} failed")
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
