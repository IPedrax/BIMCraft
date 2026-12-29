"""Air: handling units, fan coils, fans and air terminals. What stands free or hangs from a slab is centred on the origin; air
goes through a unit from -x to +x, and out of a fan coil toward -y."""
from connections import cold, data, duct, heating, pipe, power, refrigerant, waste
from kit import arc, family, high, line

AIR, COILS, FANS, ENDS = "HVAC/Air Handling", "HVAC/Fan Coils", "HVAC/Fans", "HVAC/Air Terminals"
DASH = {"style": "Overhead Lines"}


def over(x, y, *more):
    """What hangs over a plan's cut: x by y about the origin (halves of its sides), dashed, with what else is drawn of it."""
    return [high(f"-({x})", f"-({y})", x, y), *more]


def dashed(*pts):
    return line(*pts, **DASH)


def cross(x, y):
    return [dashed((f"-({x})", f"-({y})"), (x, y)), dashed((f"-({x})", y), (x, f"-({y})"))]


# A casing of panels from x0 to x1, in a frame that stands a little proud at its edges and at each joint
CASING = """
fn casing(x0, x1, y0, y1, z0, z1, joints, skin, frame) {
    let k = 42;
    let e = 5;
    let q = [bx(x0, y0, z0, x1, y1, z1).material(skin)];
    for y in [y0, y1 - k] { for z in [z0, z1 - k] { q.push(bx(x0 - e, if y == y0 { y - e } else { y }, if z == z0 { z - e } else { z }, x1 + e, if y == y0 { y + k } else { y + k + e }, if z == z0 { z + k } else { z + k + e }).material(frame)); } }
    for x in joints { let a = max(x - k / 2.0, x0 - e); let b = min(x + k / 2.0, x1 + e);
        for y in [y0 - e, y1] { q.push(bx(a, y, z0, b, y + e, z1).material(frame)); }
        q.push(bx(a, y0, z1, b, y1, z1 + e).material(frame)); }
    q
}
// A door in a casing's front: its leaf, two handles, and a round window where it has one
fn door(x0, x1, y, z0, z1, glass, skin) {
    let q = [rbox(x0, y - 9, z0, x1, y, z1, 10).material(skin)];
    for z in [z0 + (z1 - z0) * 0.25, z0 + (z1 - z0) * 0.75] { q.push(bx(x1 - 55, y - 32, z - 45, x1 - 35, y - 9, z + 45).material("Black Steel")); }
    if glass { q.push(cyl(0, 0, 85, 0, 6).rotate_x(90).move((x0 + x1) / 2, y - 9, (z0 + z1) / 2).material("Black Steel")); q.push(cyl(0, 0, 68, 0, 3).rotate_x(90).move((x0 + x1) / 2, y - 15, (z0 + z1) / 2).material("Clear Glass")); }
    q
}
"""
# A fan seen from above: its ring, guard, hub and blades, on (x, y) at height z
ROTOR = """
fn rotor(x, y, z, r, up, ring) {
    let q = [extrude(ngon(r + r * 0.09, 32).hole(ngon(r, 32)), up).material(ring), cyl(0, 0, r - 1, 0, 4).material("Screen"), cyl(0, 0, r * 0.22, 4, up * 0.8).material("Black Steel")];
    for a in 0..6 { q.push(bx(r * 0.2, -r * 0.13, 0, r * 0.94, r * 0.13, 5).rotate_x(20).rotate_z(a * 60).move(0, 0, up * 0.5).material("Cast Iron")); }
    for k in [0.42, 0.72] { q.push(extrude(ngon(r * k + 5, 28).hole(ngon(r * k - 5, 28)), up - 5, up + 3).material("Black Steel")); }
    for a in 0..3 { q.push(bx(-r, -4, up - 5, r, 4, up + 2).rotate_z(a * 60).material("Black Steel")); }
    q.map(|s| s.move(x, y, z))
}
"""
LOOK = "@Casing=White Steel, @Frame=Galvanized Steel"
MID = "Base Height + Height / 2"

family(AIR, "Air Handling Unit", f"Length=4200, Width=1300, Height=1300, Base Height=150, Pipe Size=50, {LOOK}", CASING + """
let l = p.Length;
let b = p.Base_Height;
let y = -w / 2;
let at = [0, 0.24, 0.40, 0.55, 0.72, 1].map(|k| -l / 2 + k * l);
for s in [y + 10, w / 2 - 70] { o.push(bx(-l / 2, s, 0, l / 2, s + 60, b - 5).material($Frame)); }
for x in at { o.push(bx(min(max(x - 30, -l / 2), l / 2 - 60), y + 70, 20, min(max(x + 30, -l / 2 + 60), l / 2), w / 2 - 70, b - 5).material($Frame)); }
o.push(casing(-l / 2, l / 2, y, w / 2, b, b + h, at, $Casing, $Frame));
// the two coils' sections are fixed panels, their pipes through them
for i in [0, 3, 4] { o.push(door(at[i] + 55, at[i + 1] - 55, y - 5, b + 70, b + h - 70, i != 3, $Casing)); }
""", "5000 m3/h: ; 10000 m3/h: Length=5000, Width=1700, Height=1600, Pipe Size=65, Load=11000; 2500 m3/h: Length=3400, Width=1000, Height=950, Pipe Size=32, Load=2500",
       joins=[duct("Outside air", "outside_air", "in", ("-Length / 2 - 80", 0, MID), "-x", w="Width - 350", d="Height - 350", back=80),
              duct("Return air", "return_air", "in", ("-Length * 0.38", 0, "Base Height + Height + 85"), "+z", w="Length * 0.15", d="Width - 350", back=85),
              duct("Supply air", "supply_air", "out", ("Length / 2 + 80", 0, MID), "+x", w="Width - 350", d="Height - 350", back=80),
              heating([("-Length * 0.22", "-Width / 2 - 70", "Base Height + 170"), ("-Length * 0.14", "-Width / 2 - 70", "Base Height + Height - 170")], "-y", "Pipe Size", 75, water="Heating water"),
              heating([("-Length * 0.065", "-Width / 2 - 70", "Base Height + 170"), ("Length * 0.015", "-Width / 2 - 70", "Base Height + Height - 170")], "-y", "Pipe Size", 75, water="Chilled water"),
              waste(("-Length * 0.025", "-Width / 2 - 60", "Base Height + 45"), "-y", 32, 70, name="Condensate"),
              power(("Length * 0.45", "Width / 2", "Base Height + 400"), "+y", 5500, 400, 3)])

