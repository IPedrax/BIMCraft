"""People for elevations, sections and 3D views: flat figures facing -y, their outlines in `people.json`, traced from
pictures made with an image generator (OpenAI's) for BIMCraft, of nobody who exists. A figure's outline is in parts of its
picture's height, from the ground; a plan draws the person from above instead."""
import json
import math
import pathlib

from kit import family, line

OUTLINES = json.loads((pathlib.Path(__file__).parent / "people.json").read_text())


# Shapes seen from above, as closed outlines in parts of Height

def ring(x, y, rx, ry, n=28):
    return [(x + rx * math.cos(a * 2 * math.pi / n), y + ry * math.sin(a * 2 * math.pi / n)) for a in range(n)]


def rect(x0, y0, x1, y1):
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def limb(a, b, ra, rb):
    """A limb from `a` to `b`, round at both ends, `ra` and `rb` its half widths there."""
    t = math.atan2(b[1] - a[1], b[0] - a[0])
    end = lambda c, r, s: [(c[0] + r * math.cos(t + s + k * math.pi / 8), c[1] + r * math.sin(t + s + k * math.pi / 8)) for k in range(9)]
    return end(b, rb, -math.pi / 2) + end(a, ra, math.pi / 2)


def inside(p, poly):
    odd = False
    for (x0, y0), (x1, y1) in zip(poly, poly[1:] + poly[:1]):
        if (y0 > p[1]) != (y1 > p[1]) and p[0] < x0 + (p[1] - y0) / (y1 - y0) * (x1 - x0):
            odd = not odd
    return odd


def drawn(parts):
    """The lines of `parts`, the topmost first, each hiding what is under it; a part's own shapes are joined into one."""
    out, over = [], []
    for part in parts:
        for k, shape in enumerate(part):
            hide = over + part[:k] + part[k + 1:]
            for a, b in zip(shape, shape[1:] + shape[:1]):
                n = max(1, math.ceil(math.dist(a, b) / 0.004))
                at = lambda t: (a[0] + (b[0] - a[0]) * t / n, a[1] + (b[1] - a[1]) * t / n)
                shown = [not any(inside(at(i + 0.5), h) for h in hide) for i in range(n)]
                i = 0
                while i < n:
                    j = i
                    while j < n and shown[j] == shown[i]:
                        j += 1
                    if shown[i]:
                        p, q = at(i), at(j)
                        if out and math.dist(out[-1][-1], p) < 1e-9:
                            out[-1].append(q)
                        else:
                            out.append([p, q])
                    i = j
        over += part
    return [line(*[(f"{x:.4f} * Height", f"{y:.4f} * Height") for x, y in run]) for run in out]


def standing(x, size=1.0, side=False):
    """Head over shoulders, `x` along the figure and `size` tall; `side`: facing +x rather than out of the picture."""
    w, d, r = 0.13 * size, 0.07 * size, 0.055 * size
    return [[ring(x, 0, r * 1.15, r) if side else ring(x, 0, r, r * 1.15)], [ring(x, 0, d, w) if side else ring(x, 0, w, d)]]


def seated(x, *legs):
    return [[ring(x, 0, 0.08, 0.07)], [ring(x, 0, 0.095, 0.18)], *legs]


# One leg over the other, its foot out to the side; the other foot on the ground
CROSSED = [[limb((-0.22, 0.085), (0.1, 0.0), 0.07, 0.052), limb((0.1, 0.0), (0.23, -0.105), 0.052, 0.034)],
           [limb((0.24, -0.11), (0.375, -0.17), 0.033, 0.03)],
           [limb((-0.22, -0.085), (0.09, -0.065), 0.07, 0.052)],
           [limb((0.14, -0.045), (0.31, -0.02), 0.036, 0.032)]]
# Knees side by side, feet on the footplate, arms on the armrests, and the chair around them
WHEELCHAIR = [[rect(-0.33, s * 0.175, -0.02, s * 0.205)] for s in (1, -1)] \
    + [[limb((-0.24, s * 0.08), (0.2, s * 0.065), 0.07, 0.05)] for s in (1, -1)] \
    + [[limb((0.27, s * 0.06), (0.44, s * 0.075), 0.036, 0.032)] for s in (1, -1)] \
    + [[rect(-0.485, s * 0.225, -0.03, s * 0.25)] for s in (1, -1)] \
    + [[rect(-0.415, -0.18, -0.375, 0.18)]] \
    + [[limb((-0.48, s * 0.16), (-0.4, s * 0.16), 0.012, 0.012)] for s in (1, -1)] \
    + [[rect(-0.015, s * 0.175, 0.125, s * 0.2)] for s in (1, -1)] \
    + [[rect(0.28, -0.13, 0.42, 0.13)]]


def person(name, key, height, above, tall=1.0):
    """`height` is the person's, who takes `tall` of the picture's: a hand held up is over their head."""
    code = f"let k = h / {tall};\nlet m = max(p.Thickness, 1);\n"
    for outer, *holes in OUTLINES[key]:
        shape = lambda r: "polygon([" + ",".join(f"[{x:g}*k,{y:g}*k]" for x, y in r) + "])"
        code += f"o.push(slab({shape(outer)}{''.join(f'.hole({shape(q)})' for q in holes)}, -m / 2, m / 2).material($Figure));\n"
    family("People", name, f"~Height={height}, Thickness=10, @Figure=Silhouette Black", "",
           "Black: ; Grey: Figure=Silhouette Grey; White: Figure=Silhouette White", hidden=code, symbols=drawn(above))


def group(*people):
    """Several people side by side: every head over every shoulder."""
    all_ = [standing(*p) for p in people]
    return [p[0] for p in all_] + [p[1] for p in all_]


person("Standing Man", "standing-man", 1800, standing(0))
person("Standing Woman", "standing-woman", 1750, standing(0))
person("Waving Man", "waving-man", 1800, standing(0), tall=0.871)
person("Waving Woman", "waving-woman", 1680, standing(-0.02), tall=0.891)
person("Running Man", "running-man", 1700, standing(0.12, 1.05, True))
person("Running Woman", "running-woman", 1580, standing(0.08, 1.05, True))
person("Man with Cane", "man-with-cane", 1720, standing(0.0, 1.0, True) + [[ring(0.2, -0.09, 0.01, 0.01, 12)]])
person("Man with Suitcase", "man-with-suitcase", 1820, standing(0.07) + [[rect(-0.23, -0.07, -0.035, 0.07)]])
person("Man in Wheelchair", "man-in-wheelchair", 1330, seated(-0.28, *WHEELCHAIR))
person("Sitting Man", "sitting-man", 1290, seated(-0.28, *CROSSED))
person("Sitting Woman", "sitting-woman", 1230, seated(-0.28, *CROSSED))
person("Family of Three", "family-three", 1820, group((-0.24, 1.0), (0.01, 0.65), (0.25, 0.92)))
person("Family of Four", "family-four", 1820, group((-0.27, 1.0), (-0.06, 0.72), (0.09, 0.62), (0.24, 0.92)))
