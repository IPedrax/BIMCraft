"""Baths of every shape, and shower trays on their own. A bath against a wall has it at y = 0; one for a corner has the corner at
(Width / 2, 0), or at the left when it isn't Right Hand; one that stands free is centred on the origin."""
from connections import cold, flat, hot, pipe, power, two, waste
from kit import arc
from kit import family as whole

BATHS, TRAYS = "Bathroom/Baths", "Bathroom/Shower Trays"
METAL = "@Bath=Glazed Ceramic, @Metal=Brushed Steel"

# A tub between two closures: `out(i, z)`, its outline moved in by i, and `inn(s, z)`, its hollow from the rim (0) to the bottom (1)
TUB = """
fn tub_(out, inn, h, deep, foot, m) {
    vessel([out.call(foot, 0), out.call(foot, h - 48), out.call(4, h - 44), out.call(0, h - 38), out.call(0, h - 6), out.call(6, h)],
        [inn.call(0.0, h), inn.call(0.06, h - 12), inn.call(0.3, h - deep * 0.45), inn.call(0.62, h - deep * 0.85), inn.call(1.0, h - deep)], 0, m, m)
}
// a waste in its bottom and an overflow's rosette
fn plug(x, y, z) { [cyl(x, y, 34, z - 2, z + 4), cyl(x, y, 20, z + 4, z + 9)] }
"""


def family(folder, name, params, code, types, joins, seen=None):
    """A family whose plan shows its waste, which its hollow would cover: a plan draws the solids by their tops."""
    whole(folder, name, params, code, types, symbols=[arc(j["at"][0], j["at"][1], 34 if folder == BATHS else 45, 0, 360) for j in (seen if seen is not None else [j for j, _ in flat(joins) if j["name"] == "Waste"])], joins=joins)


def drain(x, y, back):
    return waste((x, y, -60), "-z", 40, back)


family(BATHS, "Rectangular Bath", f"Length=1700, Width=700, Height=540, {METAL}", TUB + """
// its waste at the left, a sloping back at the right
let l = p.Length;
let deep = 400;
let q = [[-l / 2, -w], [l / 2, -w], [l / 2, 0], [-l / 2, 0]];
let inn = |s, z| edge([[-l / 2 + 70 + s * 70, -w + 60 + s * 65], [l / 2 - 65 - s * 330, -w + 60 + s * 65], [l / 2 - 65 - s * 330, -60 - s * 65], [-l / 2 + 70 + s * 70, -60 - s * 65]], [90, 150, 150, 90], 0, z);
o.push(tub_(|i, z| edge(q, 16, i, z), inn, h, deep, 14, $Bath));
o.push(mt(plug(-l / 2 + 260, -w / 2, h - deep), $Metal));
o.push(cyl(0, 0, 32, 0, 12).rotate_y(90).move(-l / 2 + 84, -w / 2, h - 90).material($Metal));
""", "1700 x 700: ; 1700 x 750: Width=750; 1600 x 700: Length=1600; 1500 x 700: Length=1500; 1400 x 700: Length=1400; 1800 x 800: Length=1800, Width=800; 1200 x 700: Length=1200",
       joins=[drain("-Length / 2 + 260", "-Width / 2", 80)])

family(BATHS, "Twin-Ended Bath", f"Length=1800, Width=800, Height=560, {METAL}", TUB + """
// a sloping back at both ends, waste and taps in the middle of the wall's side
let l = p.Length;
let deep = 420;
let q = [[-l / 2, -w], [l / 2, -w], [l / 2, 0], [-l / 2, 0]];
let inn = |s, z| edge([[-l / 2 + 65 + s * 260, -w + 60 + s * 65], [l / 2 - 65 - s * 260, -w + 60 + s * 65], [l / 2 - 65 - s * 260, -110 - s * 65], [-l / 2 + 65 + s * 260, -110 - s * 65]], 170, 0, z);
o.push(tub_(|i, z| edge(q, 16, i, z), inn, h, deep, 14, $Bath));
o.push(mt(plug(0, -w / 2 - 30, h - deep), $Metal));
o.push(mt(tap(0, -55, h, 160, 170), $Metal));
for x in [-110, 110] { o.push(mt([cyl(x, -55, 26, h, h + 10), cyl(x, -55, 14, h + 10, h + 55), bx(x - 32, -62, h + 55, x + 32, -48, h + 67)], $Metal)); }
""", "1800 x 800: ; 1700 x 750: Length=1700, Width=750; 1900 x 900: Length=1900, Width=900; 2000 x 1000: Length=2000, Width=1000",
       joins=[drain(0, "-Width / 2 - 30", 80), two(0, -55, -60, "-z", back=80, gap=110)])