family(AIR, "Heat Recovery Air Handling Unit", f"Length=4600, Width=1300, Height=2100, Base Height=150, Pipe Size=50, {LOOK}", CASING + """
// two decks: the fresh air below from the left to the right, the used air above it the other way, a heat wheel between
let l = p.Length;
let b = p.Base_Height;
let y = -w / 2;
let m = b + h / 2;
let at = [0, 0.22, 0.42, 0.56, 0.76, 1].map(|k| -l / 2 + k * l);
for s in [y + 10, w / 2 - 70] { o.push(bx(-l / 2, s, 0, l / 2, s + 60, b - 5).material($Frame)); }
for x in [at[0], at[1], at[3], at[5] - 60] { o.push(bx(x, y + 70, 20, x + 60, w / 2 - 70, b - 5).material($Frame)); }
o.push(casing(-l / 2, l / 2, y, w / 2, b, m - 3, at, $Casing, $Frame));
o.push(casing(-l / 2, l / 2, y, w / 2, m + 3, b + h, at, $Casing, $Frame));
for i in 0..5 { if i != 2 { for z in [b, m + 3] { if i != 3 || z != b { o.push(door(at[i] + 55, at[i + 1] - 55, y - 5, z + 70, z + h / 2 - 75, (i == 4) == (z == b) && (i == 0 || i == 4), $Casing)); } } } }
// the wheel's own tall door
o.push(rbox(at[2] + 45, y - 22, b + 80, at[3] - 45, y - 5, b + h - 80, 12).material($Frame));
o.push(bx(at[2] + 90, y - 30, m + 120, at[3] - 90, y - 22, m + 330).material("Screen"));
""", "5000 m3/h: ; 10000 m3/h: Length=5600, Width=1700, Height=2700, Pipe Size=65, Load=15000; 2500 m3/h: Length=3800, Width=1000, Height=1600, Pipe Size=32, Load=3500",
       joins=[duct("Outside air", "outside_air", "in", ("-Length / 2 - 80", 0, "Base Height + Height / 4"), "-x", w="Width - 350", d="Height / 2 - 350", back=80),
              duct("Exhaust air", "exhaust_air", "out", ("-Length / 2 - 80", 0, "Base Height + Height * 0.75"), "-x", w="Width - 350", d="Height / 2 - 350", back=80),
              duct("Supply air", "supply_air", "out", ("Length / 2 + 80", 0, "Base Height + Height / 4"), "+x", w="Width - 350", d="Height / 2 - 350", back=80),
              duct("Return air", "return_air", "in", ("Length / 2 + 80", 0, "Base Height + Height * 0.75"), "+x", w="Width - 350", d="Height / 2 - 350", back=80),
              heating([("Length * 0.08", "-Width / 2 - 70", "Base Height + 130"), ("Length * 0.12", "-Width / 2 - 70", "Base Height + Height / 2 - 130")], "-y", "Pipe Size", 75, water="Heating water"),
              heating([("Length * 0.18", "-Width / 2 - 70", "Base Height + 130"), ("Length * 0.23", "-Width / 2 - 70", "Base Height + Height / 2 - 130")], "-y", "Pipe Size", 75, water="Chilled water"),
              waste(("Length * 0.20", "-Width / 2 - 60", "Base Height + 30"), "-y", 32, 70, name="Condensate"),
              power(("Length * 0.45", "Width / 2", "Base Height + 400"), "+y", 8000, 400, 3)])

family(AIR, "Rooftop Unit", f"Length=3200, Width=1800, Height=1400, Curb Height=350, {LOOK}, @Hood=Galvanized Steel", CASING + ROTOR + """
// a packaged unit on its curb: air up and down through the roof, its condenser's fans at the right
let l = p.Length;
let b = p.Curb_Height;
let y = -w / 2;
let c = l * 0.16;
o.push(extrude(rect(-l / 2 + 80, y + 80, l / 2 - 80, w / 2 - 80).hole(rect(-l / 2 + 130, y + 130, l / 2 - 130, w / 2 - 130)), 0, b - 5).material($Hood));
o.push(casing(-l / 2, l / 2, y, w / 2, b, b + h, [-l / 2 + l * 0.3, c, l / 2 - 20], $Casing, $Frame));
o.push(door(-l / 2 + 60, -l * 0.2 - 40, y - 5, b + 70, b + h - 70, false, $Casing));
o.push(door(-l * 0.2 + 40, c - 60, y - 5, b + 70, b + h - 70, false, $Casing));
// the coil round the condenser
for i in 0..14 { let z = b + 110 + i * (h - 220) / 14.0; o.push(bx(c + 60, y - 9, z, l / 2 - 60, y - 5, z + 28).material("Cast Iron")); o.push(bx(l / 2, y + 90, z, l / 2 + 9, w / 2 - 90, z + 28).material("Cast Iron")); o.push(bx(c + 60, w / 2 + 5, z, l / 2 - 60, w / 2 + 9, z + 28).material("Cast Iron")); }
let r = min((l / 2 - c) / 2 - 90, w / 4 - 70);
for s in [-1, 1] { o.push(rotor((c + l / 2) / 2, s * w / 4, b + h + 4, r, 110, $Frame)); }
// the outside air's hood
o.push(extrude(polygon([[0, 0], [0, h * 0.62], [-420, h * 0.2], [-420, 0]]), w - 300).rotate_x(90).move(-l / 2 - 5, w / 2 - 150, b + h * 0.3).material($Hood));
""", "35 kW: ; 70 kW: Length=4400, Width=2200, Height=1700, Load=28000; 18 kW: Length=2300, Width=1300, Height=1100, Load=7000",
       joins=[duct("Supply air", "supply_air", "out", ("-Length * 0.02", 0, 0), "-z", w="Length * 0.2", d="Width - 600", back="Curb Height"),
              duct("Return air", "return_air", "in", ("-Length * 0.32", 0, 0), "-z", w="Length * 0.2", d="Width - 600", back="Curb Height"),
              pipe("Gas", "gas", "in", ("Length * 0.12", "-Width / 2 - 60", "Curb Height + 160"), "-y", 25, 70),
              waste(("-Length * 0.05", "-Width / 2 - 60", "Curb Height + 50"), "-y", 32, 70, name="Condensate"),
              power(("Length * 0.02", "-Width / 2 - 14", "Curb Height + 500"), "-y", 14000, 400, 3)])

