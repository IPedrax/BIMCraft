#!/usr/bin/env python3
"""Draws, checks and shows BIMCraft's large (32 px) icons. How to draw one: docs/areas/icons.md.

    python3 tools/icons/icon.py check                      every master: its colours, and that it stays in its cell
    python3 tools/icons/icon.py sheet out.png Roof Wall    enlarged and at actual size, on a dark and a light ribbon

Needs PyGObject with librsvg, and pycairo (Fedora: python3-gobject librsvg2 python3-cairo)."""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
MASTERS = os.path.join(ROOT, "crates/ui-egui/assets/icons/32")

# The only colours a master may use: `crates/ui-egui/src/icons/colours.rs` puts the frame's own in their place.
A1, A2, A3 = "#62A5F5", "#3A88EE", "#2D70CB"  # the accent: top, left (or front) and right faces
G1, G2, G3 = "#8DA3C3", "#6D81A2", "#546782"  # the tinted grey: top, left and right faces
LINE = "#8C95A3"  # line work on the bare ribbon
K = "#1F2021"  # outlines
WHITE = "#FFFFFF"  # lettering on an accent face
COLOURS = {A1, A2, A3, G1, G2, G3, LINE, K, WHITE}
ACC, GRY = (A1, A2, A3), (G1, G2, G3)

BOX = 64  # the drawing's units; it is shown at 32 px, so 2 units are a pixel
OUTLINE = 2.0  # one pixel
PITCH = 1.1  # every roof's rise over its run, in the axonometry
FLAT_PITCH = PITCH * 0.8165  # the same roof seen square on, in an elevation: 42 degrees


def P(x, y, z=0):
    """The axonometry: x runs up to the right, y up to the left, z up. What faces the viewer has the least x and y."""
    return (x - y, -0.5 * (x + y) - z)


class Icon:
    """Shapes painted in order, back to front, in any units: `save` scales them to `fit` of the 64 and centres them."""

    def __init__(self, name, fit=57):
        self.name, self.fit, self.items = name, fit, []

    def poly(self, points, fill, width=OUTLINE):
        """A flat shape. y runs down."""
        self.items.append(("poly", list(points), fill, width))

    def line(self, points, colour, width):
        self.items.append(("line", list(points), colour, width))

    def dot(self, centre, radius, fill, width=OUTLINE):
        self.items.append(("dot", centre, radius, fill, width))

    def face(self, points, fill, width=OUTLINE):
        """A face in space, of points (x, y, z)."""
        self.poly([P(*p) for p in points], fill, width)

    def box(self, x0, y0, z0, x1, y1, z1, colours):
        """A box's three faces that show, in (top, left, right)."""
        top, left, right = colours
        self.face([(x0, y0, z0), (x0, y1, z0), (x0, y1, z1), (x0, y0, z1)], left)
        self.face([(x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (x0, y0, z1)], right)
        self.face([(x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)], top)

    def svg(self, fit):
        points = []
        for kind, a, b, *_ in self.items:
            points += [(a[0] - b, a[1] - b), (a[0] + b, a[1] + b)] if kind == "dot" else a
        xs, ys = [p[0] for p in points], [p[1] for p in points]
        k = fit / max(max(xs) - min(xs), max(ys) - min(ys))
        cx, cy = (max(xs) + min(xs)) / 2, (max(ys) + min(ys)) / 2

        def at(p):
            return f"{BOX / 2 + (p[0] - cx) * k:.2f} {BOX / 2 + (p[1] - cy) * k:.2f}"

        out = [
            f'<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 {BOX} {BOX}">',
            f"<title>{self.name}</title>",
            '<g fill="none" stroke-linejoin="round" stroke-linecap="round">',
        ]
        for kind, a, *rest in self.items:
            if kind == "dot":
                radius, fill, width = rest
                x, y = at(a).split()
                out.append(f'<circle cx="{x}" cy="{y}" r="{radius * k:.2f}" fill="{fill}" stroke="{K}" stroke-width="{width}"/>')
                continue
            d = "M" + " L".join(at(p) for p in a)
            colour, width = rest
            if kind == "poly":
                out.append(f'<path d="{d}Z" fill="{colour}" stroke="{K}" stroke-width="{width}"/>')
            else:
                out.append(f'<path d="{d}" stroke="{colour}" stroke-width="{width}"/>')
        return "\n".join([*out, "</g>", "</svg>", ""])

    def save(self, folder=MASTERS):
        """Writes the master, made smaller if its outline would touch the cell's edge."""
        fit = self.fit
        while spill(self.svg(fit)) >= 6 and fit > 40:
            fit -= 0.5
        with open(os.path.join(folder, f"{self.name}.svg"), "w") as f:
            f.write(self.svg(fit))


def draw(context, svg, x, y, side):
    import gi

    gi.require_version("Rsvg", "2.0")
    from gi.repository import Rsvg

    cell = Rsvg.Rectangle()
    cell.x, cell.y, cell.width, cell.height = x, y, side, side
    Rsvg.Handle.new_from_data(svg.encode()).render_document(context, cell)


def spill(svg):
    """The most ink (of 255) in the outermost pixels at 32 px. The app's test allows less than 40."""
    import cairo

    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, 32, 32)
    draw(cairo.Context(surface), svg, 0, 0, 32)
    surface.flush()
    ink, row = bytes(surface.get_data()), surface.get_stride()
    edge = [(i, j) for i in range(32) for j in (0, 31)]
    return max(max(ink[y * row + x * 4 + 3], ink[x * row + y * 4 + 3]) for x, y in edge)


def master(name):
    with open(os.path.join(MASTERS, f"{name}.svg")) as f:
        return f.read()


def check():
    wrong = 0
    names = sorted(f[:-4] for f in os.listdir(MASTERS) if f.endswith(".svg"))
    for name in names:
        svg = master(name)
        others = set(re.findall(r'(?:fill|stroke)="([^"]*)"', svg)) - COLOURS - {"none"}
        said = [f"colours not in the palette: {', '.join(sorted(others))}"] if others else []
        if (ink := spill(svg)) >= 40:
            said.append(f"runs over its cell ({ink} of 255 at the edge)")
        if not os.path.exists(os.path.join(MASTERS, "../16", f"{name}.svg")):
            said.append("has no 16 px drawing")
        if said:
            wrong += 1
            print(f"{name}: {'; '.join(said)}")
    print(f"{len(names)} masters, {wrong} to fix")
    return wrong


def sheet(out, names):
    import cairo

    side, high = 220, 270
    surface = cairo.ImageSurface(cairo.FORMAT_RGB24, side * len(names), high * 2)
    c = cairo.Context(surface)
    for row, (ground, ink) in enumerate([((39, 43, 52), 0.9), ((250, 251, 253), 0.1)]):
        c.set_source_rgb(*(v / 255 for v in ground))
        c.rectangle(0, row * high, side * len(names), high)
        c.fill()
        for i, name in enumerate(names):
            draw(c, master(name), i * side + 10, row * high + 10, 192)
            draw(c, master(name), i * side + 10, row * high + 222, 32)
            c.set_source_rgb(ink, ink, ink)
            c.move_to(i * side + 52, row * high + 243)
            c.show_text(name)
    surface.write_to_png(out)


if __name__ == "__main__":
    if sys.argv[1:] == ["check"]:
        sys.exit(1 if check() else 0)
    elif len(sys.argv) > 3 and sys.argv[1] == "sheet":
        sheet(sys.argv[2], sys.argv[3:])
    else:
        sys.exit(__doc__)