family(BATHS, "Oval Drop-In Bath", "Length=1700, Width=800, Height=560, Surround Length=2000, Surround Width=1000, @Bath=Glazed Ceramic, @Surround=Pale Stone, @Metal=Brass", """
// an oval let into a stone deck
let a = p.Length / 2.0;
let b = w / 2.0;
let u = p.Surround_Length / 2.0;
let v = p.Surround_Width;
let y = -v / 2.0;
let oval = |i, z| el(0, y, a - i, b - i, z);
o.push(extrude(rect(-u, -v, u, 0).hole(polygon(oval.call(18, 0).map(|q| [q[0], q[1]]))), 0, h - 14).material($Surround));
o.push(vessel([oval.call(20, h - 460), oval.call(20, h - 14), oval.call(0, h - 14), oval.call(0, h - 4), oval.call(8, h)], [oval.call(45, h), oval.call(60, h - 20), oval.call(110, h - 200), oval.call(170, h - 370), oval.call(240, h - 420)], 0, $Bath, $Bath));
o.push(mt([cyl(0, y, 34, h - 422, h - 415)], $Metal));
o.push(mt(tap(-u + 170, y + 60, h - 14, 200, 1).slice(0, 1), $Metal));
o.push(mt([rod([[-u + 70, y, h - 14], [-u + 70, y, h + 190], [-u + 330, y, h + 190], [-u + 330, y, h + 150]], 13)], $Metal));
for s in [-1, 1] { o.push(mt([cyl(-u + 70, y + s * 130, 28, h - 14, h - 2), cyl(-u + 70, y + s * 130, 15, h - 2, h + 50), bx(-u + 38, y + s * 130 - 7, h + 50, -u + 102, y + s * 130 + 7, h + 63)], $Metal)); }
""".replace("o.push(mt(tap(-u + 170, y + 60, h - 14, 200, 1).slice(0, 1), $Metal));\n", ""),
       "1700: ; 1500: Length=1500, Width=750, Surround Length=1800, Surround Width=900; 1800 Dark Stone: Length=1800, Width=850, Surround Length=2200, Surround Width=1100, Surround=Dark Stone",
       joins=[drain(0, "-Surround Width / 2", 180), hot(("-Surround Length / 2 + 70", "-Surround Width / 2 - 130", -60), "-z", back=80), cold(("-Surround Length / 2 + 70", "-Surround Width / 2 + 130", -60), "-z", back=80)])

family(BATHS, "Corner Bath", f"Width=1400, Height=560, {METAL}", TUB + """
// two sides on the walls, its front a curve between them, a seat in the corner
let a = w / 2.0;
let deep = 430;
let c = w * 0.42;
let q = [[a, -w], [a, 0], [-a, 0], [-a, -w + c]];
for i in 1..8 { let t = i / 8.0; let e = 2 * t * (1 - t); q.push([-a * (1 - t) * (1 - t) + e * (-a + c * 0.22) + t * t * (a - c), (-w + c) * (1 - t) * (1 - t) + e * (-w + c * 0.22) - t * t * w]); }
q.push([a - c, -w]);
let rad = [20, 20, 20, 0]; for i in 0..8 { rad.push(0); }
let k = w * 0.5;
let hollow = |s, z| { let g = []; for i in 0..q.len() { g.push(q[i]); } edge(g, [160, 420, 160, 0, 0, 0, 0, 0, 0, 0, 0, 0], 75 + s * 130, z) };
o.push(tub_(|i, z| edge(q, rad, i, z), hollow, h, deep, 16, $Bath));
o.push(mt(plug(-a + w * 0.52, -w * 0.5, h - deep), $Metal));
o.push(mt(tap(a - 230, -45, h, 160, 190), $Metal));
""", "1400 x 1400: ; 1200 x 1200: Width=1200; 1500 x 1500: Width=1500", joins=[drain("Width * 0.02", "-Width / 2", 80), two("Width / 2 - 230", -45, -60, "-z", back=80, gap=25)])