family(AIR, "Ceiling Heat Recovery Unit", f"Length=1100, Width=750, Height=290, Bottom Height=2700, Duct Size=160, {LOOK}", CASING + """
let l = p.Length;
let b = p.Bottom_Height;
o.push(casing(-l / 2, l / 2, -w / 2, w / 2, b, b + h, [], $Casing, $Frame));
for x in [-1, 1] { for y in [-1, 1] { o.push(bx(x * (l / 2 - 110) - 25, y * (w / 2 + 30) - 35, b + h - 40, x * (l / 2 - 110) + 25, y * (w / 2 + 30) + 35, b + h - 36).material($Frame)); o.push(cyl(x * (l / 2 - 110), y * (w / 2 + 45), 5, b + h - 60, b + h + 200).material("Black Steel")); } }
o.push(rbox(-160, -w / 2 - 65, b + 60, 160, -w / 2, b + 230, 8).material($Frame));
""", "350 m3/h: ; 800 m3/h: Length=1400, Width=1100, Height=400, Duct Size=250, Load=500; 150 m3/h: Length=850, Width=600, Height=240, Duct Size=125, Load=90",
       symbols=over("Length / 2", "Width / 2", *cross("Length / 2", "Width / 2")),
       joins=[duct(n, d, f, (f"{s}Length / 2 {s or '+ '}{80 if s else 80}", f"{t}Width / 4", "Bottom Height + Height / 2"), "-x" if s else "+x", "Duct Size", back=80)
              for n, d, f, s, t in (("Outside air", "outside_air", "in", "-", ""), ("Exhaust air", "exhaust_air", "out", "-", "-"),
                                    ("Supply air", "supply_air", "out", "", "-"), ("Return air", "return_air", "in", "", ""))]
             + [waste(("-Length / 4", "Width / 2 + 50", "Bottom Height + 40"), "+y", 20, 60, name="Condensate"), power((0, "-Width / 2 - 65", "Bottom Height + 145"), "-y", 170)])

family(AIR, "Wall Heat Recovery Unit", "Width=700, Depth=560, Height=850, Bottom Height=1100, Duct Size=160, @Casing=White Lacquer, @Panel=Cast Iron", """
let b = p.Bottom_Height;
o.push(rbox(-w / 2, -d, b, w / 2, -20, b + h, 14).material($Casing));
o.push(bx(-w / 2 + 60, -20, b + 60, w / 2 - 60, 0, b + h - 60).material("Galvanized Steel"));
o.push(rbox(-w / 2 + 14, -d - 12, b + 16, w / 2 - 14, -d, b + h - 16, 10).material($Casing));
o.push(bx(-90, -d - 15, b + h - 130, 90, -d - 12, b + h - 70).material($Panel));
""", "250 m3/h: ; 450 m3/h: Width=850, Height=950, Duct Size=200, Load=350", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0), *(arc(x, y, "Duct Size / 2", 0, 360, **DASH) for x in ("-Width / 4", "Width / 4") for y in ("-Depth * 0.28", "-Depth * 0.72"))],
       joins=[duct(n, d, f, (x, y, "Bottom Height + Height + 90"), "+z", "Duct Size", back=95) for n, d, f, x, y in (
           ("Outside air", "outside_air", "in", "-Width / 4", "-Depth * 0.28"), ("Exhaust air", "exhaust_air", "out", "Width / 4", "-Depth * 0.28"),
           ("Supply air", "supply_air", "out", "-Width / 4", "-Depth * 0.72"), ("Return air", "return_air", "in", "Width / 4", "-Depth * 0.72"))]
             + [waste((0, "-Depth / 2", "Bottom Height - 50"), "-z", 20, 55, name="Condensate"), power(("Width / 2 - 100", 0, "Bottom Height + 120"), load=180)])

family(AIR, "Ducted Air Handler", "Width=560, Depth=560, Height=1350, Base Height=60, @Casing=White Steel, @Trim=Cast Iron", """
// upright, for a closet: the return at its foot, the supply on top
let b = p.Base_Height;
o.push(bx(-w / 2 + 30, -d + 30, 0, w / 2 - 30, -30, b).material($Trim));
o.push(rbox(-w / 2, -d, b, w / 2, 0, b + h, 8).material($Casing));
for q in [[0.03, 0.42], [0.45, 0.97]] { o.push(rbox(-w / 2 + 14, -d - 12, b + h * q[0], w / 2 - 14, -d, b + h * q[1], 6).material($Casing)); }
for i in 0..6 { o.push(bx(-w / 2 + 70, -d - 15, b + h * 0.08 + i * 40, w / 2 - 70, -d - 12, b + h * 0.08 + i * 40 + 14).material($Trim)); }
o.push(bx(-80, -d - 15, b + h * 0.88, 80, -d - 12, b + h * 0.93).material($Trim));
""", "10 kW: ; 17 kW: Width=680, Height=1500, Load=900",
       joins=[duct("Supply air", "supply_air", "out", (0, "-Depth / 2", "Base Height + Height + 80"), "+z", w="Width - 120", d="Depth - 160", back=85),
              duct("Return air", "return_air", "in", ("-Width / 2 - 80", "-Depth / 2", "Base Height + Height * 0.22"), "-x", w="Depth - 160", d="Height * 0.3", back=85),
              refrigerant(("Width / 2 + 50", "-Depth + 90", "Base Height + Height * 0.62"), ("Width / 2 + 50", "-Depth + 90", "Base Height + Height * 0.55"), "+x", back=55),
              waste(("Width / 2 + 50", "-Depth + 90", "Base Height + Height * 0.47"), "+x", 20, 55, name="Condensate"),
              power(("Width / 2", "-Depth / 2", "Base Height + Height * 0.85"), "+x", 550)])

# ---- fan coils. Each comes with the pipes of one system: two, four, or refrigerant
def wet(at, to, water=20):
    """The three ways to feed one, by the start of their names. `at(k)`: the k-th place of a pipe on its side."""
    two = heating([at(0), at(1)], to, water, 55, water="Chilled water")
    return (("", two), ("Four-Pipe ", two + heating([at(2), at(3)], to, 15, 55, water="Heating water")), ("Refrigerant ", refrigerant(at(0), at(1), to, back=55)))


CASSETTE = """
// the panel under the ceiling, its middle a grille
fn face(a, b, c, skin) {
    [stack([rr(-a + 14, -b + 14, a - 14, b - 14, 20, c - 26), rr(-a, -b, a, b, 24, c - 14), rr(-a, -b, a, b, 24, c)]).material(skin)]
}
fn grille(a, b, c) { let q = [bx(-a, -b, c - 28, a, b, c - 24).material("White Steel")]; let n = 9; for i in 0..n { let y = -b + (i + 0.5) * 2 * b / n; q.push(bx(-a + 12, y - 4, c - 31, a - 12, y + 4, c - 28).material("Cast Iron")); } q }
"""
BODY = """
let c = p.Ceiling_Height;
let v = p.Body_Height;
"""


def side(k):
    y = ("Depth * 0.22", "Depth * 0.08", "-Depth * 0.08", "-Depth * 0.22")[k]
    return "Width / 2 - 25", y, f"Ceiling Height + {(150, 110)[k % 2]}"


