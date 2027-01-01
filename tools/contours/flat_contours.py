#!/usr/bin/env python3
"""A made-up survey's contours as a DXF of the kind offices get: every line flat at 0, main contours and those between them on
layers of their own, the main ones broken where their height is written.

    python3 tools/contours/flat_contours.py crates/core/tests/files/flat-contours.dxf
    python3 tools/contours/flat_contours.py --valleys crates/core/tests/files/flat-contours-valleys.dxf

The ground is `ground` below, 160 m by 120 m: a slope with a hill and a hollow on it. Contours are 1 m apart, a main one every
5 m. With `--valleys` it is `valleys`, 900 m by 600 m, as a mapping office draws one: main contours alone, 5 m apart, each
broken 15 m wide for its height every 350 m or so, wider than neighbours are apart where it is steep. No survey is in either.
Standard library only.
"""

import math
import sys

WIDE, HIGH, CELL = 160.0, 120.0, 2.0
MINOR, MAJOR, TEXT, FRAME = "TOPO-CONTOUR-MINOR", "TOPO-CONTOUR-MAJOR", "TOPO-CONTOUR-TEXT", "SHEET-FRAME"


def ground(x, y):
    """The height at x, y, metres."""
    hill = 9.0 * math.exp(-((x - 105.0) ** 2 / 700.0 + (y - 75.0) ** 2 / 420.0))
    hollow = -5.0 * math.exp(-((x - 45.0) ** 2 / 300.0 + (y - 35.0) ** 2 / 260.0))
    return 100.03 + 0.07 * x + 0.035 * y + hill + hollow


def valleys(x, y):
    """The height at x, y, metres: ridges and winding valleys that fall to the east."""
    bend = 40.0 * math.sin(y / 95.0) + 18.0 * math.sin(y / 41.0 + 1.0)
    valley = 34.0 * math.exp(-(((x - 330.0 + bend) / 70.0) ** 2)) + 30.0 * math.exp(-(((y - 330.0 + 0.6 * bend) / 60.0) ** 2)) * (x / 900.0)
    top = 26.0 * math.exp(-(((x - 610.0) / 110.0) ** 2 + ((y - 150.0) / 80.0) ** 2))
    return 868.3 - 0.052 * x + 9.0 * math.sin(x / 120.0) * math.cos(y / 105.0) + top - valley


def contour(z):
    """The lines at height z, each its points, one that closes with its first point again at its end."""
    nx, ny = int(WIDE / CELL), int(HIGH / CELL)
    h = [[ground(i * CELL, j * CELL) - z for i in range(nx + 1)] for j in range(ny + 1)]
    links = {}

    def on(a, b):
        """The place on grid edge a-b where the ground is at z, by the edge, so two cells name it alike."""
        (i, j), (k, m) = a, b
        t = h[j][i] / (h[j][i] - h[m][k])
        return ((a, b), ((i + (k - i) * t) * CELL, (j + (m - j) * t) * CELL))

    at = {}
    for j in range(ny):
        for i in range(nx):
            # Two triangles a cell: a line through each has no doubt about which way it goes.
            for tri in (((i, j), (i + 1, j), (i + 1, j + 1)), ((i, j), (i + 1, j + 1), (i, j + 1))):
                cut = []
                for a, b in ((tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])):
                    if (h[a[1]][a[0]] < 0) != (h[b[1]][b[0]] < 0):
                        key, p = on(*sorted((a, b)))
                        at[key] = p
                        cut.append(key)
                if len(cut) == 2:
                    links.setdefault(cut[0], []).append(cut[1])
                    links.setdefault(cut[1], []).append(cut[0])
    lines = []
    seen = set()
    for start in sorted(links, key=lambda k: (len(links[k]), k)):
        if start in seen:
            continue
        line, k = [start], start
        seen.add(start)
        while True:
            ahead = [n for n in links[k] if n not in seen]
            if not ahead:
                break
            k = ahead[0]
            seen.add(k)
            line.append(k)
        if len(line) > 3 and start in links[line[-1]]:
            line.append(start)
        lines.append([at[k] for k in line])
    return lines