def outward(join):
    """Along +x, or -x when it isn't Right Hand."""
    join[0]["direction"] = ["if(Right Hand, 1, -1)", 0, 0]
    return join


HAND = "if !p.Right_Hand { o = o.map(|s| mir(s)); }\n"


def side(x):
    """A place across the bath, on the side it is for."""
    return f"if(Right Hand, {x}, -({x}))"


family(BATHS, "Offset Corner Bath", f"Length=1600, Width=1000, End Width=600, Height=560, ?Right Hand=yes, {METAL}", TUB + """
// wide at the corner, narrow at its other end, its front a long slant
let a = p.Length / 2.0;
let e = p.End_Width;
let deep = 420;
let q = [[a, -w], [a, 0], [-a, 0], [-a, -e], [a - w * 0.62, -w]];
o.push(tub_(|i, z| edge(q, [120, 16, 16, 90, 260], i, z), |s, z| edge(q, [200, 170, 170, 170, 320], 70 + s * 105, z), h, deep, 14, $Bath));
o.push(mt(plug(a - w * 0.5, -w * 0.48, h - deep), $Metal));
o.push(mt(tap(a - w * 0.5, -40, h, 160, 180), $Metal));
""" + HAND, "1600 x 1000 Right: ; 1600 x 1000 Left: Right Hand=no; 1500 x 900 Right: Length=1500, Width=900, End Width=550; 1500 x 900 Left: Length=1500, Width=900, End Width=550, Right Hand=no; 1700 x 1100 Right: Length=1700, Width=1100, End Width=700",
       joins=[drain(side("Length / 2 - Width * 0.5"), "-Width * 0.48", 80), hot((side("Length / 2 - Width * 0.5 - 25"), -40, -60), "-z", back=80), cold((side("Length / 2 - Width * 0.5 + 25"), -40, -60), "-z", back=80)])

for name, front, screen in (
        ("P-Shaped Shower Bath", "let q = [[a, -w + 130], [a, 0], [-a, 0], [-a, -e], [a - 800, -e], [a - 640, -w + 40], [a - 420, -w - 0], [a - 180, -w + 10]];\nlet rad = [120, 14, 14, 14, 130, 130, 110, 110];\nlet soft = [130, 110, 90, 90, 140, 130, 110, 110];",
         "let g = edge(q, rad, 28, 0); let f = []; for i in 25..40 { f.push(g[i]); } for i in 0..3 { f.push(g[i]); }\nlet v = edge(q, rad, 36, 0); let e = []; for i in 25..40 { e.push(v[i]); } for i in 0..3 { e.push(v[i]); }\nfor i in 1..f.len() { o.push(extrude(polygon([[f[i - 1][0], f[i - 1][1]], [f[i][0], f[i][1]], [e[i][0], e[i][1]], [e[i - 1][0], e[i - 1][1]]]), h, h + glass).material($Glass)); }\nlet rail = f[f.len() - 1][1];\n"),
        ("L-Shaped Shower Bath", "let q = [[a, -w], [a, -w * 0.75], [a, -w / 2.0], [a, -w / 4.0], [a, 0], [-a, 0], [-a, -e], [a - 780, -e], [a - 780, -w]];\nlet rad = [30, 1, 1, 1, 14, 14, 14, 30, 30];\nlet soft = [70, 1, 1, 1, 70, 70, 70, 40, 70];",
         "o.push(bx(a - 772, -w + 22, h, a - 5, -w + 30, h + p.Screen_Height).material($Glass));\no.push(bx(a - 772, -w + 30, h, a - 764, -w + 230, h + p.Screen_Height).material($Glass));\nlet rail = -w + 26;\n")):
    family(BATHS, name, f"Length=1700, Width=850, End Width=700, Height=540, Screen Height=1450, ?Right Hand=yes, {METAL}, @Glass=Clear Glass", TUB + f"""
// wider at the end one showers at, a glass screen round it
let a = p.Length / 2.0;
let e = p.End_Width;
let deep = 400;
let glass = p.Screen_Height;
{front}
o.push(tub_(|i, z| edge(q, rad, i, z), |s, z| edge(q, soft, 55 + s * 75, z), h, deep, 12, $Bath));
{screen}o.push(bx(a - 30, rail - 13, h, a, rail + 13, h + glass).material($Metal));
o.push(mt(plug(a - 330, -w * 0.5, h - deep), $Metal));
// at the wide end: a mixer bar and its shower on a riser
o.push(mt([rod([[a - 45, -w * 0.5 - 130, 950], [a - 45, -w * 0.5 + 130, 950]], 20), rod([[a - 45, -w * 0.5, 950], [a - 45, -w * 0.5, 2100], [a - 330, -w * 0.5, 2100], [a - 330, -w * 0.5, 2060]], 10), cyl(a - 330, -w * 0.5, 110, 2048, 2060)], $Metal));
for y in [-75, 75] {{ o.push(cyl(0, 0, 12, 0, 40).rotate_y(90).move(a - 40, -w * 0.5 + y, 950).material($Metal)); }}
""" + HAND, "1700 Right: ; 1700 Left: Right Hand=no; 1500 Right: Length=1500; 1500 Left: Length=1500, Right Hand=no",
           joins=[drain(side("Length / 2 - 330"), "-Width * 0.5", 80)] + [
               outward(pipe(n, k, "in", (side("Length / 2"), y, 950), "+x", 15, 0)) for n, k, y in (("Hot water", "hot", "-Width * 0.5 - 75"), ("Cold water", "cold", "-Width * 0.5 + 75"))])