def cassette_joins(pipes, watts, fresh=True):
    out = [*pipes, waste(("Width / 2 - 25", "Depth * 0.33", "Ceiling Height + 190"), "+x", 25, 55, name="Condensate"),
           power(("Width / 2 - 75", "-Depth * 0.33", "Ceiling Height + 60"), "+x", watts)]
    return out + ([duct("Fresh air", "outside_air", "in", ("-Width / 2 + 15", 0, "Ceiling Height + 120"), "-x", 100, back=65)] if fresh else [])


for kind, pipes in wet(side, "+x"):
    name = "Cassette Unit" if kind == "Refrigerant " else "Cassette Fan Coil"
    family(COILS, f"{kind}{name}", "Width=620, Depth=620, Ceiling Height=2700, Body Height=260, @Panel=White Lacquer, @Body=Galvanized Steel", CASSETTE + BODY + """
let a = w / 2;
let b = d / 2;
o.push(bx(-a + 75, -b + 40, c, a - 75, b - 40, c + v).material($Body));
o.push(face(a, b, c, $Panel));
// blows four ways, a vane in each slot
for s in [0, 90, 180, 270] {
    let u = if s % 180 == 0 { a } else { b };
    let k = if s % 180 == 0 { b } else { a };
    o.push(mt(bx(-u + 95, -k + 30, c - 29, u - 95, -k + 72, c - 20), "Screen").rotate_z(s));
    o.push(bx(-u + 97, -5, -2, u - 97, 34, 2).rotate_x(-16).move(0, -k + 34, c - 28).rotate_z(s).material($Panel));
}
o.push(grille(a - 100, b - 100, c));
""", "600 x 600: ; 900 x 900: Width=950, Depth=950, Body Height=300, Load=150; 600 x 600 Black: Panel=Black Steel",
           symbols=over("Width / 2", "Depth / 2", high("-Width / 2 + 100", "-Depth / 2 + 100", "Width / 2 - 100", "Depth / 2 - 100"),
                        *(dashed((f"{x}Width / 2", f"{y}Depth / 2"), (f"{x}Width / 2 {'+' if x else '-'} 100", f"{y}Depth / 2 {'+' if y else '-'} 100")) for x in ("", "-") for y in ("", "-"))),
           joins=cassette_joins(pipes, 60))

    family(COILS, f"{kind}One-Way {name}", "Width=1100, Depth=470, Ceiling Height=2700, Body Height=200, @Panel=White Lacquer, @Body=Galvanized Steel", CASSETTE + BODY + """
let a = w / 2;
let b = d / 2;
o.push(bx(-a + 75, -b + 30, c, a - 75, b - 30, c + v).material($Body));
o.push(face(a, b, c, $Panel));
o.push(bx(-a + 70, -b + 30, c - 29, a - 70, -b + 95, c - 20).material("Screen"));
o.push(bx(-a + 72, -8, -2, a - 72, 52, 2).rotate_x(-18).move(0, -b + 38, c - 28).material($Panel));
o.push(grille(a - 90, b - 100, c).map(|s| s.move(0, 55, 0)));
""", "1100: ; 850: Width=850; 1350: Width=1350, Load=70",
           symbols=over("Width / 2", "Depth / 2", high("-Width / 2 + 70", "-Depth / 2 + 30", "Width / 2 - 70", "-Depth / 2 + 95"), dashed((0, "-Depth / 2"), (0, "-Depth / 2 - 180")), dashed((-40, "-Depth / 2 - 130"), (0, "-Depth / 2 - 180"), (40, "-Depth / 2 - 130"))),
           joins=cassette_joins(pipes, 45, False))

    name = "Ducted Unit" if kind == "Refrigerant " else "Ducted Fan Coil"

    def end(k):
        return "Width / 2 + 45", ("Depth * 0.32", "Depth * 0.18", "Depth * 0.02", "-Depth * 0.12")[k], f"Bottom Height + Height * {(0.7, 0.4)[k % 2]}"
    ways = dict((k or "Two", v) for k, v in wet(end, "+x"))
    family(COILS, f"{kind}{name}", "Width=950, Depth=560, Height=250, Bottom Height=2700, @Casing=Galvanized Steel", """
let b = p.Bottom_Height;
o.push(bx(-w / 2, -d / 2, b, w / 2, d / 2, b + h).material($Casing));
// its filter's frame on the return, and hangers
o.push(bx(-w / 2 - 12, d / 2 - 30, b - 6, w / 2 + 12, d / 2, b + h + 6).material($Casing));
o.push(bx(w / 2, -d / 2 + 40, b + 40, w / 2 + 70, -d / 2 + 150, b + h - 40).material("White Steel"));
for x in [-1, 1] { for y in [-1, 1] { o.push(bx(x * (w / 2 + 18) - 22, y * (d / 2 - 90) - 22, b + h - 6, x * (w / 2 + 18) + 22, y * (d / 2 - 90) + 22, b + h).material("Black Steel")); o.push(cyl(x * (w / 2 + 24), y * (d / 2 - 90), 5, b + h - 25, b + h + 200).material("Black Steel")); } }
""", "4 kW: ; 7 kW: Width=1300, Height=280, Load=180; 14 kW High Pressure: Width=1550, Depth=800, Height=400, Load=600",
           symbols=over("Width / 2", "Depth / 2", dashed(("-Width / 2", 0), ("Width / 2", 0)), dashed((0, "Depth / 4"), (0, "-Depth / 4")), dashed((-50, "-Depth / 4 + 60"), (0, "-Depth / 4"), (50, "-Depth / 4 + 60"))),
           joins=[duct("Supply air", "supply_air", "out", (0, "-Depth / 2 - 80", "Bottom Height + Height / 2"), "-y", w="Width - 160", d="Height - 80", back=80),
                  duct("Return air", "return_air", "in", (0, "Depth / 2 + 80", "Bottom Height + Height / 2"), "+y", w="Width - 80", d="Height - 60", back=80),
                  ways[kind or "Two"], waste(("Width / 2 + 45", "Depth * 0.4", "Bottom Height + 30"), "+x", 25, 50, name="Condensate"),
                  power(("Width / 2 + 70", "-Depth / 2 + 95", "Bottom Height + Height / 2"), "+x", 90)])

