"""Writes `library/families/<folder>/<name>.bimf` from the definitions here, through bimcraft-cli, and says what each type makes.

    python3 ci/family_library/build.py [--cli PATH] [--sheets DIR] [name or folder ...]

`--sheets` also draws every type of every family in plan, from the front and in 3D, a sheet of pictures for each folder:
look at them before committing a family. Building a family again gives its
parts new ids and GUIDs, so name the ones that changed rather than building them all."""
import argparse, base64, importlib, io, json, pathlib, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

HERE = pathlib.Path(__file__).parent
sys.path.insert(0, str(HERE))
import kit

ROOT = HERE.parent.parent / "library" / "families"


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


def build(cli, f, sheets):
    name, said = f["name"], []
    params = dict(name=name, category=f["category"], parameters=f["parameters"], types=f["types"], symbols=f["symbols"])
    params |= {k: f[k] for k in ("operation", "ifc", "kind") if k in f}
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
    if sheets:
        for t in f["types"]:
            pictures.append((t, [cli.tool("render", file=str(path), type=t, mode=m, bare=True, width=400, height=300)
                                 for m in ("plan", "elevation", "3d")]))
    return said, pictures


def sheet(where, folder, rows):
    from PIL import Image, ImageDraw
    w, h, top = 400, 300, 22
    for page in range(0, len(rows), 12):
        part = rows[page:page + 12]
        im = Image.new("RGB", (w * 6 + 10, (h + top) * ((len(part) + 1) // 2)), "white")
        d = ImageDraw.Draw(im)
        for i, (title, pics) in enumerate(part):
            x, y = (i % 2) * (w * 3 + 10), (i // 2) * (h + top)
            d.text((x + 6, y + 2), title, fill="black", font_size=16)
            for k, p in enumerate(pics):
                im.paste(Image.open(io.BytesIO(p)).convert("RGB"), (x + k * w, y + top))
        im.save(pathlib.Path(where) / f"{re.sub(r'[^A-Za-z]+', '-', folder)}-{page // 12 + 1}.png")


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--cli", default="bimcraft-cli")
    a.add_argument("--sheets")
    a.add_argument("only", nargs="*")
    a = a.parse_args()
    for m in sorted(HERE.glob("f_*.py")):
        importlib.import_module(m.stem)
    names = [f["name"] for f in kit.FAMILIES]
    assert len(names) == len(set(names)), [n for n in names if names.count(n) > 1]
    todo = [f for f in kit.FAMILIES if not a.only or f["name"] in a.only or f["folder"].split("/")[0] in a.only]

    def work(share):
        cli, out = Cli(a.cli), []
        for m in kit.MATERIALS:
            cli.run("material", name=m, **material(m))
        for f in share:
            try:
                out.append((f, *build(cli, f, a.sheets)))
            except Exception as e:
                out.append((f, None, str(e)))
        cli.p.stdin.close()
        return out

    with ThreadPoolExecutor(4) as pool:
        done = [x for part in pool.map(work, [todo[i::4] for i in range(4)]) for x in part]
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