family(BATHS, "Back-to-Wall Bath", f"Length=1700, Width=800, Height=580, @Outside=White Lacquer, {METAL}", TUB + """
// straight along the wall, its front corners round
let a = p.Length / 2.0;
let deep = 430;
let q = [[-a, -w], [a, -w], [a, 0], [-a, 0]];
let r = w * 0.7;
let c = [r, r, 12, 12];
let k = [r, r, 200, 200];
o.push(vessel([edge(q, c, 30, 0), edge(q, c, 30, 30), edge(q, c, 8, h * 0.7), edge(q, c, 0, h - 30), edge(q, c, 0, h - 5), edge(q, c, 5, h)],
    [edge(q, k, 48, h), edge(q, k, 60, h - 15), edge(q, k, 120, h - deep * 0.6), edge(q, k, 210, h - deep)], 3, $Outside, $Bath));
o.push(mt(plug(0, -w / 2, h - deep), $Metal));
""", "1700: ; 1500: Length=1500, Width=750; 1700 Sage: Outside=Sage Lacquer; 1800 Black: Length=1800, Outside=Black Steel", joins=[drain(0, "-Width / 2", 80)])

# those that stand free
FREE = """
// a tub over an outline: its outside flaring by `flare` from the floor, a thin rim, its hollow deep below it
fn free(q, r, h, deep, flare, rim, lean, outside, inside) {
    vessel([edge(q, r, flare + 12, 0), edge(q, r, flare, 25), edge(q, r, flare * 0.35, h * 0.5), edge(q, r, 0, h - 22), edge(q, r, 0, h - 5), edge(q, r, 5, h)],
        [edge(q, r, rim, h), edge(q, r, rim + 8, h - 12), edge(q, r, rim + lean * 0.45, h - deep * 0.6), edge(q, r, rim + lean, h - deep)], 3, outside, inside)
}
"""
CENTRE = [drain(0, 0, 80)]
FREES = "@Outside=White Lacquer, @Inside=Glazed Ceramic, @Metal=Brushed Steel"
family(BATHS, "Freestanding Rectangular Bath", f"Length=1700, Width=750, Height=580, {FREES}", TUB + FREE + """
let a = p.Length / 2.0;
let b = w / 2.0;
o.push(free([[-a, -b], [a, -b], [a, b], [-a, b]], 60, h, 430, 18, 28, 110, $Outside, $Inside));
o.push(mt(plug(0, 0, h - 430), $Metal));
""", "1700: ; 1500: Length=1500, Width=700; 1800 Stone: Length=1800, Width=800, Outside=Pale Stone; 1700 Dark: Outside=Dark Stone", joins=CENTRE)
family(BATHS, "Round Bath", f"Diameter=1500, Height=600, {FREES}", TUB + FREE + """
let r = p.Diameter / 2.0;
let q = []; for i in 0..32 { q.push([r * cosd(i * 11.25), r * sind(i * 11.25)]); }
o.push(free(q, 0, h, 450, 90, 35, 190, $Outside, $Inside));
o.push(mt(plug(0, 0, h - 450), $Metal));
""", "1500: ; 1300: Diameter=1300; 1800: Diameter=1800; 1500 Terracotta: Outside=Terracotta", joins=CENTRE)
family(BATHS, "Polygonal Bath", f"Across Flats=1600, #Sides=6, Height=580, {FREES}", TUB + FREE + """
let n = max(p.Sides, 3);
let r = p.Across_Flats / 2.0 / cosd(180.0 / n);
let q = []; for i in 0..n { let t = (i + 0.5) * 360.0 / n; q.push([r * cosd(t), r * sind(t)]); }
o.push(free(q, 45, h, 440, 25, 55, 130, $Outside, $Inside));
o.push(mt(plug(0, 0, h - 440), $Metal));
""", "Hexagonal: ; Octagonal: Sides=8; Octagonal 1400: Sides=8, Across Flats=1400; Hexagonal Ink: Outside=Ink Blue Lacquer", joins=CENTRE)
family(BATHS, "Pebble Bath", f"Length=1750, Width=950, Height=560, {FREES}", TUB + FREE + """
// an egg: wider at the end one leans on
let a = p.Length / 2.0;
let b = w / 2.0;
let q = []; for i in 0..32 { let t = i * 11.25; let c = cosd(t); q.push([a * c, b * sind(t) * (0.86 + 0.14 * c - 0.0 * c * c)]); }
o.push(free(q, 0, h, 420, 110, 40, 170, $Outside, $Inside));
o.push(mt(plug(-a * 0.25, 0, h - 420), $Metal));
""", "1750: ; 1600: Length=1600, Width=850; 1750 Clay: Outside=Clay Lacquer", joins=[drain("-Length * 0.125", 0, 80)])

