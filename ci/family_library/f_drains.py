"""Drains and what puts out a fire. A drain's top stands 2 mm proud of the floor's finish, z = 0, where a floor doesn't cover it, and
its body is under it."""
from connections import cold, pipe, waste
from f_hvac import NECK, dashed, over
from kit import arc, family, high, line

FLOOR, ROOF, FIRE = "Drainage/Floor Drains", "Drainage/Roof Drains", "Fire Protection"
# The body and trap under a grate: a funnel to a pipe that goes down, or out at the back (+y) on its side
BODY = """
fn body(r, out, side, deep, skin) {
    let q = [stack([el(0, 0, out / 2 + 6, out / 2 + 6, -deep), el(0, 0, out / 2 + 8, out / 2 + 8, -deep * 0.55), el(0, 0, r, r, -deep * 0.3), el(0, 0, r, r, -8)]).material(skin)];
    if side { q.push(rod([[0, 0, -deep + out / 2.0 + 8], [0, r + 30, -deep + out / 2.0 + 8]], out / 2.0 + 3).material(skin)); }
    q
}
"""


PROUD = "// its top, a little over the floor's\no = o.map(|s| if type_of(s) == \"array\" { mv(s, 0, 0, 2) } else { s.move(0, 0, 2) });\n"


def out(size="Outlet", domain="waste", deep="Body Depth", reach="Reach"):
    """A drain's outlet: down, or, as another family of the same drain, sideways."""
    return pipe("Outlet", domain, "out", (0, 0, f"-{deep} - 40"), "-z", size, 60)


def aside(radius, domain="waste"):
    return pipe("Outlet", domain, "out", (0, f"{radius} + 70", "-Body Depth + Outlet / 2 + 8"), "+y", "Outlet", 60)


def drain(folder, name, sizes, code, ty, radius, domain="waste", **more):
    """The drain with its outlet down, and the same with its outlet at the side."""
    for side in (False, True):
        family(folder, f"{name}, Side Outlet" if side else name, f"{sizes}, @Grate=Brushed Steel, @Body=Black Steel", BODY + code.replace("SIDE", "true" if side else "false") + PROUD, ty,
               joins=[aside(radius, domain) if side else out(domain=domain)], **more)


SLOTS = "let k = {k};\nlet n = floor(2.0 * k / 14).to_int();\nfor i in 0..n {{ let x = -k + 7 + i * 14.0; let e = {e}; if e > 8 {{ o.push(bx(x - 3.5, -e, -3, x + 3.5, e, 0.6).material(\"Screen\")); }} }}\n"
drain(FLOOR, "Round Floor Drain", "Diameter=150, Outlet=50, Body Depth=160", """
let r = p.Diameter / 2.0;
o.push(extrude(ngon(r, 32).hole(ngon(r - 10, 32)), -10, 0).material($Grate));
o.push(cyl(0, 0, r - 11, -8, -1).material($Grate));
""" + SLOTS.format(k="r - 20", e="sqrt(max(k * k - x * x, 0.0))") + "o.push(body(r - 12, p.Outlet, SIDE, p.Body_Depth, $Body));\n",
      "150: ; 100: Diameter=100, Outlet=40, Body Depth=120; 200: Diameter=200, Outlet=100, Body Depth=200", "Diameter / 2 - 12")
drain(FLOOR, "Square Floor Drain", "Width=150, Outlet=50, Body Depth=160", """
let a = w / 2.0;
o.push(extrude(rect(-a, -a, a, a).hole(rect(-a + 9, -a + 9, a - 9, a - 9)), -10, 0).material($Grate));
o.push(bx(-a + 10, -a + 10, -8, a - 10, a - 10, -1).material($Grate));
""" + SLOTS.format(k="a - 20", e="k") + "o.push(body(a - 14, p.Outlet, SIDE, p.Body_Depth, $Body));\n",
      "150: ; 100: Width=100, Outlet=40, Body Depth=120; 200: Width=200, Outlet=100, Body Depth=200; 300: Width=300, Outlet=100, Body Depth=220", "Width / 2 - 14")