family(COILS, "Two-Way Cassette Fan Coil", "Width=1200, Depth=620, Ceiling Height=2700, Body Height=280, @Panel=White Lacquer, @Body=Galvanized Steel", CASSETTE + BODY + """
let a = w / 2;
let b = d / 2;
o.push(bx(-a + 75, -b + 30, c, a - 75, b - 30, c + v).material($Body));
o.push(face(a, b, c, $Panel));
for s in [0, 180] { o.push(bx(-a + 70, -b + 30, c - 29, a - 70, -b + 80, c - 20).rotate_z(s).material("Screen")); o.push(bx(-a + 72, -6, -2, a - 72, 40, 2).rotate_x(-16).move(0, -b + 36, c - 28).rotate_z(s).material($Panel)); }
o.push(grille(a - 90, b - 105, c));
""", "1200: ; 950: Width=950", symbols=over("Width / 2", "Depth / 2", high("-Width / 2 + 90", "-Depth / 2 + 105", "Width / 2 - 90", "Depth / 2 - 105")),
       joins=cassette_joins(wet(side, "+x")[0][1], 90))

family(COILS, "Round-Flow Cassette Fan Coil", "Width=900, Depth=900, Ceiling Height=2700, Body Height=260, @Panel=White Lacquer, @Body=Galvanized Steel", CASSETTE + BODY + """
let a = w / 2;
let b = d / 2;
let r = min(a, b) - 60;
o.push(bx(-a + 75, -b + 40, c, a - 75, b - 40, c + v).material($Body));
o.push(face(a, b, c, $Panel));
// the slot runs all the way round
o.push(extrude(ngon(r, 40).hole(ngon(r - 55, 40)), c - 29, c - 20).material("Screen"));
o.push(extrude(ngon(r - 12, 40).hole(ngon(r - 40, 40)), c - 33, c - 28).material($Panel));
o.push(cyl(0, 0, r - 85, c - 30, c - 24).material("White Steel"));
for i in 1..5 { let k = (r - 90) * i / 5.0; o.push(extrude(ngon(k + 4, 28).hole(ngon(k - 4, 28)), c - 33, c - 30).material("Cast Iron")); }
""", "900: ; 900 Black: Panel=Black Steel", symbols=over("Width / 2", "Depth / 2", arc(0, 0, "Width / 2 - 60", 0, 360, **DASH), arc(0, 0, "Width / 2 - 145", 0, 360, **DASH)),
       joins=cassette_joins(wet(side, "+x")[0][1], 110))

family(COILS, "Floor Fan Coil", "Width=1000, Depth=230, Height=620, @Casing=White Steel, @Grille=Cast Iron", """
o.push(bx(-w / 2 + 20, -d + 40, 0, w / 2 - 20, -10, 90).material($Grille));
o.push(stack([rr(-w / 2, -d, w / 2, 0, 12, 90), rr(-w / 2, -d, w / 2, 0, 12, h - 60), rr(-w / 2, -d + 45, w / 2, 0, 12, h)]).material($Casing));
let n = floor((w - 260) / 26.0).to_int();
for i in 0..n { o.push(bx(-w / 2 + 60 + i * 26, -d + 65, h, -w / 2 + 74 + i * 26, -35, h + 3).material($Grille)); }
o.push(bx(w / 2 - 170, -d + 75, h, w / 2 - 60, -60, h + 4).material("Screen"));
""", "1000: ; 1300: Width=1300, Load=70; 700: Width=700, Load=35",
       joins=[heating([("Width / 2 - 90", 0, 250), ("Width / 2 - 90", 0, 180)], "+y", 15, 30, water="Water"), waste(("Width / 2 - 150", 0, 140), size=20, back=30, name="Condensate"), power(("-Width / 2 + 100", 0, 200), load=50)])

# ---- fans
CURB = """
let k = p.Curb_Height;
let s = p.Throat / 2.0;
o.push(extrude(rect(-s - 75, -s - 75, s + 75, s + 75).hole(rect(-s - 25, -s - 25, s + 25, s + 25)), 0, k).material("Galvanized Steel"));
o.push(bx(-s - 90, -s - 90, k, s + 90, s + 90, k + 30).material($Metal));
"""
ROOF = [duct("Exhaust air", "exhaust_air", "in", (0, 0, 0), "-z", w="Throat", d="Throat", back="Curb Height"),
        power(("Throat / 2 + 90", 0, "Curb Height + 15"), "+x", 550)]
SIZES = "400: ; 250: Throat=250, Diameter=560, Height=430, Load=180; 600: Throat=600, Diameter=1150, Height=780, Load=1500; 900: Throat=900, Diameter=1650, Height=1050, Load=4000"
family(FANS, "Upblast Roof Fan", "Throat=400, Diameter=800, Height=580, Curb Height=300, @Metal=Brushed Steel", CURB + """
let r = p.Diameter / 2.0;
let z = k + 30;
// the bowl opens upward and throws the air clear of the roof; the motor stands in it under a cap
o.push(lathe([[s * 0.95, z], [s * 0.9, z + h * 0.14], [r * 0.8, z + h * 0.27], [r * 0.97, z + h * 0.42], [r, z + h * 0.86], [r * 1.04, z + h * 0.9], [r * 1.04, z + h * 0.93], [r * 0.97, z + h * 0.93], [r * 0.93, z + h * 0.45], [r * 0.75, z + h * 0.32], [s * 0.6, z + h * 0.3]]).material($Metal));
o.push(lathe([[r * 0.66, z + h * 0.40], [r * 0.66, z + h * 0.44], [r * 0.5, z + h * 0.5], [r * 0.42, z + h * 0.55], [r * 0.42, z + h * 0.9], [r * 0.34, z + h * 0.98], [r * 0.1, z + h]]).material($Metal));
for a in 0..4 { o.push(bx(r * 0.4, -8, z + h * 0.5, r * 0.96, 8, z + h * 0.56).rotate_z(a * 90 + 45).material("Galvanized Steel")); }
for i in 0..6 { o.push(cyl(0, 0, 4, r * 0.36, r * 0.43).rotate_y(90).rotate_z(i * 60).move(0, 0, z + h * 0.72).material("Black Steel")); }
""", SIZES, joins=ROOF)

family(FANS, "Downblast Roof Fan", "Throat=400, Diameter=800, Height=580, Curb Height=300, @Metal=Brushed Steel", CURB + """
let r = p.Diameter / 2.0;
let z = k + 30;
o.push(lathe([[s * 0.98, z], [s * 0.98, z + h * 0.18]]).material("Galvanized Steel"));
// a mushroom: its hood turns the air down round the curb
o.push(lathe([[r * 0.92, z + h * 0.02], [r, z], [r, z + h * 0.06], [r * 0.97, z + h * 0.34], [r * 0.86, z + h * 0.5], [r * 0.62, z + h * 0.6], [r * 0.45, z + h * 0.62], [r * 0.45, z + h * 0.88], [r * 0.38, z + h * 0.96], [r * 0.12, z + h]]).material($Metal));
for a in 0..4 { o.push(bx(s * 0.9, -6, z + h * 0.01, r * 0.95, 6, z + h * 0.05).rotate_z(a * 90 + 45).material("Galvanized Steel")); }
o.push(extrude(ngon(r * 0.46, 28).hole(ngon(r * 0.44, 28)), z + h * 0.72, z + h * 0.76).material("Black Steel"));
""", SIZES, joins=ROOF)