SKIRT = """
// a tub whose rim follows `rise(c)`, c from -1 at the left end to 1 at the right
fn boat(a, b, h, deep, base, rise, thick, outside, inside) {
    let at = |k, m, z, share| { let q = []; for i in 0..32 { let t = i * 11.25; let c = cosd(t); let s = sind(t); q.push([a * k * (if c < 0 { -1 } else { 1 }) * abs(c) ** 0.86, b * m * (if s < 0 { -1 } else { 1 }) * abs(s) ** 0.86, z + share * rise.call(c)]); } q };
    let e = thick / b;
    vessel([at.call(0.60, 0.55, base, 0), at.call(0.68, 0.64, base + 30, 0), at.call(0.88, 0.88, base + (h - base) * 0.5, 0.25), at.call(0.965, 0.96, h - 30, 1), at.call(1.0, 1.0, h - 22, 1), at.call(1.01, 1.02, h - 8, 1), at.call(1.0, 1.0, h, 1)],
        [at.call(1 - e * 0.5, 1 - e, h, 1), at.call(0.95 - e * 0.5, 0.95 - e, h - 14, 1), at.call(0.84, 0.80, h - deep * 0.5, 0.35), at.call(0.62, 0.55, h - deep, 0)], 3, outside, inside)
}
"""
family(BATHS, "Slipper Bath", f"Length=1650, Width=760, Height=580, Raised End=200, {FREES}", TUB + SKIRT + """
// one end high, to lean on
let up = p.Raised_End;
o.push(boat(p.Length / 2.0, w / 2.0, h, 420, 0, |c| if c > 0 { up * c * c } else { 0.0 }, 45, $Outside, $Inside));
o.push(mt(plug(-p.Length * 0.12, 0, h - 420), $Metal));
""", "1650: ; 1500: Length=1500, Width=720; 1650 Moss: Outside=Sage Lacquer", joins=[drain("-Length * 0.12", 0, 80)])
family(BATHS, "Clawfoot Bath", "Length=1700, Width=780, Height=600, Raised End=0, @Outside=White Lacquer, @Inside=Glazed Ceramic, @Metal=Brass", TUB + SKIRT + """
// iron, on four feet, its rim rolled, its waste's pipe in sight under it
let up = p.Raised_End;
let a = p.Length / 2.0;
let b = w / 2.0;
o.push(boat(a, b, h, 430, 130, |c| if c > 0 { up * c * c * 1.0 } else { 0.0 }, 45, $Outside, $Inside));
for x in [-1, 1] { for y in [-1, 1] {
    o.push(rod([[x * a * 0.5, y * b * 0.46, 200], [x * a * 0.55, y * b * 0.66, 120], [x * a * 0.57, y * b * 0.72, 40]], 20).material($Metal));
    o.push(stack([el(x * a * 0.575, y * b * 0.74, 38, 38, 0), el(x * a * 0.575, y * b * 0.74, 44, 44, 25), el(x * a * 0.575, y * b * 0.74, 24, 24, 55)]).material($Metal));
} }
o.push(mt(plug(-a * 0.3, 0, h - 430), $Metal));
""", "1700: ; 1500: Length=1500, Width=720; 1700 Slipper: Raised End=190; 1700 Black: Outside=Black Steel", joins=[drain("-Length * 0.15", 0, 215)])