drain(FLOOR, "Rectangular Floor Drain", "Width=300, Depth=150, Outlet=75, Body Depth=180", """
let a = w / 2.0;
let b = d / 2.0;
o.push(extrude(rect(-a, -b, a, b).hole(rect(-a + 9, -b + 9, a - 9, b - 9)), -10, 0).material($Grate));
o.push(bx(-a + 10, -b + 10, -8, a - 10, b - 10, -1).material($Grate));
""" + SLOTS.format(k="a - 20", e="b - 20") + """o.push(stack([rr(-b + 14, -b + 14, b - 14, b - 14, b, -p.Body_Depth * 0.5), rr(-a + 12, -b + 12, a - 12, b - 12, 10, -45), rr(-a + 12, -b + 12, a - 12, b - 12, 10, -8)]).material($Body));
o.push(body(b - 14, p.Outlet, SIDE, p.Body_Depth, $Body));
""", "300 x 150: ; 400 x 200: Width=400, Depth=200, Outlet=100, Body Depth=220; 600 x 300: Width=600, Depth=300, Outlet=100, Body Depth=250", "Depth / 2 - 14")
drain(FLOOR, "Tile-In Floor Drain", "Width=150, Outlet=50, Body Depth=160, @Tile=Pale Stone", """
let a = w / 2.0;
o.push(extrude(rect(-a, -a, a, a).hole(rect(-a + 4, -a + 4, a - 4, a - 4)), -14, 0).material($Grate));
o.push(extrude(rect(-a + 12, -a + 12, a - 12, a - 12).hole(rect(-a + 15, -a + 15, a - 15, a - 15)), -14, 0).material($Grate));
o.push(bx(-a + 15, -a + 15, -12, a - 15, a - 15, -0.5).material($Tile));
o.push(bx(-a + 4, -a + 4, -18, a - 4, a - 4, -14).material("Screen"));
o.push(body(a - 14, p.Outlet, SIDE, p.Body_Depth, $Body));
""", "150: ; 120: Width=120, Outlet=40; 200: Width=200, Outlet=75", "Width / 2 - 14")
drain(FLOOR, "Linear Floor Drain", "Length=900, Width=70, Outlet=50, Body Depth=120", """
let l = p.Length / 2.0;
let a = w / 2.0;
o.push(extrude(rect(-l, -a, l, a).hole(rect(-l + 5, -a + 5, l - 5, a - 5)), -12, 0).material($Grate));
o.push(bx(-l + 6, -a + 6, -9, l - 6, a - 6, -1).material($Grate));
let n = floor((2 * l - 30) / 30.0).to_int();
for i in 0..n { let x = -l + 30 + i * (2 * l - 60) / (n - 1); o.push(bx(x - 9, -a + 14, -3, x + 9, a - 14, 0.6).material("Screen")); }
// a channel that falls to the middle
o.push(stack([rr(-60, -a + 4, 60, a - 4, 3, -62), rr(-l + 2, -a + 4, l - 2, a - 4, 3, -36), rr(-l + 2, -a + 4, l - 2, a - 4, 3, -11)]).material($Body));
o.push(cyl(0, 0, max(a + 12, p.Outlet / 2 + 14), -p.Body_Depth, -48).material($Body));
if SIDE { o.push(rod([[0, 0, -p.Body_Depth + p.Outlet / 2.0 + 8], [0, a + 40, -p.Body_Depth + p.Outlet / 2.0 + 8]], p.Outlet / 2.0 + 3).material($Body)); }
""", "900: ; 600: Length=600; 1200: Length=1200; 1500: Length=1500, Width=90", "Width / 2 + 20")
drain(FLOOR, "Trench Drain", "Length=2000, Width=200, Outlet=100, Body Depth=260", """
let l = p.Length / 2.0;
let a = w / 2.0;
for s in [0, 180] { o.push(bx(-l, -a, -30, l, -a + 14, 0).rotate_z(s).material($Grate)); }
for x in [-l, l - 14] { o.push(bx(x, -a + 14, -30, x + 14, a - 14, 0).material($Grate)); }
// a grate in lengths of half a metre
let n = max((p.Length / 500.0).round().to_int(), 1);
let k = (2 * l - 28) / n;
for i in 0..n { let x = -l + 14 + i * k; o.push(bx(x + 1, -a + 15, -25, x + k - 1, a - 15, -2).material($Grate)); for j in 0..9 { let u = x + (j + 1) * k / 10.0; o.push(bx(u - 9, -a + 32, -6, u + 9, a - 32, -1).material("Screen")); } }
o.push(bx(-l, -a, -p.Body_Depth * 0.7, l, a, -30).material("Cast Concrete"));
o.push(cyl(0, 0, p.Outlet / 2 + 18, -p.Body_Depth, -p.Body_Depth * 0.7).material($Body));
if SIDE { o.push(rod([[0, 0, -p.Body_Depth + p.Outlet / 2.0 + 8], [0, a + 40, -p.Body_Depth + p.Outlet / 2.0 + 8]], p.Outlet / 2.0 + 3).material($Body)); }
""", "2000: ; 1000: Length=1000; 3000: Length=3000, Width=300, Outlet=150, Body Depth=350", "Width / 2 + 10", domain="storm")

