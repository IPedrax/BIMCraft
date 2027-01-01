#!/usr/bin/env python3
"""Icons to start a new one from, one of each kind. Writes them to the folder given (never over the masters by itself):

    python3 tools/icons/examples.py /tmp/icons"""
import sys

from icon import A1, A2, A3, ACC, FLAT_PITCH, G1, G2, G3, GRY, K, LINE, PITCH, Icon


def wall():
    """A solid: one box, the accent on the face the tool is about."""
    i = Icon("Wall", 56)
    i.box(0, 0, 0, 36, 8, 24, (G1, G2, A2))
    return i


def window():
    """An object with its part: a grey frame, the panes in the accent, each pane's outline a little thinner."""
    i = Icon("Window", 56)
    i.box(0, 0, 0, 32, 6, 28, GRY)
    for x0, x1 in ((3, 14.6), (17.4, 29)):
        for z0, z1, colour in ((3, 12.4, A2), (15.4, 25, A1)):
            i.face([(x0, 0, z0), (x1, 0, z0), (x1, 0, z1), (x0, 0, z1)], colour, 1.7)
    return i


def stair():
    """A repeated part, painted from the back forwards so each step covers the one behind."""
    i = Icon("Stair", 56)
    steps, tread, wide = 4, 7.6, 20
    side = []
    for k in range(steps):
        side += [(k * tread, 0, k * tread), (k * tread, 0, (k + 1) * tread)]
    side += [(steps * tread, 0, steps * tread), (steps * tread, 0, 0)]
    for k in reversed(range(steps)):
        x, z = k * tread, (k + 1) * tread
        i.face([(x, 0, z), (x + tread, 0, z), (x + tread, wide, z), (x, wide, z)], A1)
        i.face([(x, 0, z - tread), (x, wide, z - tread), (x, wide, z), (x, 0, z)], G2)
    i.face(side, G3)
    return i


def roof():
    """A roof: its slope faces right, at PITCH. The house is grey, the roof the accent."""
    i = Icon("Roof")
    long, wide, wall, over, thick, end = 28, 26, 8, 4, 4, 3.5
    half = wide / 2
    ridge, eave = wall + PITCH * half, wall - PITCH * over
    i.face([(0, 0, 0), (0, wide, 0), (0, wide, wall), (0, half, ridge), (0, 0, wall)], G2)
    i.face([(0, 0, 0), (long, 0, 0), (long, 0, wall), (0, 0, wall)], G3)
    a, b = -end, long + end
    i.face([(a, -over, eave + thick), (b, -over, eave + thick), (b, half, ridge + thick), (a, half, ridge + thick)], A1)
    i.face([(a, -over, eave), (b, -over, eave), (b, -over, eave + thick), (a, -over, eave + thick)], A3)
    front = [(-over, eave), (-over, eave + thick), (half, ridge + thick), (wide + over, eave + thick), (wide + over, eave), (half, ridge)]
    i.face([(a, y, z) for y, z in front], A2)
    return i


def attach():
    """An action: the grey object it works on, and an accent arrow for what happens."""
    i = Icon("Attach", 54)

    def under(x):
        return -FLAT_PITCH * x + 6.5

    i.poly([(7, under(7)), (21, under(21)), (21, 13), (7, 13)], G2)
    i.poly([(-3, under(-3) - 6.5), (33, under(33) - 6.5), (33, under(33)), (-3, under(-3))], G1)
    i.line([(33, 12), (33, -12)], A2, 3)
    i.line([(27.5, -6), (33, -12), (38.5, -6)], A2, 3)
    return i


def section():
    """A drawing symbol: flat, as it is printed. Its bare lines are LINE, 3 units wide, with no outline."""
    i = Icon("Section", 58)
    r = 15.5
    for a, b in ((r, 29), (34.5, 36), (41.5, 48)):
        i.line([(0, a), (0, b)], LINE, 3)
    i.poly([(0, -1.85 * r), (1.85 * r, 0), (0, 1.85 * r)], A2, 1.6)
    i.dot((0, 0), r, G1, 1.6)
    i.line([(-r, 0), (r, 0)], K, 1.8)
    return i


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    for icon in (wall(), window(), stair(), roof(), attach(), section()):
        icon.save(sys.argv[1])