family(BATHS, "Japanese Soaking Tub", "Length=1200, Width=800, Height=700, @Wood=Birch, @Metal=Brushed Steel", """
// deep, of upright staves held by two bands, with a seat inside
let a = p.Length / 2.0;
let b = w / 2.0;
let k = 40;
let n = max(floor(p.Length / 110.0).to_int(), 4);
let m = max(floor((w - 2 * k) / 110.0).to_int(), 3);
for i in 0..n { let x = -a + i * p.Length * 1.0 / n; for y in [-b, b - k] { o.push(bx(x + 0.5, y, 0, x + p.Length * 1.0 / n - 0.5, y + k, h).material($Wood)); } }
for i in 0..m { let y = -b + k + i * (w - 2.0 * k) / m; for x in [-a, a - k] { o.push(bx(x, y + 0.5, 0, x + k, y + (w - 2.0 * k) / m - 0.5, h).material($Wood)); } }
o.push(bx(-a + k, -b + k, 60, a - k, b - k, 100).material($Wood));
o.push(bx(a - k - 300, -b + k, 100, a - k, b - k, 360).material($Wood));
for z in [110, h - 160] { o.push(extrude(rect(-a - 4, -b - 4, a + 4, b + 4).hole(rect(-a, -b, a, b)), z, z + 32).material($Metal)); }
o.push(cyl(-a + 200, 0, 32, 100, 105).material($Metal));
""", "1200 x 800: ; 1500 x 850: Length=1500, Width=850; 1000 x 1000: Length=1000, Width=1000; 1200 Dark: Wood=Black Ash", joins=[drain("-Length / 2 + 200", 0, 125)])

family(BATHS, "Whirlpool Bath", f"Length=1800, Width=1200, Height=600, {METAL}, @Panel=White Lacquer", TUB + """
// for two, side by side, its jets in the walls and its pump behind the panel
let a = p.Length / 2.0;
let deep = 460;
let q = [[-a, -w], [a, -w], [a, 0], [-a, 0]];
let inn = |s, z| edge([[-a + 90 + s * 130, -w + 90 + s * 90], [a - 90 - s * 330, -w + 90 + s * 90], [a - 90 - s * 330, -130 - s * 90], [-a + 90 + s * 130, -130 - s * 90]], 200, 0, z);
o.push(tub_(|i, z| edge(q, 40, i, z), inn, h, deep, 14, $Bath));
o.push(bx(-a + 120, -w + 5, 40, a - 120, -w + 16, h - 70).material($Panel));
o.push(mt(plug(-a + 420, -w / 2, h - deep), $Metal));
for i in 0..5 { let x = -a + 420 + i * (2 * a - 1000) / 4.0; for s in [[-w + 120, 90], [-160, -90]] { o.push(cyl(0, 0, 28, 0, 14).rotate_x(s[1]).move(x, s[0] + if s[1] > 0 { 8 } else { -8 }, h - 235).material($Metal)); } }
for y in [-w * 0.35, -w * 0.65] { for z in [h - 180, h - 280] { o.push(cyl(0, 0, 24, 0, 60).rotate_y(-90).move(a - 135 - (h - z) * 0.32, y, z).material($Metal)); } }
o.push(bx(-90, -95, h, 90, -45, h + 5).material("Screen"));
o.push(mt(tap(-a + 330, -65, h, 170, 200), $Metal));
""", "1800 x 1200: ; 1700 x 900: Length=1700, Width=900; 2000 x 1500: Length=2000, Width=1500",
       joins=[drain("-Length / 2 + 420", "-Width / 2", 80), two("-Length / 2 + 330", -65, -60, "-z", back=80, gap=25), power(("Length / 2 - 200", -14, 200), load=1500)])