FLANGE = "let r = p.Diameter / 2.0;\no.push(stack([el(0, 0, r, r, -6), el(0, 0, r, r, 0), el(0, 0, r - 45, r - 45, 4), el(0, 0, r - 60, r - 60, -6)]).material($Body));\n"
drain(ROOF, "Dome Roof Drain", "Diameter=350, Dome Height=130, Outlet=100, Body Depth=200", FLANGE + """
// the dome that keeps leaves out: ribs over a ring
let k = r - 70;
let u = p.Dome_Height;
o.push(extrude(ngon(k, 28).hole(ngon(k - 16, 28)), 0, 16).material($Grate));
for i in 0..14 { let a = i * 360.0 / 14; o.push(slab(polygon([[k - 14, 14], [k - 2, 14], [k * 0.93, u * 0.55], [k * 0.72, u * 0.86], [k * 0.34, u], [k * 0.34, u - 11], [k * 0.66, u * 0.78], [k * 0.83, u * 0.5]]), -4, 4).rotate_z(a).material($Grate)); }
o.push(cyl(0, 0, k * 0.36, u - 11, u).material($Grate));
o.push(body(k - 4, p.Outlet, SIDE, p.Body_Depth, $Body));
""", "DN 100: ; DN 75: Diameter=280, Dome Height=100, Outlet=75, Body Depth=160; DN 150: Diameter=450, Dome Height=160, Outlet=150, Body Depth=260", "Diameter / 2 - 74", "storm")
drain(ROOF, "Terrace Roof Drain", "Diameter=300, Grate Width=200, Outlet=75, Body Depth=180, Finish Height=60", FLANGE + """
// flat, for a roof that is walked on: its grate at the paving, over a riser on the roof's flange
let a = p.Grate_Width / 2.0;
let z = p.Finish_Height;
o.push(cyl(0, 0, min(a - 12, r - 62), -5, z - 10).material($Body));
o.push(extrude(rect(-a, -a, a, a).hole(rect(-a + 9, -a + 9, a - 9, a - 9)), z - 12, z).material($Grate));
o.push(bx(-a + 10, -a + 10, z - 10, a - 10, a - 10, z - 1).material($Grate));
let n = floor((2 * a - 40) / 14.0).to_int();
for i in 0..n { let x = -a + 27 + i * 14.0; o.push(bx(x - 3.5, -a + 22, z - 3, x + 3.5, a - 22, z + 0.6).material("Screen")); }
o.push(body(r - 62, p.Outlet, SIDE, p.Body_Depth, $Body));
""", "DN 75: ; DN 100: Diameter=360, Grate Width=250, Outlet=100, Body Depth=220; DN 50: Grate Width=150, Outlet=50", "Diameter / 2 - 62", "storm")
family(ROOF, "Parapet Scupper", "Width=300, Height=150, Wall Depth=250, Outlet=100, @Metal=Galvanized Steel", """
// through a parapet to a hopper on its outer face, y = 0; the roof is at -y
let t = p.Wall_Depth;
o.push(slab(rect(-w / 2, 0, w / 2, h).hole(rect(-w / 2 + 3, 3, w / 2 - 3, h - 3)), -t - 10, 20).material($Metal));
o.push(slab(rect(-w / 2 - 60, -4, w / 2 + 60, h + 60).hole(rect(-w / 2 + 2, 2, w / 2 - 2, h - 2)), -t - 8, -t - 4).material($Metal));
o.push(bx(-w / 2 - 60, -t - 160, -4, w / 2 + 60, -t - 4, -1).material($Metal));
for i in 0..5 { let x = -w / 2 + (i + 0.5) * w / 5; o.push(bx(x - 3, -t - 9, 3, x + 3, -t - 5, h - 3).material($Metal)); }
// the hopper
let q = |a, b0, b1, z| rr(-a, b0, a, b1, 4, z);
o.push(stack([q.call(p.Outlet / 2 + 6, 90 - p.Outlet / 2 - 6, 90 + p.Outlet / 2 + 6, -260), q.call(w / 2 + 30, 2, 190, -110), q.call(w / 2 + 30, 2, 190, 40), q.call(w / 2 + 20, 12, 180, 40), q.call(w / 2 + 20, 12, 180, -100)]).material($Metal));
""", "DN 100: ; DN 75: Width=200, Height=100, Outlet=75; DN 150: Width=450, Height=200, Outlet=150", joins=[pipe("Outlet", "storm", "out", (0, 90, -320), "-z", "Outlet", 70)])
family("Drainage/Fittings", "Floor Cleanout", "Diameter=150, Pipe Size=100, Body Depth=150, @Cover=Brushed Steel, @Body=Black Steel", """
let r = p.Diameter / 2.0;
o.push(extrude(ngon(r, 32).hole(ngon(r - 8, 32)), -12, 0).material($Cover));
o.push(cyl(0, 0, r - 9, -12, -1).material($Cover));
for a in [0, 90] { o.push(bx(-22, -3, -2, 22, 3, 0.5).rotate_z(a + 45).material("Screen")); }
for x in [-1, 1] { o.push(cyl(x * (r - 22), 0, 5, -2, 0.5).material("Screen")); }
o.push(cyl(0, 0, p.Pipe_Size / 2 + 8, -p.Body_Depth, -12).material($Body));
""" + PROUD, "DN 100: ; DN 50: Diameter=100, Pipe Size=50; DN 150: Diameter=220, Pipe Size=150", joins=[pipe("Drain", "waste", "both", (0, 0, "-Body Depth - 40"), "-z", "Pipe Size", 60)])