family(FANS, "Roof Cowl", "Diameter=315, Height=500, Curb Height=250, @Metal=Galvanized Steel", """
let r = p.Diameter / 2.0;
let k = p.Curb_Height;
o.push(stack([rr(-r - 130, -r - 130, r + 130, r + 130, 20, 0), rr(-r - 130, -r - 130, r + 130, r + 130, 20, 8), rr(-r - 25, -r - 25, r + 25, r + 25, r, k)]).material($Metal));
o.push(cyl(0, 0, r, k, k + h * 0.45).material($Metal));
for i in 0..4 { let z = k + h * (0.34 + i * 0.12); o.push(lathe([[r * 1.55, z], [r * 1.55, z + 6], [r * 1.05, z + h * 0.11], [r * 1.02, z + h * 0.11]]).material($Metal)); }
o.push(lathe([[r * 1.55, k + h * 0.82], [r * 1.55, k + h * 0.84], [r * 0.5, k + h * 0.97], [4, k + h]]).material($Metal));
""", "315: ; 200: Diameter=200, Height=380; 500: Diameter=500, Height=700", joins=[duct("Air", "exhaust_air", "in", (0, 0, -60), "-z", "Diameter", back=64)])

INLINE = "Diameter=315, Length=430, Bottom Height=2700"
family(FANS, "Inline Duct Fan", f"{INLINE}, @Metal=Galvanized Steel", """
let r = p.Diameter / 2.0;
let l = p.Length / 2.0;
let z = p.Bottom_Height + r * 1.3;
o.push(lathe([[r, -l], [r, -l * 0.62], [r * 1.28, -l * 0.42], [r * 1.28, l * 0.42], [r, l * 0.62], [r, l]]).rotate_y(90).move(0, 0, z).material($Metal));
for x in [-l * 0.42, l * 0.42] { o.push(cyl(0, 0, r * 1.33, -8, 8).rotate_y(90).move(x, 0, z).material($Metal)); }
o.push(bx(-55, -r * 1.28 - 45, z - 45, 55, -r * 1.2, z + 45).material("Black Steel"));
for x in [-l * 0.25, l * 0.25] { o.push(bx(x - 15, -r * 0.7, z + r * 1.05, x + 15, r * 0.7, z + r * 1.32).material("Galvanized Steel")); for y in [-1, 1] { o.push(cyl(x, y * r * 0.6, 4, z + r * 1.2, z + r * 1.3 + 200).material("Black Steel")); } }
""", "315: ; 160: Diameter=160, Length=260, Load=60; 200: Diameter=200, Length=300, Load=110; 500: Diameter=500, Length=600, Load=900",
       symbols=over("Length / 2", "Diameter * 0.64", arc(0, 0, "Diameter * 0.35", 0, 360, **DASH), dashed(("-Diameter * 0.2", "-Diameter * 0.25"), ("Diameter * 0.35", 0), ("-Diameter * 0.2", "Diameter * 0.25"))),
       joins=[duct("Air in", "exhaust_air", "in", ("-Length / 2 - 40", 0, "Bottom Height + Diameter * 0.65"), "-x", "Diameter", back=45),
              duct("Air out", "exhaust_air", "out", ("Length / 2 + 40", 0, "Bottom Height + Diameter * 0.65"), "+x", "Diameter", back=45),
              power((0, "-Diameter * 0.64 - 45", "Bottom Height + Diameter * 0.65"), "-y", 320)])

family(FANS, "Inline Box Fan", f"Width=600, Length=700, Height=500, Bottom Height=2600, {LOOK}", CASING + """
let l = p.Length;
let b = p.Bottom_Height;
o.push(casing(-l / 2, l / 2, -w / 2, w / 2, b, b + h, [], $Casing, $Frame));
o.push(door(-l / 2 + 60, l / 2 - 60, -w / 2 - 5, b + 60, b + h - 60, false, $Casing));
o.push(bx(-60, w / 2, b + 80, 60, w / 2 + 60, b + 200).material("Black Steel"));
""", "500 x 300: ; 700 x 400: Width=850, Length=900, Height=620, Load=1500", symbols=over("Length / 2", "Width / 2", dashed(("-Length / 4", "-Width / 4"), ("Length / 4", 0), ("-Length / 4", "Width / 4"), ("-Length / 4", "-Width / 4"))),
       joins=[duct("Air in", "return_air", "in", ("-Length / 2 - 70", 0, "Bottom Height + Height / 2"), "-x", w="Width - 100", d="Height - 200", back=75),
              duct("Air out", "return_air", "out", ("Length / 2 + 70", 0, "Bottom Height + Height / 2"), "+x", w="Width - 100", d="Height - 200", back=75), power((0, "Width / 2 + 60", "Bottom Height + 140"), "+y", 750)])