family(BATHS, "Walk-In Bath", f"Length=1300, Width=750, Height=950, {METAL}, @Glass=Frosted Glass", TUB + """
// with a door in its side and a seat: for those who can't step over a rim
let a = p.Length / 2.0;
let q = [[-a, -w], [a, -w], [a, 0], [-a, 0]];
o.push(vessel([edge(q, 30, 8, 0), edge(q, 30, 8, h - 40), edge(q, 30, 0, h - 34), edge(q, 30, 0, h)], [edge(q, 60, 55, h), edge(q, 60, 62, h - 15), edge(q, 60, 80, 170), edge(q, 60, 100, 140)], 0, $Bath, $Bath));
o.push(bx(a - 480, -w + 70, 150, a - 75, -70, 450).material($Bath));
o.push(rbox(-a + 170, -w - 10, 110, -a + 760, -w + 12, h - 45, 10).material($Bath));
o.push(bx(-a + 230, -w - 14, 260, -a + 700, -w - 9, h - 130).material($Glass));
o.push(rod([[-a + 720, -w - 10, h - 330], [-a + 720, -w - 55, h - 330], [-a + 720, -w - 55, h - 180], [-a + 720, -w - 10, h - 180]], 10).material($Metal));
o.push(cyl(-a + 300, -w / 2, 32, 140, 146).material($Metal));
o.push(rod([[a - 30, -w * 0.25, h], [a - 30, -w * 0.25, h + 110], [a - 30, -w * 0.75, h + 110], [a - 30, -w * 0.75, h]], 14).material($Metal));
o.push(mt(tap(-a + 220, -34, h, 150, 150), $Metal));
""", "1300: ; 1500: Length=1500; 1000 x 700: Length=1000, Width=700", joins=[drain("-Length / 2 + 300", "-Width / 2", 80), two("-Length / 2 + 220", -34, -60, "-z", back=80, gap=20)])

# ---- shower trays: their back on the wall, a corner's at the right
TRAY = """
// a tray over an outline: a flat rim, and a floor that falls to its waste
fn tray(q, r, h, rim, m) { vessel([edge(q, r, 3, 0), edge(q, r, 0, 4), edge(q, r, 0, h - 4), edge(q, r, 4, h)], [edge(q, r, rim, h), edge(q, r, rim + 14, h - 9), edge(q, r, rim + 120, h - 13)], 0, m, m) }
fn grate(x, y, z) { [cyl(x, y, 57, z - 14, z - 8), cyl(x, y, 42, z - 8, z - 6)] }
"""
TRAYED = "Height=40, @Tray=Glazed Ceramic, @Metal=Brushed Steel"


def trap(x, y):
    return [waste((x, y, -80), "-z", 90, 100)]


family(TRAYS, "Rectangular Shower Tray", f"Width=900, Depth=900, {TRAYED}", TRAY + """
o.push(tray([[-w / 2, -d], [w / 2, -d], [w / 2, 0], [-w / 2, 0]], 12, h, 45, $Tray));
o.push(mt(grate(0, if w > d * 1.2 { -d / 2 } else { -170 }, h), $Metal));
""", "; ".join(f"{a} x {b}: Width={a}, Depth={b}" for a, b in ((900, 900), (800, 800), (1000, 1000), (1200, 800), (1200, 900), (1400, 900), (1600, 900), (1700, 700)))
       + "; 1200 x 900 Dark: Width=1200, Depth=900, Height=30, Tray=Dark Stone", joins=trap(0, "if(Width > Depth * 1.2, -Depth / 2, -170)"))