HEAD = """
// a sprinkler's frame, bulb and deflector, hanging from z = 0
fn head() {
    [cyl(0, 0, 11, -14, 0).material("Brass"), cyl(0, 0, 14, -8, -2).material("Brass"), rod([[-9, 0, -12], [-15, 0, -26], [-4, 0, -44]], 2.2).material("Brass"),
        rod([[9, 0, -12], [15, 0, -26], [4, 0, -44]], 2.2).material("Brass"), cyl(0, 0, 2.6, -40, -14).material("Signal Red"), cyl(0, 0, 5, -48, -40).material("Brass"), cyl(0, 0, 15, -50, -48).material("Brass")]
}
"""
HEADS = [arc(0, 0, 60, 0, 360, style="Overhead Lines"), dashed((-60, 0), (60, 0)), dashed((0, -60), (0, 60))]
family(FIRE, "Pendent Sprinkler", "Ceiling Height=2700, Pipe Size=15, @Rose=White Lacquer", HEAD + """
let c = p.Ceiling_Height;
o.push(mv(head(), 0, 0, c - 4));
o.push(lathe([[36, c - 3], [36, c], [12, c], [12, c - 9], [22, c - 9]]).material($Rose));
""", "K80: ; K115: Pipe Size=20", symbols=HEADS, joins=[pipe("Sprinkler water", "fire", "in", (0, 0, "Ceiling Height + 60"), "+z", "Pipe Size", 65)])
family(FIRE, "Upright Sprinkler", "Mounting Height=2900, Pipe Size=15", HEAD + "o.push(rx(head(), 180).map(|s| s.move(0, 0, p.Mounting_Height)));\n", "K80: ; K115: Pipe Size=20",
       symbols=HEADS, joins=[pipe("Sprinkler water", "fire", "in", (0, 0, "Mounting Height - 40"), "-z", "Pipe Size", 45)])