def broken(line, gap):
    """The line's two pieces with `gap` metres taken out of its middle, and the middle with the way the line goes there."""
    along = [0.0]
    for a, b in zip(line, line[1:]):
        along.append(along[-1] + math.dist(a, b))
    lo, hi = along[-1] / 2 - gap / 2, along[-1] / 2 + gap / 2

    def point(s):
        for (a, b), (p, q) in zip(zip(line, line[1:]), zip(along, along[1:])):
            if p <= s <= q and q > p:
                t = (s - p) / (q - p)
                return (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
        return line[-1]

    a, b = point(lo), point(hi)
    first = [p for p, s in zip(line, along) if s < lo - 0.01] + [a]
    last = [b] + [p for p, s in zip(line, along) if s > hi + 0.01]
    return first, last, point(along[-1] / 2), math.degrees(math.atan2(b[1] - a[1], b[0] - a[0]))


def gaps(line, gap, every):
    """The line in pieces with `gap` metres taken out about every `every` metres, and the middle of each gap with the way
    the line goes there. A line that closes stays whole when it is too short to break."""
    along = [0.0]
    for a, b in zip(line, line[1:]):
        along.append(along[-1] + math.dist(a, b))
    count = int(along[-1] / every + 0.5)
    if count == 0 or along[-1] < 4 * gap:
        return [line], []
    cuts = [(k + 0.5) * along[-1] / count for k in range(count)]

    def point(s):
        for (a, b), (p, q) in zip(zip(line, line[1:]), zip(along, along[1:])):
            if p <= s <= q and q > p:
                t = (s - p) / (q - p)
                return (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
        return line[-1]

    bounds = [0.0] + [s for c in cuts for s in (c - gap / 2, c + gap / 2)] + [along[-1]]
    pieces = []
    for lo, hi in zip(bounds[::2], bounds[1::2]):
        pieces.append([point(lo)] + [p for p, s in zip(line, along) if lo + 0.01 < s < hi - 0.01] + [point(hi)])
    if line[0] == line[-1]:
        # Its first piece and its last are one, over where the line happens to begin.
        pieces = [pieces[-1] + pieces[0][1:]] + pieces[1:-1]
    words = []
    for c in cuts:
        a, b = point(c - gap / 2), point(c + gap / 2)
        words.append((((a[0] + b[0]) / 2, (a[1] + b[1]) / 2), math.degrees(math.atan2(b[1] - a[1], b[0] - a[0]))))
    return pieces, words


def main(path, winding):
    global WIDE, HIGH, CELL, ground
    if winding:
        WIDE, HIGH, CELL, ground = 900.0, 600.0, 7.5, valleys
    out = []

    def put(*pairs):
        for code, value in pairs:
            out.append(str(code))
            out.append(f"{value:.3f}" if isinstance(value, float) else str(value))

    def polyline(layer, pts):
        closed = len(pts) > 3 and pts[0] == pts[-1]
        pts = pts[:-1] if closed else pts
        put((0, "LWPOLYLINE"), (8, layer), (90, len(pts)), (70, 1 if closed else 0), (38, 0.0))
        for x, y in pts:
            put((10, x), (20, y))

    put((0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1015"), (9, "$INSUNITS"), (70, 6), (0, "ENDSEC"))
    put((0, "SECTION"), (2, "TABLES"), (0, "TABLE"), (2, "LAYER"), (70, 5))
    for name, color, weight in (("0", 7, -3), (MINOR, 33, 13), (MAJOR, 32, 35), (TEXT, 32, 18), (FRAME, 7, 25)):
        put((0, "LAYER"), (2, name), (70, 0), (62, color), (6, "CONTINUOUS"), (370, weight))
    put((0, "ENDTAB"), (0, "ENDSEC"), (0, "SECTION"), (2, "ENTITIES"))
    for z in range(700, 1000, 5) if winding else []:
        for line in contour(float(z)):
            if sum(math.dist(a, b) for a, b in zip(line, line[1:])) < 20.0:
                continue
            pieces, words = gaps(line, 15.0, 350.0)
            for piece in pieces:
                polyline(MAJOR, piece)
            for (x, y), turn in words:
                turn = (turn + 90.0) % 180.0 - 90.0
                put((0, "TEXT"), (8, TEXT), (10, x), (20, y), (30, 0.0), (40, 4.0), (1, z), (50, turn))
                put((72, 1), (73, 2), (11, x), (21, y), (31, 0.0))
    for z in [] if winding else range(90, 130):
        major = z % 5 == 0
        for n, line in enumerate(contour(float(z))):
            long = sum(math.dist(a, b) for a, b in zip(line, line[1:]))
            if long < 4.0:
                continue
            if major and long > 30.0 and line[0] != line[-1]:
                first, last, (x, y), turn = broken(line, 4.0)
                polyline(MAJOR, first)
                polyline(MAJOR, last)
                turn = (turn + 90.0) % 180.0 - 90.0
                put((0, "TEXT"), (8, TEXT), (10, x), (20, y), (30, 0.0), (40, 1.2), (1, z), (50, turn))
                put((72, 1), (73, 2), (11, x), (21, y), (31, 0.0))
            elif z % 7 == 0 and n == 0:
                # Some programs write a contour in pieces that touch.
                half = len(line) // 2
                polyline(MAJOR if major else MINOR, line[: half + 1])
                polyline(MAJOR if major else MINOR, line[half:])
            else:
                polyline(MAJOR if major else MINOR, line)
    polyline(FRAME, [(-5.0, -5.0), (WIDE + 5, -5.0), (WIDE + 5, HIGH + 5), (-5.0, HIGH + 5), (-5.0, -5.0)])
    put((0, "ENDSEC"), (0, "EOF"))
    with open(path, "w", encoding="ascii", newline="\n") as f:
        f.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main(sys.argv[-1], "--valleys" in sys.argv)