family(TRAYS, "Quadrant Shower Tray", f"Width=900, Radius=550, {TRAYED}", TRAY + """
// its corner at the back right, a quarter circle in front
let a = w / 2.0;
let r = min(p.Radius, w - 20);
let q = [[a, -w], [a, 0], [-a, 0], [-a, -w + r]];
for i in 1..12 { let t = 180 + i * 7.5; q.push([-a + r + r * cosd(t), -w + r + r * sind(t)]); }
q.push([-a + r, -w]);
let c = [12, 12, 12]; for i in 0..13 { c.push(0); }
o.push(tray(q, c, h, 45, $Tray));
o.push(mt(grate(a - 200, -200, h), $Metal));
""", "900: ; 800: Width=800, Radius=500; 1000: Width=1000; 900 Dark: Tray=Dark Stone", joins=trap("Width / 2 - 200", -200))
family(TRAYS, "Offset Quadrant Shower Tray", f"Width=1200, Depth=800, Radius=550, ?Right Hand=yes, {TRAYED}", TRAY + """
let a = w / 2.0;
let r = min(p.Radius, min(w, d) - 20);
let q = [[a, -d], [a, 0], [-a, 0], [-a, -d + r]];
for i in 1..12 { let t = 180 + i * 7.5; q.push([-a + r + r * cosd(t), -d + r + r * sind(t)]); }
q.push([-a + r, -d]);
let c = [12, 12, 12]; for i in 0..13 { c.push(0); }
o.push(tray(q, c, h, 45, $Tray));
o.push(mt(grate(a - 220, -200, h), $Metal));
""" + HAND, "1200 x 800 Right: ; 1200 x 800 Left: Right Hand=no; 1200 x 900 Right: Depth=900; 1200 x 900 Left: Depth=900, Right Hand=no; 1000 x 800 Right: Width=1000; 1000 x 800 Left: Width=1000, Right Hand=no",
       joins=trap(side("Width / 2 - 220"), -200))
family(TRAYS, "Pentagonal Shower Tray", f"Width=900, Depth=900, Cut=450, {TRAYED}", TRAY + """
// its front corner cut across for the door
let a = w / 2.0;
let c = min(p.Cut, min(w, d) - 100);
o.push(tray([[-a + c, -d], [a, -d], [a, 0], [-a, 0], [-a, -d + c]], 12, h, 45, $Tray));
o.push(mt(grate(a - 200, -200, h), $Metal));
""", "900: ; 1000: Width=1000, Depth=1000, Cut=500; 800: Width=800, Depth=800, Cut=400", joins=trap("Width / 2 - 200", -200))
family(TRAYS, "Round Shower Tray", f"Diameter=1000, {TRAYED}", TRAY + """
let r = p.Diameter / 2.0;
let q = []; for i in 0..36 { q.push([r * cosd(i * 10), r * sind(i * 10)]); }
o.push(tray(q, 0, h, 50, $Tray));
o.push(mt(grate(0, 0, h), $Metal));
""", "1000: ; 1200 Stone: Diameter=1200, Tray=Pale Stone", joins=trap(0, 0))
family(TRAYS, "Linear Drain Shower Tray", "Width=1200, Depth=900, Height=30, @Tray=Dark Stone, @Metal=Brushed Steel", """
// flat, falling to a channel along the wall
o.push(rbox(-w / 2, -d, 0, w / 2, 0, h, 8).material($Tray));
o.push(bx(-w / 2 + 60, -115, h - 3, w / 2 - 60, -55, h + 1).material($Metal));
let n = max(floor((w - 180) / 40.0).to_int(), 2);
for i in 0..n { let x = -w / 2 + 90 + i * (w - 180.0) / (n - 1); o.push(bx(x - 12, -98, h, x + 12, -72, h + 1.6).material("Screen")); }
""", "1200 x 900: ; 1400 x 900: Width=1400; 1600 x 1000: Width=1600, Depth=1000; 1200 White: Tray=Glazed Ceramic", joins=trap(0, -85), seen=[])
family(TRAYS, "Raised Shower Tray", "Width=900, Depth=900, Height=150, @Tray=Glazed Ceramic, @Panel=White Lacquer, @Metal=Brushed Steel", TRAY + """
// on legs behind a panel, where the pipe can't go into the floor: its waste leaves at the back
o.push(tray([[-w / 2, -d], [w / 2, -d], [w / 2, 0], [-w / 2, 0]], 12, 45, 45, $Tray).map(|s| s.move(0, 0, h - 45)));
o.push(bx(-w / 2 + 12, -d + 12, 0, w / 2 - 12, -d + 24, h - 45).material($Panel));
for x in [-w / 2 + 12, w / 2 - 24] { o.push(bx(x, -d + 24, 0, x + 12, -4, h - 45).material($Panel)); }
o.push(mt(grate(0, -170, h), $Metal));
o.push(rod([[0, -170, h - 30], [0, -170, 55], [0, -20, 55]], 27).material("White Steel"));
""", "900 x 900: ; 800 x 800: Width=800, Depth=800; 1200 x 800: Width=1200, Depth=800", joins=[waste((0, 0, 55), "+y", 50, 40)], seen=[{"at": (0, -170)}])