family(FIRE, "Sidewall Sprinkler", "Mounting Height=2500, Pipe Size=15, @Rose=White Lacquer", HEAD + """
let z = p.Mounting_Height;
o.push(rx(head(), -90).map(|s| s.move(0, -4, z)));
o.push(bx(-14, -58, z + 13, 14, -22, z + 15).material("Brass"));
o.push(cyl(0, 0, 36, 0, 4).rotate_x(90).move(0, 0, z).material($Rose));
""", "K80: ; K115: Pipe Size=20", symbols=[arc(0, 0, 60, 180, 360, style="Overhead Lines"), dashed((-60, 0), (60, 0)), dashed((0, 0), (0, -60))],
       joins=[pipe("Sprinkler water", "fire", "in", (0, 40, "Mounting Height"), "+y", "Pipe Size", 45)])
family(FIRE, "Hose Reel Cabinet", "Width=750, Depth=250, Height=800, Bottom Height=900, Pipe Size=25, @Cabinet=Signal Red", """
let b = p.Bottom_Height;
let c = b + h / 2;
o.push(bx(-w / 2, -4, b, w / 2, 0, b + h).material($Cabinet));
o.push(ring(-w / 2, b, w / 2, b + h, 6, -d, -4).material($Cabinet));
o.push(ring(-w / 2, b, w / 2, b + h, 70, -d - 20, -d).material($Cabinet));
o.push(bx(-w / 2 + 62, -d - 13, b + 62, w / 2 - 62, -d - 8, b + h - 62).material("Clear Glass"));
o.push(bx(w / 2 - 45, -d - 34, c - 60, w / 2 - 25, -d - 20, c + 60).material("Black Steel"));
// the reel and its hose
let r = min(w, h) / 2 - 95;
o.push(cyl(0, 0, r, 0, 6).rotate_x(90).move(0, -50, c).material($Cabinet));
o.push(cyl(0, 0, r * 0.48, 0, 6).rotate_x(90).move(0, -d + 30, c).material($Cabinet));
o.push(slab(ngon(r - 25, 28).hole(ngon(r * 0.4, 28)), -d + 34, -60).move(0, 0, c).material("Rubber"));
o.push(cyl(0, 0, r * 0.4, 0, d - 90).rotate_x(90).move(0, -56, c).material("Black Steel"));
o.push(rod([[r - 40, -d + 50, c - r * 0.5], [r - 40, -d + 50, b + 90]], 14).material("Black Steel"));
""", "DN 25: ; DN 33: Width=850, Depth=280, Height=900, Pipe Size=32", joins=[pipe("Fire water", "fire", "in", ("-Width / 2 - 50", "-Depth / 2", "Bottom Height + Height - 120"), "-x", "Pipe Size", 58)])
family(FIRE, "Pillar Hydrant", "Height=950, Pipe Size=100, Buried Depth=1000, @Body=Signal Red, @Caps=Cast Iron", """
o.push(lathe([[150, 0], [150, 25], [85, 45], [75, h * 0.6], [105, h * 0.62], [105, h * 0.82], [80, h * 0.92], [30, h * 0.96]]).material($Body));
o.push(extrude(ngon(28, 5), h * 0.95, h).material($Caps));
o.push(cyl(0, 0, 62, 0, 160).rotate_x(90).move(0, 0, h * 0.72).material($Caps));
for s in [-1, 1] { o.push(cyl(0, 0, 45, 0, 165).rotate_y(s * 90).move(0, 0, h * 0.72).material($Caps)); }
o.push(cyl(0, 0, 62, -p.Buried_Depth, 0).material($Caps));
o.push(rod([[0, 0, -p.Buried_Depth + 60], [0, 170, -p.Buried_Depth + 60]], 62).material($Caps));
""", "DN 100: ; DN 80: Pipe Size=80, Height=850", joins=[pipe("Fire water", "fire", "in", (0, 230, "-Buried Depth + 60"), "+y", "Pipe Size", 65)])