family(FANS, "Centrifugal Utility Fan", "Wheel Diameter=500, Width=420, @Housing=White Steel, @Frame=Cast Iron, @Motor=Ink Blue Lacquer", """
// a scroll blowing toward +x at its top, drawn in from the front, its motor on a frame behind
let r = p.Wheel_Diameter / 2.0;
let c = r * 1.55 + 160;
let q = [];
for i in 0..=30 { let a = 90 + i * 9.0; let e = r * (1.12 + 0.42 * i / 30.0); q.push([e * cosd(a), e * sind(a)]); }
let top = r * 1.12;
let q2 = [[r * 1.54, 0], [r * 1.54, top - 1]];
o.push(slab(polygon(q + [[r * 1.54, top]]), -w / 2, w / 2).move(0, 0, c).material($Housing));
for y in [-w / 2 - 6, w / 2] { o.push(slab(polygon(q.map(|e| [e[0] * 1.04, e[1] * 1.04]) + [[r * 1.6, top * 1.04]]), y, y + 6).move(0, 0, c).material($Housing)); }
o.push(bx(-r * 1.4, -w / 2, 0, r * 1.4, -w / 2 + 60, 60).material($Frame));
o.push(bx(-r * 1.4, w / 2 + 420, 0, r * 1.4, w / 2 + 480, 60).material($Frame));
for x in [-1, 1] { o.push(bx(x * r * 1.3 - 30, -w / 2, 0, x * r * 1.3 + 30, w / 2 + 480, 60).material($Frame)); o.push(bx(x * r * 1.1 - 25, w / 2 + 6, 60, x * r * 1.1 + 25, w / 2 + 56, c).material($Frame)); }
// the shaft in its bearings, the motor beside and the belt's guard
o.push(cyl(0, 0, 25, 0, 380).rotate_x(-90).move(0, w / 2, c).material("Brushed Steel"));
o.push(bx(-r * 1.1, w / 2 + 6, c - 90, r * 1.1, w / 2 + 330, c - 50).material($Frame));
for y in [w / 2 + 60, w / 2 + 260] { o.push(bx(-60, y, c - 50, 60, y + 50, c + 45).material($Frame)); }
o.push(cyl(0, 0, 120, 0, 300).rotate_x(-90).move(-r * 0.7, w / 2 + 60, 190).material($Motor));
o.push(bx(-r * 0.7 - 110, w / 2 + 80, 60, -r * 0.7 + 110, w / 2 + 330, 90).material($Frame));
let g = [[-r * 0.7 - 110, 110], [-r * 0.7 + 110, 110], [150, c], [90, c + 130], [-90, c + 130], [-150, c]];
o.push(slab(polygon(g), w / 2 + 370, w / 2 + 430).material("Signal Red"));
""", "500: ; 315: Wheel Diameter=315, Width=280, Load=1100; 800: Wheel Diameter=800, Width=640, Load=7500",
       joins=[duct("Air in", "exhaust_air", "in", (0, "-Width / 2 - 70", "Wheel Diameter * 0.775 + 160"), "-y", "Wheel Diameter", back=75),
              duct("Air out", "exhaust_air", "out", ("Wheel Diameter * 0.77 + 60", 0, "Wheel Diameter * 1.055 + 160"), "+x", w="Width - 40", d="Wheel Diameter * 0.46", back=65),
              power(("-Wheel Diameter * 0.35 - 120", "Width / 2 + 210", 190), "-x", 2200, 400, 3)])

family(FANS, "Bathroom Extractor Fan", "Width=170, Depth=45, Mounting Height=2250, Duct Size=100, @Body=White Lacquer", """
let z = p.Mounting_Height;
let a = w / 2;
o.push(rbox(-a, -a, 0, a, a, 28, 14).rotate_x(90).move(0, 0, z).material($Body));
o.push(rbox(-a + 14, -a + 14, 28, a - 14, a - 14, d, 12).rotate_x(90).move(0, 0, z).material($Body));
o.push(cyl(a - 32, -d, 4, z - a + 26, z - a + 34).material("Signal Red"));
""", "100: ; 125: Width=200, Duct Size=125; 100 Black: Body=Black Steel", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0)],
       joins=[duct("Exhaust air", "exhaust_air", "out", (0, 60, "Mounting Height"), "+y", "Duct Size", back=62), power(("Width / 2 - 25", 0, "Mounting Height + Width / 2 - 25"), load=12)])

# ---- air terminals: flush with the ceiling, their ducts above
NECK = """
let c = p.Ceiling_Height;
"""


def terminal(name, sizes, code, ty, half, shapes, joins, **more):
    family(ENDS, name, f"{sizes}, Ceiling Height=2700, @Finish=White Lacquer", NECK + code, ty, symbols=over(*half, *shapes) if half else shapes, joins=joins, **more)


def neck(domain, flow, to="+z", size="Neck", z="Ceiling Height + 130", back=130):
    name = {"supply_air": "Supply air", "return_air": "Return air", "exhaust_air": "Exhaust air"}[domain]
    return duct(name, domain, flow, (0, 0, z), to, size, back=back)


terminal("Square Ceiling Diffuser", "Width=595, Neck=250", """
let a = w / 2.0;
let m = p.Neck / 2.0;
o.push(extrude(rect(-a, -a, a, a).hole(rect(-a + 30, -a + 30, a - 30, a - 30)), c - 8, c).material($Finish));
o.push(stack([rr(-a + 30, -a + 30, a - 30, a - 30, 2, c - 1), rr(-a + 30, -a + 30, a - 30, a - 30, 2, c + 4), rr(-m - 4, -m - 4, m + 4, m + 4, m, c + 70)]).material("Galvanized Steel"));
// four cones, one in another
for i in 0..4 { let e = (a - 45) * (1 - i * 0.23); let u = e - (a - 45) * 0.15; let k = c - 9 - i * 6; o.push(stack([rr(-e, -e, e, e, 2, k - 3), rr(-e, -e, e, e, 2, k), rr(-u, -u, u, u, 2, c - 1)]).material($Finish)); }
""", "600 Neck 250: ; 600 Neck 200: Neck=200; 450 Neck 160: Width=445, Neck=160; 300 Neck 125: Width=295, Neck=125", ("Width / 2", "Width / 2"),
         [high(f"-Width * {k}", f"-Width * {k}", f"Width * {k}", f"Width * {k}") for k in (0.38, 0.25, 0.12)] + cross("Width / 2", "Width / 2"), [neck("supply_air", "out")])
terminal("Round Ceiling Diffuser", "Diameter=400, Neck=200", """
let r = p.Diameter / 2.0;
let m = p.Neck / 2.0;
o.push(lathe([[r - 6, c - 8], [r, c - 6], [r, c], [m + 4, c + 60], [m, c + 60], [r * 0.86, c - 2]]).material($Finish));
for i in 0..3 { let e = r * (0.78 - i * 0.22); o.push(lathe([[e, c - 18 - i * 7], [e, c - 15 - i * 7], [e - r * 0.17, c - 5], [e - r * 0.17 - 3, c - 6]]).material($Finish)); }
o.push(cyl(0, 0, r * 0.12, c - 38, c - 8).material($Finish));
""", "400 Neck 200: ; 300 Neck 160: Diameter=300, Neck=160; 500 Neck 250: Diameter=500, Neck=250", None,
         [arc(0, 0, f"Diameter * {k}", 0, 360, **DASH) for k in (0.5, 0.36, 0.22, 0.08)], [neck("supply_air", "out")])
terminal("Swirl Diffuser", "Width=595, Neck=200, Plenum Height=280", """
let a = w / 2.0;
let v = p.Plenum_Height;
o.push(bx(-a, -a, c - 6, a, a, c).material($Finish));
o.push(bx(-a + 25, -a + 25, c, a - 25, a - 25, c + v).material("Galvanized Steel"));
let n = 24;
for i in 0..n { o.push(bx(a * 0.42, -a * 0.035, c - 9, a * 0.88, a * 0.035, c - 5).rotate_z(i * 360.0 / n).material("Screen")); }
o.push(cyl(0, 0, a * 0.2, c - 9, c - 5).material($Finish));
""", "600: ; 600 Black: Finish=Black Steel; 500: Width=495, Neck=160", ("Width / 2", "Width / 2"), [arc(0, 0, "Width * 0.45", 0, 360, **DASH), arc(0, 0, "Width * 0.2", 0, 360, **DASH)],
         [duct("Supply air", "supply_air", "out", ("Width / 2 + 35", 0, "Ceiling Height + Plenum Height / 2"), "+x", "Neck", back=65)])
terminal("Linear Slot Diffuser", "Length=1200, #Slots=2, Neck=160, Plenum Height=250", """
let l = p.Length / 2.0;
let n = max(p.Slots, 1);
let a = (n * 38 + 24) / 2.0;
let v = p.Plenum_Height;
o.push(bx(-l, -a, c - 5, l, a, c).material($Finish));
o.push(bx(-l + 10, -a + 8, c, l - 10, a - 8, c + v * 0.35).material("Galvanized Steel"));
o.push(bx(-l + 10, -max(a - 8, 60), c + v * 0.35, l - 10, max(a - 8, 60), c + v).material("Galvanized Steel"));
for i in 0..n { let y = -a + 12 + i * 38 + 9; o.push(bx(-l + 12, y, c - 7, l - 12, y + 20, c - 4).material("Screen")); }
""", "1200 Two Slots: ; 1500 One Slot: Length=1500, Slots=1; 2000 Three Slots: Length=2000, Slots=3, Neck=200", ("Length / 2", "Slots * 19 + 12"), [dashed(("-Length / 2 + 12", 0), ("Length / 2 - 12", 0))],
         [duct("Supply air", "supply_air", "out", (0, 125, "Ceiling Height + Plenum Height * 0.67"), "+y", "Neck", back=70)])
terminal("Return Air Grille", "Width=595, Depth=595, Neck=250, Plenum Height=250", """
let a = w / 2.0;
let b = d / 2.0;
o.push(extrude(rect(-a, -b, a, b).hole(rect(-a + 25, -b + 25, a - 25, b - 25)), c - 7, c).material($Finish));
o.push(bx(-a + 25, -b + 25, c + 6, a - 25, b - 25, c + p.Plenum_Height).material("Galvanized Steel"));
let n = floor((d - 50) / 32.0).to_int();
for i in 0..n { o.push(bx(-a + 25, -1.5, -9, a - 25, 1.5, 9).rotate_x(35).move(0, -b + 25 + (i + 0.5) * (d - 50.0) / n, c - 1).material($Finish)); }
""", "600 x 600: ; 600 x 300: Depth=295, Neck=200; 1200 x 300: Width=1195, Depth=295, Neck=250", ("Width / 2", "Depth / 2"), [dashed(("-Width / 2", "-Depth / 2"), ("Width / 2", "Depth / 2"))],
         [neck("return_air", "in", z="Ceiling Height + Plenum Height + 60", back=60)])
terminal("Disc Exhaust Valve", "Diameter=160, Neck=125", """
let r = p.Diameter / 2.0;
let m = p.Neck / 2.0;
o.push(lathe([[r - 5, c - 9], [r, c - 5], [r, c], [m, c], [m, c + 50], [m - 3, c + 50], [m - 3, c - 4]]).material($Finish));
o.push(lathe([[m * 0.3, c - 22], [m * 0.72, c - 20], [m * 0.8, c - 14], [m * 0.4, c - 4], [6, c + 20]]).material($Finish));
""", "125: ; 100: Diameter=135, Neck=100; 160: Diameter=200, Neck=160; 200: Diameter=245, Neck=200", None, [arc(0, 0, "Diameter / 2", 0, 360, **DASH), arc(0, 0, "Neck * 0.38", 0, 360, **DASH)],
         [neck("exhaust_air", "in", z="Ceiling Height + 80", back=60)])

family(ENDS, "Wall Air Grille", "Width=500, Height=200, Centre Height=2300, Duct Depth=150, @Finish=White Lacquer", """
let z = p.Centre_Height;
o.push(ring(-w / 2, z - h / 2, w / 2, z + h / 2, 24, -10, 0).material($Finish));
o.push(bx(-w / 2 + 24, 6, z - h / 2 + 24, w / 2 - 24, p.Duct_Depth, z + h / 2 - 24).material("Galvanized Steel"));
let n = max(floor((h - 48) / 22.0).to_int(), 2);
for i in 0..n { o.push(bx(-w / 2 + 24, -9, -1.5, w / 2 - 24, 9, 1.5).rotate_x(-18).move(0, 0, z - h / 2 + 24 + (i + 0.5) * (h - 48.0) / n).material($Finish)); }
""", "500 x 200: ; 300 x 150: Width=300, Height=150; 800 x 300: Width=800, Height=300", symbols=[high("-Width / 2", -10, "Width / 2", "Duct Depth")],
       joins=[duct("Supply air", "supply_air", "out", (0, "Duct Depth + 40", "Centre Height"), "+y", w="Width - 60", d="Height - 60", back=45)])

family(ENDS, "Variable Air Volume Box", "Length=900, Width=450, Height=350, Bottom Height=2700, Inlet=250, @Casing=Galvanized Steel, @Controls=White Steel", """
let l = p.Length / 2.0;
let b = p.Bottom_Height;
o.push(bx(-l, -w / 2, b, l, w / 2, b + h).material($Casing));
o.push(bx(-l * 0.75, -w / 2 - 95, b + 50, -l * 0.1, -w / 2, b + h - 50).material($Controls));
// the reheat coil on the outlet
o.push(bx(l - 160, -w / 2 - 14, b - 8, l - 20, w / 2 + 14, b + h + 8).material("Brushed Steel"));
""", "250: ; 160: Inlet=160, Width=350, Height=280; 315: Inlet=315, Width=600, Height=420", symbols=over("Length / 2", "Width / 2", *cross("Length / 2", "Width / 2")),
       joins=[duct("Supply air in", "supply_air", "in", ("-Length / 2 - 120", 0, "Bottom Height + Height / 2"), "-x", "Inlet", back=125),
              duct("Supply air out", "supply_air", "out", ("Length / 2 + 60", 0, "Bottom Height + Height / 2"), "+x", w="Width - 40", d="Height - 60", back=65),
              heating([("Length / 2 - 60", "-Width / 2 - 55", "Bottom Height + Height * 0.3"), ("Length / 2 - 120", "-Width / 2 - 55", "Bottom Height + Height * 0.7")], "-y", 15, 45, water="Heating water"),
              power(("-Length * 0.2", "-Width / 2 - 95", "Bottom Height + Height / 2"), "-y", 25), data(("-Length * 0.3", "-Width / 2 - 95", "Bottom Height + Height / 2"), "-y", "Controls")])
