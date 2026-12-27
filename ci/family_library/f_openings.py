"""Doors, windows and plain openings. The wall runs along x, its exterior toward +y; 0 is the opening's foot. A plan shows an
opening's symbols alone: its jambs where the cut takes them, its leaves standing open, its glass as lines."""
from kit import family, line, arc, swing

T = "Wall Thickness / 2"
IN = "Doors/Interior"
EN = "Doors/Entrance"
SL = "Doors/Sliding and Folding"
GA = "Doors/Garage and Industrial"
OP = "Openings"
W1, W2, W3 = "Windows/Opening", "Windows/Fixed and Shaped", "Windows/Louvres and Shutters"


def box(x0, y0, x1, y1, **k):
    return line((x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0), **k)


def jambs(y0=f"-{T}", y1=T, f="Frame Width"):
    return [box("-Width / 2", y0, f"-Width / 2 + {f}", y1), box(f"Width / 2 - {f}", y0, "Width / 2", y1)]


FRAME = """
let f = p.Frame_Width;
o.push(jambs(w, h, f, -t / 2, t / 2).material($Frame));
if p.Casing_Width > 0 { o.push(mt(casings(w, h, p.Casing_Width, 15, t), $Frame)); }
"""
STOP = "o.push(stops(w, h, f, p.Leaf_Thickness, t).material($Frame));\n"
BASE = "Width=900, Height=2100, Sill Height=0, Frame Width=45, Casing Width=60, Leaf Thickness=44"
LOOK = "@Frame=White Lacquer, @Leaf=White Lacquer, @Handle=Brushed Steel"
SIZES = "800 x 2100: Width=800; 900 x 2100: ; 1000 x 2100: Width=1000"
WIDE = "1600 x 2100: ; 1800 x 2200: Width=1800, Height=2200"

ONE = """
let k = p.Leaf_Thickness;
let a = w - 2 * f - 6;
let b = h - f - 8;
"""
HANG = """
o.push(mv(leaf(a, b, k, cells, $Leaf, GLASS), -a / 2, t / 2, 5));
"""
LEVER = "o.push(mv(mt(levers(a - 60, 1045, k), $Handle), -a / 2, t / 2, 5));\n"
INWARD = "o = my(o);\n"
RUN = "Width - 2 * Frame Width"


def door(folder, name, cells, ps="", ty=SIZES, base=BASE, look=LOOK, inward=False, more="", handle=LEVER, glass=False, symbols=()):
    """One hinged leaf, `cells` what its panels and lights are."""
    side = f"-{T}" if inward else T
    code = FRAME + STOP + ONE + cells + HANG.replace("GLASS", "$Glass" if glass else '"Clear Glass"') + handle + more + (INWARD if inward else "")
    family(folder, name, ", ".join(x for x in (base, ps, look) if x), "", ty, category="door", operation="swing", hidden=code,
           symbols=[*jambs(), *swing("-Width / 2 + Frame Width", RUN, y=side, out=-1 if inward else 1), *symbols])


def pair(folder, name, cells, ps="", ty=WIDE, look=LOOK, inward=False, more="", handle=LEVER, glass=False, base=BASE.replace("Width=900", "Width=1600", 1)):
    """Two leaves that meet in the middle, each as `cells` says."""
    side, out = (f"-{T}", -1) if inward else (T, 1)
    one = HANG.replace("GLASS", "$Glass" if glass else '"Clear Glass"') + handle
    code = FRAME + STOP + ONE.replace("w - 2 * f - 6", "w / 2 - f - 4.5") + cells + "let kept = o;\no = [];\n" + one.replace("-a / 2", "-w / 2 + f + 3") + \
        "kept.push(o);\nkept.push(mir(o));\no = kept;\n" + more + (INWARD if inward else "")
    half = "Width / 2 - Frame Width"
    family(folder, name, ", ".join(x for x in (base, ps, look) if x), "", ty, category="door", operation="double-swing", hidden=code,
           symbols=[*jambs(), *swing("-Width / 2 + Frame Width", half, y=side, out=out), *swing(half, half, left=False, y=side, out=out)])


# Panels and lights
PLAIN = "let cells = [];\n"
FOUR = """
let s = min(110.0, a * 0.14);
let m = b * 0.42;
let cells = [];
for q in [[s, (a - s) / 2], [(a + s) / 2, a - s]] { cells.push([q[0], s * 1.8, q[1], m - s * 0.6, 18, false]); cells.push([q[0], m + s * 0.6, q[1], b - s, 18, false]); }
"""
SHAKER = """
let s = min(110.0, a * 0.16);
let n = max(p.Panels, 1);
let cells = [];
let v = (b - s * 1.7 - s * n) / n;
for i in 0..n { cells.push([s, s * 1.7 + (v + s) * i, a - s, s * 1.7 + (v + s) * i + v, 12, false]); }
"""
GRID = """
let s = min(105.0, a * 0.16);
let bar = 28.0;
let nx = max(p.Columns, 1);
let nz = max(p.Rows, 1);
let low = max(p.Solid_Height, s * 1.8);
let cells = [];
if p.Solid_Height > s * 3 { cells.push([s, s * 1.8, a - s, p.Solid_Height - s, 16, false]); }
let u = (a - 2 * s - bar * (nx - 1)) / nx;
let v = (b - s - low - bar * (nz - 1)) / nz;
for i in 0..nx { for j in 0..nz { cells.push([s + (u + bar) * i, low + (v + bar) * j, s + (u + bar) * i + u, low + (v + bar) * j + v, 8, true]); } }
"""

door(IN, "Flush Door", PLAIN, ty=SIZES + "; Oak 900 x 2100: Leaf=Oak, Frame=Oak; Black 900 x 2100: Leaf=Black Ash, Frame=Black Ash, Handle=Brass")
door(IN, "Shaker Door", SHAKER, "#Panels=2", ty="Two Panel 900: ; One Panel 900: Panels=1; Five Panel 900: Panels=5; Sage 800: Width=800, Leaf=Sage Lacquer, Handle=Brass")
door(IN, "Four-Panel Door", FOUR, ty=SIZES + "; Ink 900 x 2100: Leaf=Ink Blue Lacquer, Handle=Brass")
door(IN, "Glazed Interior Door", GRID, "#Columns=2, #Rows=5, Solid Height=0", look=LOOK + ", @Glass=Clear Glass", glass=True,
     ty="Two by Five: ; Full Light: Columns=1, Rows=1; Half Light: Columns=3, Rows=3, Solid Height=950; Black Steel Look: Columns=2, Rows=4, Leaf=Black Steel, Frame=Black Steel; Frosted: Columns=1, Rows=1, Glass=Frosted Glass")
door(IN, "Louvred Door", """
let s = 90.0;
let cells = [];
for q in [[160.0, b * 0.45], [b * 0.45 + s, b - s]] { cells.push([s, q[0], a - s, q[1], 6, false]); }
""", more="""
for q in [[160.0, b * 0.45], [b * 0.45 + s, b - s]] { let n = floor((q[1] - q[0]) / 45).to_int(); for i in 0..n { o.push(bx(-a / 2 + s, -17, -4, a / 2 - s, 17, 4).rotate_x(-35).move(0, t / 2 - k / 2, 5 + q[0] + (i + 0.5) * (q[1] - q[0]) / n).material($Leaf)); } }
""", ty="800 x 2100: Width=800; 600 x 2100: Width=600; Oak 800 x 2100: Width=800, Leaf=Oak")
door(IN, "Porthole Door", """
let cells = [];
""", "Porthole Diameter=380", look=LOOK + ", @Glass=Frosted Glass", more="""
let r = min(p.Porthole_Diameter / 2.0, a / 2 - 120);
for y in [t / 2, t / 2 - k - 10] { o.push(slab(ngon(r + 28, 32).hole(ngon(r, 32)).move(0, 1500), y, y + 10).material($Handle)); o.push(slab(ngon(r, 32).move(0, 1500), y + 2, y + 5).material($Glass)); }
""", ty="900 x 2100: ; Clay 900 x 2100: Leaf=Clay Lacquer, Handle=Brass")
door(IN, "Fire Door", "let cells = [[a - 260, 1150.0, a - 110, 1900.0, 14.0, true]];\n", "@Glass=Clear Glass",
     look="@Frame=Signal Red, @Leaf=Birch, @Handle=Brushed Steel", glass=True, base=BASE.replace("Leaf Thickness=44", "Leaf Thickness=54").replace("Casing Width=60", "Casing Width=40"), more="""
// kick plates and the closer
for y in [t / 2, t / 2 - k - 2] { o.push(bx(-a / 2 + 20, y, 25, a / 2 - 20, y + 2, 225).material($Handle)); }
o.push(bx(-a / 2 + 70, t / 2, b - 75, -a / 2 + 300, t / 2 + 45, b - 15).material($Handle));
o.push(rod([[-a / 2 + 200, t / 2 + 30, b - 10], [-a / 2 + 420, t / 2 + 110, b], [-a / 2 + 330, t / 2 + 5, b + 25]], 7).material($Handle));
""", ty="900 x 2100: ; 1000 x 2100: Width=1000; Grey 1000 x 2100: Width=1000, Leaf=White Steel, Frame=Cast Iron")
door(IN, "Stable Door", """
let s = 105.0;
let cells = [];
""", handle="", more="""
let m = p.Split_Height;
o = o.filter(|q| type_of(q) != "array" || q.len() != 1);
for q in [[0.0, m - 2], [m + 2, b]] {
    let cs = [[s, s, a - s, q[1] - q[0] - s, 14, false]];
    o.push(mv(leaf(a, q[1] - q[0], k, cs, $Leaf, "Clear Glass"), -a / 2, t / 2, 5 + q[0]));
}
o.push(bx(-a / 2 - 0, t / 2, m - 20, a / 2, t / 2 + 45, m + 5).material($Leaf));
o.push(mv(mt(levers(a - 60, m - 110, k), $Handle), -a / 2, t / 2, 5));
""", ps="Split Height=1100", look=LOOK.replace("@Leaf=White", "@Leaf=Sage"), ty="900 x 2100: ; Oak 1000 x 2100: Width=1000, Leaf=Oak, Frame=Oak")

pair(IN, "Double Flush Door", PLAIN, ty=WIDE + "; Walnut 1600 x 2100: Leaf=Walnut, Frame=Walnut, Handle=Brass")
pair(IN, "Double Panelled Door", FOUR, ty="1600 x 2100: ; Clay 1800 x 2400: Width=1800, Height=2400, Leaf=Clay Lacquer, Handle=Brass")
pair(IN, "Double Glazed-Grid Door", GRID, "#Columns=2, #Rows=5, Solid Height=0", look="@Frame=Black Steel, @Leaf=Black Steel, @Handle=Black Steel, @Glass=Clear Glass", glass=True,
     ty="1600 x 2100: ; 1800 x 2400 Low Panel: Width=1800, Height=2400, Solid Height=700, Rows=4; White 1600 x 2100: Leaf=White Lacquer, Frame=White Lacquer, Handle=Brass")

# a wide leaf and a narrow one
u = "(Width - 2 * Frame Width)"
family(IN, "Unequal Double Door", BASE.replace("Width=900", "Width=1300", 1) + ", Main Leaf=900, " + LOOK, "", "1300 x 2100: ; 1500 x 2100: Width=1500, Main Leaf=1000", category="door", operation="double-swing", hidden=FRAME + STOP + """
let k = p.Leaf_Thickness;
let clear = w - 2 * f;
let m = min(max(p.Main_Leaf * 1.0, clear / 2), clear - 200);
let b = h - f - 8;
let s = 100.0;
let two = |a| [[s, 180.0, a - s, 900.0, 14, false], [s, 1000.0, a - s, b - s, 14, false]];
o.push(mv(leaf(m - 4, b, k, two.call(m - 4), $Leaf, "Clear Glass"), -w / 2 + f + 3, t / 2, 5));
o.push(mv(leaf(clear - m - 4, b, k, two.call(clear - m - 4), $Leaf, "Clear Glass"), -w / 2 + f + m + 1, t / 2, 5));
o.push(mv(mt(levers(m - 60, 1045, k), $Handle), -w / 2 + f + 3, t / 2, 5));
""", symbols=[*jambs(), *swing("-Width / 2 + Frame Width", "Main Leaf"), *swing("Width / 2 - Frame Width", f"{u} - Main Leaf", left=False)])

# half-height swinging leaves
family(IN, "Saloon Doors", "Width=1000, Height=2100, Sill Height=0, Frame Width=45, Casing Width=60, Leaf Thickness=32, Bottom=450, Leaf Height=1050, @Frame=Walnut, @Leaf=Walnut", "",
       "1000: ; 1400: Width=1400", category="door", operation="double-swing", hidden=FRAME + """
let k = p.Leaf_Thickness;
let a = w / 2 - f - 6;
let z = p.Bottom;
let v = p.Leaf_Height;
let top = |x| v - 170 * sind(x / a * 90) * sind(x / a * 90);
let shape = [[0, 0], [a, 0]];
for i in 0..=8 { let x = a - a * i / 8; shape.push([x, top.call(x)]); }
let inner = [[70, 80], [a - 60, 80]];
for i in 0..=6 { let x = a - 60 - (a - 130) * i / 6; inner.push([x, top.call(x) - 90]); }
let one = [slab(polygon(shape).hole(polygon(inner)), -k / 2, k / 2)];
let n = floor((v - 300) / 55).to_int();
for i in 0..n { let e = 105 + i * 55; if e < top.call(a - 60) - 100 { one.push(bx(66, -16, -4, a - 56, 16, 4).rotate_x(-30).move(0, 0, e)); } }
let one = mt(mv(one, -w / 2 + f + 4, 0, z), $Leaf);
o.push(one);
o.push(mir(one));
""", symbols=[*jambs(), *[x for s in (1, -1) for x in (*swing("-Width / 2 + Frame Width", "Width / 2 - Frame Width", y="0", out=s), *swing("Width / 2 - Frame Width", "Width / 2 - Frame Width", left=False, y="0", out=s))]])

# Entrance doors open inward
OUTER = "@Frame=Ink Blue Lacquer, @Leaf=Ink Blue Lacquer, @Handle=Brass"
door(EN, "Slatted Front Door", PLAIN, "Slat Width=75", look="@Frame=Black Steel, @Leaf=Oak, @Handle=Black Steel", inward=True, base=BASE.replace("Width=900", "Width=1000", 1).replace("Leaf Thickness=44", "Leaf Thickness=68"), handle="", more="""
let n = max(floor((a - 20) / max(p.Slat_Width, 20)).to_int(), 1);
let e = (a - 20.0) / n;
for i in 0..n { o.push(bx(-a / 2 + 10 + e * i + 4, t / 2 - k - 14, 15, -a / 2 + 10 + e * (i + 1) - 4, t / 2 - k, b - 5).material($Leaf)); }
o.push(mt(mv(bars(a - 90, 300, 1750, k + 14), -a / 2, t / 2, 0), $Handle));
""", ty="1000 x 2100: ; 1100 x 2400: Width=1100, Height=2400; Black Ash 1000: Leaf=Black Ash, Handle=Brass")
door(EN, "Panelled Front Door", """
let s = 115.0;
let c = a / 2;
let cells = [[s, 210.0, c - s / 2, 800.0, 22, false], [c + s / 2, 210.0, a - s, 800.0, 22, false], [s, 930.0, c - s / 2, b - 420, 22, false], [c + s / 2, 930.0, a - s, b - 420, 22, false], [s, b - 320, c - s / 2, b - s, 10, true], [c + s / 2, b - 320, a - s, b - s, 10, true]];
""", look=OUTER + ", @Glass=Frosted Glass", glass=True, inward=True, base=BASE.replace("Width=900", "Width=1000", 1).replace("Leaf Thickness=44", "Leaf Thickness=60"), more="""
o.push(bx(-120, t / 2 - k - 5, 1000, 120, t / 2 - k, 1055).material($Handle));
o.push(cyl(0, 0, 18, 0, 45).rotate_x(90).move(0, t / 2 - k, 1500).material($Handle));
""", ty="1000 x 2100: ; Red 1000 x 2100: Leaf=Signal Red, Frame=White Lacquer; Sage 900 x 2100: Width=900, Leaf=Sage Lacquer, Frame=White Lacquer")
door(EN, "Three-Light Front Door", """
let cells = [];
for i in 0..3 { cells.push([a - 330, b * (0.24 + i * 0.25), a - 170, b * (0.24 + i * 0.25) + 330, 24, true]); }
""", look="@Frame=Cast Iron, @Leaf=Cast Iron, @Handle=Brushed Steel, @Glass=Frosted Glass", glass=True, inward=True, base=BASE.replace("Width=900", "Width=1000", 1).replace("Leaf Thickness=44", "Leaf Thickness=68"),
     handle="o.push(mt(mv(bars(a - 80, 550, 1550, k), -a / 2, t / 2, 5), $Handle));\n", ty="1000 x 2100: ; Oak 1000 x 2100: Leaf=Oak; Clay 1100 x 2200: Width=1100, Height=2200, Leaf=Clay Lacquer")

# a leaf between sidelights, a light over it all
SIDE = "min(Sidelight Width, (Width - 700) / 2)"
family(EN, "Front Door with Sidelights", "Width=1600, Height=2500, Sill Height=0, Frame Width=60, Casing Width=0, Leaf Thickness=68, Sidelight Width=350, Transom Height=350, @Frame=Black Steel, @Leaf=Oak, @Glass=Clear Glass, @Handle=Black Steel", "",
       "1600 x 2500: ; 2000 x 2500: Width=2000, Sidelight Width=500; 1600 x 2150: Height=2150, Transom Height=0; Sage 1600 x 2500: Leaf=Sage Lacquer, Frame=White Lacquer, Handle=Brass", category="door", operation="swing", hidden="""
let f = p.Frame_Width;
let k = p.Leaf_Thickness;
let y0 = -t / 2;
let y1 = min(t / 2, y0 + 110);
let e = min(p.Sidelight_Width * 1.0, (w - 700) / 2.0);
let tr = max(p.Transom_Height, 0);
let m = if tr > f * 2 { h - tr } else { h };
o.push(jambs(w, h, f, y0, y1).material($Frame));
let x = w / 2 - e;
for s in [-1, 1] {
    o.push(bx(min(s * x, s * (x - f)), y0, 0, max(s * x, s * (x - f)), y1, m - f).material($Frame));
    o.push(bx(min(s * x, s * (w / 2 - f)), y0, 0, max(s * x, s * (w / 2 - f)), y1, 120).material($Frame));
    for y in [y0 + 40, y0 + 62] { o.push(bx(min(s * x, s * (w / 2 - f)), y, 120, max(s * x, s * (w / 2 - f)), y + 6, m - f).material($Glass)); }
}
if tr > f * 2 { o.push(bx(-w / 2 + f, y0, m - f, w / 2 - f, y1, m).material($Frame)); for y in [y0 + 40, y0 + 62] { o.push(bx(-w / 2 + f, y, m, w / 2 - f, y + 6, h - f).material($Glass)); } }
let a = 2 * (x - f) - 6;
let b = m - f - 8;
o.push(mv(leaf(a, b, k, [], $Leaf, $Glass), -a / 2, y0 + k, 5));
let n = floor(b / 260).to_int();
for i in 1..n { o.push(bx(-a / 2 + 10, y0 + k, 5 + i * b / n - 4, a / 2 - 10, y0 + k + 3, 5 + i * b / n + 4).material($Frame)); }
o.push(mt(mv(bars(a - 80, 400, 1700, k), -a / 2, y0 + k, 0), $Handle));
""", symbols=[*jambs(f"-{T}", f"min({T}, -{T} + 110)"),
              *[box(a, f"-{T}", b, f"min({T}, -{T} + 110)") for a, b in ((f"-Width / 2 + {SIDE}", f"-Width / 2 + {SIDE} + Frame Width"), (f"Width / 2 - {SIDE} - Frame Width", f"Width / 2 - {SIDE}"))],
              *[line((a, f"-{T} + {y}"), (b, f"-{T} + {y}")) for a, b in (("-Width / 2 + Frame Width", f"-Width / 2 + {SIDE}"), (f"Width / 2 - {SIDE}", "Width / 2 - Frame Width")) for y in (43, 65)],
              *swing(f"-Width / 2 + {SIDE} + Frame Width", f"Width - 2 * {SIDE} - 2 * Frame Width", y=f"-{T}", out=-1)])

pair(EN, "French Doors", GRID, "#Columns=2, #Rows=4, Solid Height=500", look="@Frame=White Lacquer, @Leaf=White Lacquer, @Handle=Brass, @Glass=Clear Glass", glass=True,
     ty="1600 x 2100: ; 1800 x 2400: Width=1800, Height=2400, Rows=5; Full Light 1600: Columns=1, Rows=1, Solid Height=0; Sage 1600 x 2100: Leaf=Sage Lacquer, Frame=Sage Lacquer")

# Two leaves, each with a double-glazed window of its own size
two = "Width=1800, Height=2200, Sill Height=0, Frame Width=45, Casing Width=50, Leaf Thickness=50, Left Window Width=610, Left Window Height=1800, Left Window Bottom=230, Right Window Width=610, Right Window Height=1800, Right Window Bottom=230, Glass Thickness=6, Glass Gap=16, Handle Length=1200, Handle Centre Height=1100"
def sizes(w, h, a, b):
    return f"Width={w}, Height={h}, " + ", ".join(f"{s} Window Width={a}, {s} Window Height={b}" for s in ("Left", "Right"))
family(EN, "Double Glass Door", two + ", @Frame=Walnut, @Leaf=Walnut, @Glass=Clear Glass, @Handle=Brushed Steel", "",
       f"1600 x 2100: {sizes(1600, 2100, 510, 1700)}; 1800 x 2200: ; 2000 x 2400: {sizes(2000, 2400, 710, 2000)}; Narrow Light 1800: {sizes(1800, 2200, 250, 1700)}", category="door", operation="double-swing", hidden="""
fn glazed(a, b, k, ww, wh, wb, wood, glass) {
    let r = 90.0;
    ww = min(ww * 1.0, a - 2 * r);
    wb = max(wb * 1.0, r);
    wh = min(wh * 1.0, b - r - wb);
    if ww < 40 || wh < 40 { return [slab(rect(a, b), -k, 0).material(wood)]; }
    let x = (a - ww) / 2;
    let hole = rect(x, wb, x + ww, wb + wh);
    let g = min(p.Glass_Thickness * 1.0, k / 4.0);
    let air = max(min(p.Glass_Gap * 1.0, k - 2 * g - 4), 2.0);
    let m = -k / 2.0;
    [slab(rect(a, b).hole(hole), -k, 0).material(wood), slab(hole, m - air / 2 - g, m - air / 2).material(glass), slab(hole, m + air / 2, m + air / 2 + g).material(glass),
        slab(hole.hole(rect(x + 10, wb + 10, x + ww - 10, wb + wh - 10)), m - air / 2, m + air / 2).material(p.Handle_Material),
        slab(rect(x - 15, wb - 15, x + ww + 15, wb + wh + 15).hole(hole), 0, 5).material(wood), slab(rect(x - 15, wb - 15, x + ww + 15, wb + wh + 15).hole(hole), -k - 5, -k).material(wood)]
}
""" + FRAME + STOP + """
let k = p.Leaf_Thickness;
let a = w / 2 - f - 4.5;
let b = h - f - 8;
let at = |s| mv(s, -w / 2 + f + 3, t / 2, 5);
o.push(at.call(glazed(a, b, k, p.Left_Window_Width, p.Left_Window_Height, p.Left_Window_Bottom, $Leaf, $Glass)));
o.push(mir(at.call(glazed(a, b, k, p.Right_Window_Width, p.Right_Window_Height, p.Right_Window_Bottom, $Leaf, $Glass))));
let n = min(p.Handle_Length * 1.0, b - 200);
let z = max(p.Handle_Centre_Height - n / 2, 60.0);
let hs = at.call(mt(bars(a - 50, z, min(z + n, b - 60), k), $Handle));
o.push(hs);
o.push(mir(hs));
""", symbols=[*jambs(), *swing("-Width / 2 + Frame Width", "Width / 2 - Frame Width"), *swing("Width / 2 - Frame Width", "Width / 2 - Frame Width", left=False)])

# Arched openings: a void as the arch is cuts the wall
ARCH = """
// the outline of an opening w wide with a round head reaching h, set in by e
fn arch(w, h, e) {
    let r = w / 2.0;
    let q = [[-r + e, 0], [r - e, 0]];
    for i in 0..=16 { q.push([(r - e) * cosd(i * 11.25), h - r + (r - e) * sind(i * 11.25)]); }
    polygon(q)
}
"""


def arched():
    return [(ARCH + "o.push(slab(arch(w, h, 0), -t / 2 - 50, t / 2 + 50));", {"void": True, "cuts": "host"})]


family(EN, "Arched Front Door", "Width=1000, Height=2400, Sill Height=0, Frame Width=60, Leaf Thickness=60, @Frame=Walnut, @Leaf=Walnut, @Handle=Cast Iron", "",
       "1000 x 2400: ; 1100 x 2600: Width=1100, Height=2600; Sage 1000 x 2400: Leaf=Sage Lacquer, Frame=White Lacquer", category="door", operation="swing", forms=[*arched(), (ARCH + """
let f = p.Frame_Width;
let k = p.Leaf_Thickness;
o.push(slab(polygon([[-w / 2, 0], [-w / 2 + f, 0], [-w / 2 + f, h - w / 2], [-w / 2, h - w / 2]]), -t / 2, t / 2).material($Frame));
o.push(slab(polygon([[w / 2 - f, 0], [w / 2, 0], [w / 2, h - w / 2], [w / 2 - f, h - w / 2]]), -t / 2, t / 2).material($Frame));
let q = [];
for i in 0..=16 { q.push([w / 2 * cosd(i * 11.25), h - w / 2 + w / 2 * sind(i * 11.25)]); }
for i in 0..=16 { q.push([-(w / 2 - f) * cosd(i * 11.25), h - w / 2 + (w / 2 - f) * sind(i * 11.25)]); }
o.push(slab(polygon(q), -t / 2, t / 2).material($Frame));
o.push(slab(arch(w - 2 * f - 4, h - f - 3, 0), -t / 2, -t / 2 + k).move(0, 0, 4).material($Leaf));
// boards, and two long iron straps
let a = w / 2 - f - 4;
for i in 1..6 { let x = -a + i * 2 * a / 6; let z = h - w / 2 + sqrt(max(a * a - x * x, 0)); for y in [-t / 2 + k, -t / 2 - 2] { o.push(bx(x - 3, y, 30, x + 3, y + 2, z - 12).material($Handle)); } }
for z in [420, 1500] { o.push(slab(polygon([[-a, z - 25], [a * 0.5, z - 18], [a * 0.72, z], [a * 0.5, z + 18], [-a, z + 25]]), -t / 2 + k, -t / 2 + k + 7).material($Handle)); }
for q in mt(levers(0, 0, k), $Handle) { o.push(mv(q, a - 70, -t / 2 + k, 1040)); }
""", {"visibility": {"plan": False}})], symbols=[*jambs(), *swing("-Width / 2 + Frame Width", RUN, y=f"-{T}", out=-1)])

# turns about a pivot set in from its edge
q = "(Width - 2 * Frame Width)"
family(EN, "Pivot Front Door", "Width=1500, Height=2700, Sill Height=0, Frame Width=50, Casing Width=0, Leaf Thickness=80, Pivot=350, @Frame=Black Steel, @Leaf=Walnut, @Handle=Brass", "",
       "1500 x 2700: ; 1300 x 2400: Width=1300, Height=2400, Pivot=300; Dark 1500 x 2700: Leaf=Black Ash", category="door", operation="swing", hidden=FRAME + ONE + """
o.push(bx(-a / 2, -k / 2, 5, a / 2, k / 2, 5 + b).material($Leaf));
let n = 5;
for i in 1..n { for y in [-k / 2 - 2, k / 2] { o.push(bx(-a / 2 + 12, y, 5 + b * i / n - 5, a / 2 - 12, y + 2, 5 + b * i / n + 5).material($Handle)); } }
for y in [-k / 2 - 40, k / 2 + 15] { o.push(bx(a / 2 - 130, y, 450, a / 2 - 90, y + 25, b - 450).material($Handle)); for z in [560, b - 560] { o.push(bx(a / 2 - 120, min(y + 25, k / 2 - 1), z, a / 2 - 100, max(y, -k / 2 + 1), z + 20).material($Handle)); } }
""", symbols=[*jambs(), box("-Width / 2 + Frame Width + Pivot - 40", "-Pivot", "-Width / 2 + Frame Width + Pivot + 40", f"{q} - Pivot", sub="Opening"),
              arc("-Width / 2 + Frame Width + Pivot", 0, f"{q} - Pivot", 0, 90, sub="Opening"), arc("-Width / 2 + Frame Width + Pivot", 0, "Pivot", 180, 270, sub="Opening")])

ROT = "Diameter / 2"
family(EN, "Revolving Door", "Diameter=2400, Width=2400, Height=2600, Sill Height=0, Door Height=2200, #Wings=4, @Frame=Black Steel, @Glass=Clear Glass", "",
       "2400 Four Wing: ; 2100 Three Wing: Diameter=2100, Width=2100, Wings=3; 3000 Four Wing: Diameter=3000, Width=3000, Height=2700", category="door", operation="fixed", hidden="""
let r = min(p.Diameter, w) / 2.0;
let e = min(p.Door_Height, h - 200);
o.push(extrude(ngon(r, 36), h - 30, h).material($Frame));
o.push(extrude(ngon(r, 36).hole(ngon(r - 45, 36)), e, h - 30).material($Frame));
o.push(extrude(ngon(r - 45, 36), e, e + 30).material($Frame));
for s in [0, 180] {
    o.push(mt(wrap(0, 0, r - 12, r - 12, 14, s - 42, s + 42, 7, 60, e), $Glass));
    o.push(mt(wrap(0, 0, r, r, 40, s - 42, s + 42, 7, 0, 60), $Frame));
    for a in [s - 43, s + 43] { o.push(bx(r - 50, -25, 0, r, 25, e).rotate_z(a).material($Frame)); }
}
let n = max(min(p.Wings, 6), 3);
for i in 0..n { let a = i * 360.0 / n + 45;
    o.push(ring(30, 20, r - 60, e - 15, 55, -20, 20).rotate_z(a).material($Frame));
    o.push(slab(rect(80, 70, r - 110, e - 65), -5, 5).rotate_z(a).material($Glass));
    o.push(rod([[r * 0.35, 20, 1050], [r * 0.35, 70, 1050], [r * 0.75, 70, 1050], [r * 0.75, 20, 1050]], 11).rotate_z(a).material($Frame)); }
o.push(cyl(0, 0, 35, 0, e).material($Frame));
// where the wall is wider than the drum, its reveal
o.push(bx(-w / 2, -t / 2, h - 30, w / 2, t / 2, h).material($Frame));
""", symbols=[*[arc(0, 0, r, a, b) for r in (ROT, f"{ROT} - 40") for a, b in ((-42, 42), (138, 222))],
              *[line((f"0 - ({ROT} - 60) * 0.7071", f"0 - ({ROT} - 60) * {k} * 0.7071"), (f"({ROT} - 60) * 0.7071", f"({ROT} - 60) * {k} * 0.7071"), visible="Wings = 4", sub="Opening") for k in (1, -1)],
              *[line(("0", "0"), (f"({ROT} - 60) * {c}", f"({ROT} - 60) * {s}"), visible="Wings = 3", sub="Opening") for c, s in ((0.7071, 0.7071), (-0.9659, 0.2588), (0.2588, -0.9659))],
              *[line((f"{s}{ROT} * 0.7431", f"0 - {ROT} * 0.6691"), (f"{s}({ROT} - 40) * 0.7431", f"0 - ({ROT} - 40) * 0.6691")) for s in ("", "-")]])

# sliding
PANES = """
let f = p.Frame_Width;
let y1 = t / 2 - min(60, t / 5);
let e = min(p.Frame_Depth, t);
let y0 = y1 - e;
"""


Y1 = f"{T} - min(60, Wall Thickness / 5)"
Y0 = f"{Y1} - min(Frame Depth, Wall Thickness)"
clear = "(Width - 2 * Frame Width)"
def track(i, n, on, back, thick=36):
    """Pane `i` of `n` in plan, `on` one track or the other."""
    a = f"-Width / 2 + Frame Width + {clear} * {i} / {n}"
    b = f"-Width / 2 + Frame Width + {clear} * {i + 1} / {n}"
    m = f"{Y1} - min(Frame Depth, Wall Thickness) * {0.28 if on else 0.72}"
    return [box(f"{a} - {20 if i else 0}", f"{m} - {thick // 2}", f"{b} + {20 if i < n - 1 else 0}", f"{m} + {thick // 2}", sub="Opening", visible=back)]


family(SL, "Sliding Patio Door", "Width=2400, Height=2200, Sill Height=0, Frame Width=55, Frame Depth=140, #Panes=2, @Frame=Cast Iron, @Glass=Clear Glass, @Handle=Black Steel", "",
       "Two Pane 2400: ; Three Pane 3600: Width=3600, Panes=3; Four Pane 4800: Width=4800, Panes=4; Oak Two Pane 2400: Frame=Oak", category="door", operation="sliding", hidden=PANES + """
o.push(ring(-w / 2, 0, w / 2, h, f, y0, y1).material($Frame));
let n = max(min(p.Panes, 6), 2);
let c = (w - 2 * f) / (n * 1.0);
for i in 0..n {
    let front = if n == 4 { i == 0 || i == 3 } else { i % 2 == 0 };
    let m = y1 - e * if front { 0.28 } else { 0.72 };
    o.push(sash(-w / 2 + f + c * i - if i > 0 { 25 } else { 0 }, f + 2, -w / 2 + f + c * (i + 1) + if i < n - 1 { 25 } else { 0 }, h - f - 2, 65, m - 22, m + 22, $Frame, $Glass));
    if !front { let x = if i == 1 && n == 4 { -w / 2 + f + c * (i + 1) - 12 } else { -w / 2 + f + c * i + 8 }; for y in [m - 60, m + 45] { o.push(bx(x - 8, y, 850, x + 8, y + 15, 1250).material($Handle)); } o.push(bx(x - 6, m - 50, 900, x + 6, m + 50, 912).material($Handle)); o.push(bx(x - 6, m - 50, 1190, x + 6, m + 50, 1202).material($Handle)); }
}
""", symbols=[*jambs(Y0, Y1), line(("-Width / 2", Y1), ("Width / 2", Y1)), line(("-Width / 2", Y0), ("Width / 2", Y0)),
              *[s for n in (2, 3, 4) for i in range(n) for s in track(i, n, (i in (0, 3)) if n == 4 else i % 2 == 0, f"Panes = {n}")]])

family(SL, "Pocket Door", "Width=900, Height=2100, Sill Height=0, Frame Width=40, Casing Width=60, Leaf Thickness=40, " + LOOK, "",
       "900 x 2100: ; 800 x 2100: Width=800; Oak 1000 x 2100: Width=1000, Leaf=Oak", category="door", operation="sliding", hidden=FRAME + ONE + """
let s = 100.0;
let cells = [[s, s * 1.8, a - s, b - s, 12, false]];
o.push(mv(leaf(a + 10, b, k, cells, $Leaf, "Clear Glass"), -a / 2, k / 2, 5));
for y in [k / 2, -k / 2 - 3] { o.push(slab(rounded_rect(36, 170, 17).move(a / 2 - 60, 960), y, y + 3).material($Handle)); }
""", symbols=[*jambs(), box("-Width / 2 - Width * 0.7", "-Leaf Thickness / 2", "-Width / 2 + Width * 0.25", "Leaf Thickness / 2", sub="Opening"),
              line(("-Width / 2 - Width", "-Leaf Thickness / 2 - 12"), ("-Width / 2 - Width", "Leaf Thickness / 2 + 12"), ("-Width / 2", "Leaf Thickness / 2 + 12"), style="Hidden Lines"),
              line(("-Width / 2 - Width", "-Leaf Thickness / 2 - 12"), ("-Width / 2", "-Leaf Thickness / 2 - 12"), style="Hidden Lines")])

family(SL, "Barn Door", "Width=1000, Height=2100, Sill Height=0, Frame Width=25, Casing Width=60, Leaf Thickness=42, @Frame=White Lacquer, @Leaf=Oak, @Rail=Black Steel", "",
       "1000 x 2100: ; 1200 x 2300: Width=1200, Height=2300; Sage 1000 x 2100: Leaf=Sage Lacquer", category="door", operation="sliding", hidden=FRAME + """
// hung on a rail on the inside face, wide enough to lap the opening
let k = p.Leaf_Thickness;
let a = w + 120.0;
let b = h + 60.0;
let y = -t / 2 - 40;
let n = 6;
for i in 0..n { o.push(bx(-a / 2 + a * i / n + 1.5, y - k + 14, 12, -a / 2 + a * (i + 1) / n - 1.5, y - 8, b).material($Leaf)); }
for z in [12, b * 0.5 - 60, b - 130] { o.push(bx(-a / 2, y - k, z, a / 2, y - k + 16, z + 125).material($Leaf)); }
for x in [-a / 2, a / 2 - 120] { o.push(bx(x, y - k, 12, x + 120, y - k + 16, b).material($Leaf)); }
let d1 = polygon([[-a / 2 + 120, 137], [-a / 2 + 250, 137], [a / 2 - 120, b * 0.5 - 60], [a / 2 - 250, b * 0.5 - 60]]);
o.push(slab(d1, y - k, y - k + 14).material($Leaf));
o.push(bx(-a / 2 - 60, y - 12, b + 70, a / 2 + a * 0.98, y - 4, b + 110).material($Rail));
for i in 0..5 { let x = -a / 2 + i * (a * 1.95) / 4; o.push(cyl(0, 0, 9, 0, 40).rotate_x(-90).move(x, y - 8, b + 90).material($Rail)); }
for x in [-a / 2 + 160, a / 2 - 160] { o.push(cyl(0, 0, 58, 0, 14).rotate_x(90).move(x, y - 4, b + 160).material($Rail)); o.push(bx(x - 22, y - k - 6, b - 260, x + 22, y - k, b + 175).material($Rail)); }
o.push(rod([[a / 2 - 180, y - k, 880], [a / 2 - 180, y - k - 50, 880], [a / 2 - 180, y - k - 50, 1200], [a / 2 - 180, y - k, 1200]], 11).material($Rail));
""",

       symbols=[*jambs(), box("-Width / 2 + Width * 0.45", f"-{T} - 40 - Leaf Thickness", "Width / 2 + Width * 0.45 + 120", f"-{T} - 40", sub="Opening"),
                line(("-Width / 2 - 120", f"-{T} - 22"), ("Width * 1.5 + 110", f"-{T} - 22"))])

family(SL, "Closet Sliding Doors", "Width=1800, Height=2300, Sill Height=0, Frame Width=30, Casing Width=60, Leaf Thickness=36, #Panes=2, @Frame=White Lacquer, @Leaf=Birch, @Middle=Mirror, @Handle=Brushed Steel", "",
       "Two Leaf 1800: ; Three Leaf 2700: Width=2700, Panes=3; White 1800: Leaf=White Lacquer, Middle=White Lacquer", category="door", operation="sliding", hidden=FRAME + """
let k = p.Leaf_Thickness;
let n = max(min(p.Panes, 3), 2);
let c = (w - 2 * f) / (n * 1.0);
for i in 0..n {
    let m = if i % 2 == 0 { 26 } else { -26 };
    let x0 = -w / 2 + f + c * i - if i > 0 { 20 } else { 0 };
    let x1 = -w / 2 + f + c * (i + 1) + if i < n - 1 { 20 } else { 0 };
    o.push(ring(x0, 10, x1, h - f - 30, 22, m - k / 2, m + k / 2).material($Handle));
    o.push(bx(x0 + 22, m - k / 3, 32, x1 - 22, m + k / 3, h - f - 52).material(if i % 2 == 0 { $Leaf } else { $Middle }));
}
o.push(bx(-w / 2 + f, -50, h - f - 40, w / 2 - f, 50, h - f).material($Handle));
""", symbols=[*jambs(), *[box(f"-Width / 2 + Frame Width + {clear} * {i} / {n} - {20 if i else 0}", f"{'' if i % 2 == 0 else '-'}26 - Leaf Thickness / 2", f"-Width / 2 + Frame Width + {clear} * {i + 1} / {n} + {20 if i < n - 1 else 0}", f"{'' if i % 2 == 0 else '-'}26 + Leaf Thickness / 2", sub="Opening", visible=f"Panes = {n}") for n in (2, 3) for i in range(n)]])


def folded(n, y, sign, side=1, span=clear, w="Leaf Thickness"):
    """`n` leaves folded half back against the left jamb (or the right), a zigzag in plan."""
    c = f"({span} / {n})"
    base = "-Width / 2 + Frame Width" if side > 0 else "Width / 2 - Frame Width"
    s = "+" if side > 0 else "-"
    pts = [(base, y)]
    for i in range(1, n + 1):
        pts.append((f"{base} {s} {c} * {round(i * 0.42, 3)}", f"{y} {'+' if sign > 0 else '-'} {c} * {0.9075 if i % 2 else 0}"))
    return line(*pts, sub="Opening")


family(SL, "Bifold Closet Door", "Width=1200, Height=2100, Sill Height=0, Frame Width=30, Casing Width=60, Leaf Thickness=32, @Frame=White Lacquer, @Leaf=White Lacquer, @Handle=Brass", "",
       "1200 x 2100: ; 1500 x 2300: Width=1500, Height=2300; Oak 1200 x 2100: Leaf=Oak", category="door", operation="folding", hidden=FRAME + """
let k = p.Leaf_Thickness;
let c = (w - 2 * f) / 4.0;
let b = h - f - 20;
for i in 0..4 { o.push(mv(leaf(c - 4, b, k, [[45, 90, c - 49, b * 0.42, 14, false], [45, b * 0.42 + 70, c - 49, b - 70, 14, false]], $Leaf, "Clear Glass"), -w / 2 + f + c * i + 2, k / 2, 10)); }
for x in [-c * 1.0 + c * 0.86, c * 0.14] { o.push(lathe([[8, 0], [8, 18], [18, 26], [18, 34], [6, 40]]).rotate_x(-90).move(x, k / 2, 1000).material($Handle)); }
""", symbols=[*jambs(), folded(2, "0", 1, 1, f"{clear} / 2"), folded(2, "0", 1, -1, f"{clear} / 2")])

family(SL, "Folding Glass Wall", "Width=3600, Height=2300, Sill Height=0, Frame Width=60, Frame Depth=90, Leaf Thickness=60, #Leaves=4, @Frame=Cast Iron, @Glass=Clear Glass, @Handle=Brushed Steel", "",
       "Four Leaf 3600: ; Three Leaf 2700: Width=2700, Leaves=3; Six Leaf 5400: Width=5400, Leaves=6; Oak Four Leaf 3600: Frame=Oak", category="door", operation="folding", hidden=PANES + """
o.push(ring(-w / 2, 0, w / 2, h, f, y0, y1).material($Frame));
let n = max(min(p.Leaves, 8), 2);
let c = (w - 2 * f) / (n * 1.0);
let m = (y0 + y1) / 2;
for i in 0..n { o.push(sash(-w / 2 + f + c * i + 2, f + 4, -w / 2 + f + c * (i + 1) - 2, h - f - 4, 62, m - 30, m + 30, $Frame, $Glass)); }
for i in 1..n { for z in [250, h / 2, h - 250] { o.push(cyl(-w / 2 + f + c * i, m + if i % 2 == 0 { -34 } else { 34 }, 9, z - 45, z + 45).material($Handle)); } }
o.push(mv(mt(levers(0, 0, 60), $Handle), w / 2 - f - 32, m + 30, 1050));
""", symbols=[*jambs(Y0, Y1), line(("-Width / 2", Y1), ("Width / 2", Y1)), line(("-Width / 2", Y0), ("Width / 2", Y0)),
              *[{**folded(n, Y1, 1), "visible": f"Leaves = {n}"} for n in (2, 3, 4, 5, 6)]])

family(SL, "Automatic Sliding Entrance", "Width=3200, Height=2600, Sill Height=0, Frame Width=60, Frame Depth=120, Door Height=2250, @Frame=Brushed Steel, @Glass=Clear Glass", "",
       "3200 x 2600: ; 4000 x 2800: Width=4000, Height=2800; Dark 3200 x 2600: Frame=Black Steel", category="door", operation="double-sliding", hidden=PANES + """
let g = min(p.Door_Height, h - f - 60);
let c = (w - 2 * f) / 4.0;
o.push(jambs(w, h, f, y0, y1).material($Frame));
o.push(bx(-w / 2 + f, y0 - 60, g, w / 2 - f, y1, g + 160).material($Frame));
if h - f - g > 200 { o.push(bx(-w / 2 + f, y0 + 40, g + 160, w / 2 - f, y0 + 52, h - f).material($Glass)); }
for s in [-1, 1] {
    let q = [sash(c, 5, 2 * c, g, 50, y1 - 45, y1 - 5, $Frame, $Glass), sash(2, 5, c + 40, g, 50, y0 + 5, y0 + 45, $Frame, $Glass)];
    o.push(if s == 1 { q } else { mir(q) });
}
o.push(bx(-130, y0 - 85, g + 50, 130, y0 - 60, g + 110).material("Screen"));
""", symbols=[*jambs(Y0, Y1), *[box(a, f"{Y1} - 45", b, f"{Y1} - 5") for a, b in (("-Width / 2 + Frame Width", f"-{clear} / 4"), (f"{clear} / 4", "Width / 2 - Frame Width"))],
              *[box(a, f"{Y0} + 5", b, f"{Y0} + 45", sub="Opening") for a, b in ((f"-{clear} * 0.38", "-Width * 0.13"), ("Width * 0.13", f"{clear} * 0.38"))]])

# garages and industry: outside +y; tracks inside
TRACKED = "Width=2500, Height=2200, Sill Height=0, Frame Width=80"
INSIDE = [line(("-Width / 2", f"-{T} - 90"), ("-Width / 2", f"-{T} - 90 - Height"), ("Width / 2", f"-{T} - 90 - Height"), ("Width / 2", f"-{T} - 90"), style="Overhead Lines")]
family(GA, "Sectional Garage Door", TRACKED + ", #Sections=4, ?Windows=no, @Leaf=White Lacquer, @Frame=Galvanized Steel, @Glass=Frosted Glass, @Handle=Black Steel", "",
       "Single 2500: ; Double 5000: Width=5000; Oak Single 2500: Leaf=Oak; Grey with Windows 2500: Leaf=Cast Iron, Windows=yes", category="door", operation="sectional", hidden="""
let y = -t / 2;
let n = max(p.Sections, 2);
let v = h / (n * 1.0);
let m = max(floor(w / 600.0 + 0.5).to_int(), 1);
let u = w / (m * 1.0);
for i in 0..n {
    let glass = p.Windows && i == n - 1;
    let r = rect(-w / 2 - 25, v * i + 2, w / 2 + 25, v * (i + 1) - 2);
    if glass { for j in 0..m { r = r.hole(rect(-w / 2 + u * j + 70, v * i + 100, -w / 2 + u * (j + 1) - 70, v * (i + 1) - 100)); o.push(bx(-w / 2 + u * j + 70, y - 28, v * i + 100, -w / 2 + u * (j + 1) - 70, y - 20, v * (i + 1) - 100).material($Glass)); } }
    o.push(slab(r, y - 42, y).material($Leaf));
    if !glass { for j in 0..m { o.push(bx(-w / 2 + u * j + 60, y, v * i + 75, -w / 2 + u * (j + 1) - 60, y + 7, v * (i + 1) - 75).material($Leaf)); } }
}
for s in [-1, 1] { o.push(bx(min(s * (w / 2 + 25), s * (w / 2 + 85)), y - 60, 0, max(s * (w / 2 + 25), s * (w / 2 + 85)), y, h + 100).material($Frame)); o.push(rod([[s * (w / 2 + 50), y - 75, h - 100], [s * (w / 2 + 50), y - 110, h + 60], [s * (w / 2 + 50), y - 300, h + 120], [s * (w / 2 + 50), y - 200 - h, h + 120]], 14).material($Frame)); }
o.push(rod([[-w / 2, y - 90, h + 170], [w / 2, y - 90, h + 170]], 16).material($Frame));
o.push(bx(-90, y, v * 0.5 + 60, 90, y + 32, v * 0.5 + 85).material($Handle));
""", symbols=[box("-Width / 2 - 25", f"-{T} - 42", "Width / 2 + 25", f"-{T}", sub="Opening"), *INSIDE])

family(GA, "Roller Shutter", TRACKED.replace("2500", "3000").replace("2200", "3000") + ", @Curtain=Galvanized Steel, @Frame=Cast Iron", "",
       "3000 x 3000: ; 4000 x 4000: Width=4000, Height=4000; 1500 x 2200: Width=1500, Height=2200", category="door", operation="roller", hidden="""
let y = -t / 2;
let q = [];
let n = min(max(floor(h / 95.0).to_int(), 4), 60);
let v = h / (n * 1.0);
// the slats' ripple, one sheet
let s = [];
for i in 0..n { s.push([v * i, 0]); s.push([v * (i + 0.5), 14]); }
s.push([h, 0]);
s.push([h, -8]);
for i in 0..n { let j = n - 1 - i; s.push([v * (j + 0.5), 6]); s.push([v * j, -8]); }
o.push(extrude(polygon(s.map(|e| [e[1], e[0]])), w).rotate_x(90).rotate_z(90).move(-w / 2, y - 45, 0).material($Curtain));
for s in [-1, 1] { o.push(bx(min(s * (w / 2 - 25), s * (w / 2 + 60)), y - 80, 0, max(s * (w / 2 - 25), s * (w / 2 + 60)), y, h + 40).material($Frame)); }
o.push(rbox(-w / 2 - 80, 0, 0, w / 2 + 80, 380, 380, 20).move(0, y - 380, h).material($Frame));
o.push(bx(w / 2 + 70, y - 90, 1200, w / 2 + 180, y, 1420).material($Frame));
""", symbols=[box("-Width / 2 - 25", f"-{T} - 55", "Width / 2 + 25", f"-{T} - 30", sub="Opening"), box("-Width / 2 - 60", f"-{T} - 80", "-Width / 2", f"-{T}"), box("Width / 2", f"-{T} - 80", "Width / 2 + 60", f"-{T}"),
              box("-Width / 2 - 80", f"-{T} - 380", "Width / 2 + 80", f"-{T}", style="Overhead Lines")])

family(GA, "High-Speed Door", TRACKED.replace("2500", "3000").replace("2200", "3500") + ", @Curtain=Signal Red, @Window=Clear Glass, @Frame=Brushed Steel", "",
       "3000 x 3500: ; 4000 x 4000: Width=4000, Height=4000; Blue 3000 x 3500: Curtain=Ink Blue Lacquer", category="door", operation="roller", hidden="""
let y = -t / 2;
let a = h * 0.38;
o.push(bx(-w / 2, y - 60, 0, w / 2, y - 54, a).material($Curtain));
o.push(bx(-w / 2, y - 60, a, w / 2, y - 54, a + 700).material($Window));
o.push(bx(-w / 2, y - 60, a + 700, w / 2, y - 54, h).material($Curtain));
for z in [0, a - 20, a + 700, h * 0.85] { o.push(bx(-w / 2, y - 72, z, w / 2, y - 42, z + 45).material($Frame)); }
for s in [-1, 1] { o.push(bx(min(s * (w / 2 - 20), s * (w / 2 + 160)), y - 150, 0, max(s * (w / 2 - 20), s * (w / 2 + 160)), y, h).material($Frame)); o.push(bx(min(s * (w / 2 + 50), s * (w / 2 + 90)), y - 153, 600, max(s * (w / 2 + 50), s * (w / 2 + 90)), y - 150, 1600).material("Flame")); }
o.push(rbox(-w / 2 - 170, y - 420, h, w / 2 + 170, y, h + 420, 40).material($Frame));
""", symbols=[box("-Width / 2 - 160", f"-{T} - 150", "-Width / 2", f"-{T}"), box("Width / 2", f"-{T} - 150", "Width / 2 + 160", f"-{T}"), box("-Width / 2", f"-{T} - 60", "Width / 2", f"-{T} - 54", sub="Opening"),
              box("-Width / 2 - 170", f"-{T} - 420", "Width / 2 + 170", f"-{T}", style="Overhead Lines")])

pair(GA, "Side-Hinged Garage Doors", """
let s = 110.0;
let cells = [[s, 150.0, a - s, b * 0.62, 18, false]];
let u = (a - 2 * s - 30) / 2;
for i in 0..2 { cells.push([s + (u + 30) * i, b * 0.62 + s, s + (u + 30) * i + u, b - s, 8, true]); }
""", look="@Frame=White Lacquer, @Leaf=Sage Lacquer, @Handle=Black Steel, @Glass=Clear Glass", glass=True, base="Width=2500, Height=2200, Sill Height=0, Frame Width=70, Casing Width=0, Leaf Thickness=55",
     more="for s in [-1, 1] { for z in [320, h - 420] { o.push(slab(polygon([[0, -22], [620, -12], [650, 0], [620, 12], [0, 22]]), 0, 7).move(-w / 2 + f, t / 2, z).material($Handle)); if s == 1 { let q = o.pop(); o.push(mir(q)); } } }\n",
     ty="2500 x 2200: ; 3000 x 2400: Width=3000, Height=2400; Oak 2500 x 2200: Leaf=Oak, Frame=Oak")

# openings without a leaf
family(OP, "Cased Opening", "Width=1200, Height=2200, Sill Height=0, Frame Width=22, Casing Width=80, @Frame=White Lacquer", "", "1200 x 2200: ; 900 x 2100: Width=900, Height=2100; 2000 x 2300 Oak: Width=2000, Height=2300, Frame=Oak",
       category="door", operation="fixed", hidden=FRAME, symbols=[*jambs(), *[line((f"-Width / 2", y), ("Width / 2", y), style="Overhead Lines") for y in (T, f"-{T}")]])
family(OP, "Arched Opening", "Width=1200, Height=2400, Sill Height=0, Frame Width=20, Casing Width=90, ?Trim=yes, @Frame=White Lacquer", "", "1200 x 2400: ; 1800 x 2600: Width=1800, Height=2600; Plain 1200 x 2400: Trim=no",
       category="door", operation="fixed", forms=[*arched(), (ARCH + """
let c = p.Casing_Width;
if p.Trim { for y in [t / 2, -t / 2 - 18] { let q = [[-w / 2 - c, 0], [-w / 2, 0]];
    for i in 0..=16 { q.push([-w / 2 * cosd(i * 11.25), h - w / 2 + w / 2 * sind(i * 11.25)]); }
    q += [[w / 2, 0], [w / 2 + c, 0]];
    for i in 0..=16 { q.push([(w / 2 + c) * cosd(i * 11.25), h - w / 2 + (w / 2 + c) * sind(i * 11.25)]); }
    o.push(slab(polygon(q), y, y + 18).material($Frame)); } }
else { o.push(bx(-w / 2 + 1, -t / 2, 0, -w / 2 + 3, t / 2, h - w / 2).material($Frame)); }
""", {"visibility": {"plan": False}})], symbols=[line((f"-Width / 2", y), ("Width / 2", y), style="Overhead Lines") for y in (T, f"-{T}")])
family(OP, "Serving Hatch", "Width=1500, Height=1000, Sill Height=1050, Frame Width=30, Shelf=300, ?Shutters=yes, @Frame=White Lacquer, @Shelf=Oak", "", "1500 x 1000: ; 2400 x 1100: Width=2400, Height=1100; Open 1500 x 1000: Shutters=no",
       category="window", operation="fixed", hidden="""
let f = p.Frame_Width;
o.push(ring(-w / 2, 0, w / 2, h, f, -t / 2, t / 2).material($Frame));
o.push(rbox(-w / 2 - 60, -t / 2 - p.Shelf, f, w / 2 + 60, t / 2 + 60, f + 38, 10).material($Shelf));
if p.Shutters { let c = (w - 2 * f) / 4; for s in [-1, 1] { for i in 0..2 { o.push(bx(-c / 2 + 2, -14, f + 42, c / 2 - 2, 14, h - f - 4).rotate_z(s * (if i == 0 { 80 } else { -80 })).move(s * (w / 2 - f - 25 - i * 45), t / 2 + c / 2 - 30, 0).material($Frame)); } } }
""", symbols=[*jambs(), box("-Width / 2 - 60", f"-{T} - Shelf", "Width / 2 + 60", f"{T} + 60")])

# Windows. The frame stands Setback inside the wall's outer face
WIN = "Width=1200, Height=1400, Sill Height=900, Frame Width=55, Frame Depth=80, Setback=70"
WLOOK = "@Frame=White Lacquer, @Glass=Clear Glass, @Sill=Pale Stone"
WY1 = f"{T} - min(Setback, Wall Thickness / 3)"
WY0 = f"{WY1} - min(Frame Depth, Wall Thickness)"
WBASE = """
let f = p.Frame_Width;
let y1 = t / 2 - min(p.Setback, t / 3);
let y0 = y1 - min(p.Frame_Depth, t);
let m = (y0 + y1) / 2;
o.push(sills(w, t, y0, y1, $Sill, $Frame));
"""
WRING = "o.push(ring(-w / 2, 0, w / 2, h, f, y0, y1).material($Frame));\n"
FACES = [box("-Width / 2", WY0, "Width / 2", WY1), line(("-Width / 2 - 30", f"-{T} - 45"), ("Width / 2 + 30", f"-{T} - 45"), ("Width / 2 + 30", f"-{T}")), line(("-Width / 2 - 30", f"-{T} - 45"), ("-Width / 2 - 30", f"-{T}")),
         line(("-Width / 2", f"{T} + 40"), ("Width / 2", f"{T} + 40")), *[line((f"{s}Width / 2", f"{T}"), (f"{s}Width / 2", f"{T} + 40")) for s in ("", "-")],
         line(("-Width / 2 + Frame Width", f"{WY0} + min(Frame Depth, Wall Thickness) / 2 + 10"), ("Width / 2 - Frame Width", f"{WY0} + min(Frame Depth, Wall Thickness) / 2 + 10")),
         line(("-Width / 2 + Frame Width", f"{WY0} + min(Frame Depth, Wall Thickness) / 2 - 10"), ("Width / 2 - Frame Width", f"{WY0} + min(Frame Depth, Wall Thickness) / 2 - 10"))]
WJ = [line((x, WY0), (x, WY1)) for x in ("-Width / 2 + Frame Width", "Width / 2 - Frame Width")]


def window(folder, name, code, ty, ps="", op="fixed", base=WIN, look=WLOOK, symbols=(), ringed=True, forms=()):
    code = WBASE + (WRING if ringed else "") + code
    family(folder, name, ", ".join(x for x in (base, ps, look) if x), "" if forms else "", ty, category="window", operation=op,
           forms=[*forms, (code, {"visibility": {"plan": False}})], symbols=[*FACES, *WJ, *symbols])



def mull(n, count):
    return [box(f"-Width / 2 + Frame Width + {clear} * {i} / {n} - 40", f"{WY0} + 12", f"-Width / 2 + Frame Width + {clear} * {i} / {n} + 40", f"{WY1} - 4", visible=f"{count} = {n}") for i in range(1, n)]


HANDLE = "o.push(mt([bx(hx - 13, m - 40, h / 2 - 40, hx + 13, m - 28, h / 2 + 40), bx(hx - 9, m - 62, h / 2 - 110, hx + 9, m - 48, h / 2 + 10), bx(hx - 7, m - 50, h / 2 - 7, hx + 7, m - 38, h / 2 + 7)], $Handle));\n"
window(W1, "Side-Hung Window", """
let n = max(min(p.Sashes, 4), 1);
let c = (w - 2 * f - 6) / (n * 1.0);
for i in 0..n {
    let x0 = -w / 2 + f + 3 + c * i + if i > 0 { 2 } else { 0 };
    let x1 = -w / 2 + f + 3 + c * (i + 1) - if i < n - 1 { 2 } else { 0 };
    o.push(sash(x0, f + 3, x1, h - f - 3, 58, m - 28, m + 34, $Frame, $Glass));
    let hx = if i % 2 == 0 { x1 - 29 } else { x0 + 29 };
""" + HANDLE + "}\n", "Two Sash 1200 x 1400: ; One Sash 700 x 1200: Width=700, Height=1200, Sashes=1, Sill Height=1100; Three Sash 1800 x 1400: Width=1800, Sashes=3; Oak Two Sash 1200 x 1400: Frame=Oak", "#Sashes=2", "swing",
       look=WLOOK + ", @Handle=Brushed Steel", symbols=[*mull(2, "Sashes"), *mull(3, "Sashes"), *mull(4, "Sashes")])

window(W1, "Tilt-and-Turn Window", """
o.push(sash(-w / 2 + f + 3, f + 3, w / 2 - f - 3, h - f - 3, 72, m - 32, m + 38, $Frame, $Glass));
let hx = w / 2 - f - 39;
""" + HANDLE, "900 x 1400: ; 1100 x 1600: Width=1100, Height=1600; Black 900 x 1400: Frame=Black Steel", op="swing", base=WIN.replace("Width=1200", "Width=900", 1), look=WLOOK + ", @Handle=Brushed Steel")

window(W1, "Top-Hung Window", """
let a = p.Open_Angle;
let q = sash(-w / 2 + f + 3, -(h - 2 * f - 6), w / 2 - f - 3, 0, 52, -26, 26, $Frame, $Glass);
o.push(mv(rx(q, p.Open_Angle), 0, m + 8, h - f - 3));
""", "1000 x 600: ; Closed 1000 x 600: Open Angle=0; 1500 x 700: Width=1500, Height=700", "#Open Angle=20", "swing", base=WIN.replace("Width=1200, Height=1400, Sill Height=900", "Width=1000, Height=600, Sill Height=1500"),
       symbols=[box("-Width / 2 + Frame Width", f"{T}", "Width / 2 - Frame Width", f"{WY1} + (Height - 2 * Frame Width) * sin(Open Angle)", style="Overhead Lines", visible="Open Angle > 5")])

window(W1, "Vertical Sliding Sash", """
let c = h / 2;
let y = [m + 18, m - 18];
for i in 0..2 {
    let z0 = if i == 0 { c - 22 } else { f };
    let z1 = if i == 0 { h - f } else { c + 22 };
    let x = w / 2 - f;
    o.push(sash(-x, z0, x, z1, 48, y[i] - 17, y[i] + 17, $Frame, $Glass));
    let n = max(p.Bars, 0);
    for j in 1..=n { let e = -x + 48 + (2 * x - 96) * j / (n + 1); o.push(bx(e - 9, y[i] - 15, z0 + 45, e + 9, y[i] + 15, z1 - 45).material($Frame)); }
    if n > 0 { o.push(bx(-x + 45, y[i] - 15, (z0 + z1) / 2 - 9, x - 45, y[i] + 15, (z0 + z1) / 2 + 9).material($Frame)); }
}
for x in [-w / 4, w / 4] { o.push(bx(x - 35, y[1] - 35, f + 12, x + 35, y[1] - 17, f + 26).material($Handle)); }
""", "900 x 1500: ; Two over Two 900 x 1500: Bars=1; Six over Six 1000 x 1700: Width=1000, Height=1700, Bars=2; Sage 900 x 1500: Frame=Sage Lacquer, Bars=1", "#Bars=0", "sliding", base=WIN.replace("Width=1200, Height=1400", "Width=900, Height=1500"), look=WLOOK + ", @Handle=Brass")

window(W1, "Horizontal Sliding Window", """
let n = max(min(p.Panes, 4), 2);
let c = (w - 2 * f) / (n * 1.0);
for i in 0..n { let y = if i % 2 == 0 { m + 17 } else { m - 17 }; o.push(sash(-w / 2 + f + c * i - if i > 0 { 20 } else { 0 }, f, -w / 2 + f + c * (i + 1) + if i < n - 1 { 20 } else { 0 }, h - f, 45, y - 16, y + 16, $Frame, $Glass)); }
""", "Two Pane 1500 x 1200: ; Three Pane 2400 x 1200: Width=2400, Panes=3; Black Two Pane 1500 x 1200: Frame=Black Steel", "#Panes=2", "sliding", base=WIN.replace("Width=1200, Height=1400", "Width=1500, Height=1200"), symbols=[*mull(2, "Panes"), *mull(3, "Panes")])

window(W1, "Pivot Window", """
let b = h - 2 * f - 6;
let q = sash(-w / 2 + f + 3, -b / 2, w / 2 - f - 3, b / 2, 60, -30, 30, $Frame, $Glass);
o.push(mv(rx(q, -p.Open_Angle), 0, m, h / 2));
""", "1200 x 1400: ; Closed 1200 x 1400: Open Angle=0", "#Open Angle=25", "swing")

window(W2, "Picture Window", "for y in [m - 12, m + 8] { o.push(bx(-w / 2 + f, y, f, w / 2 - f, y + 5, h - f).material($Glass)); }\no.push(ring(-w / 2 + f, f, w / 2 - f, h - f, 14, m - 24, m + 24).material($Frame));\n",
       "2000 x 1600: ; 3000 x 2000: Width=3000, Height=2000, Sill Height=400; Slot 400 x 2000: Width=400, Height=2000, Sill Height=300; Oak 2000 x 1600: Frame=Oak", base=WIN.replace("Width=1200, Height=1400, Sill Height=900", "Width=2000, Height=1600, Sill Height=700"))

window(W2, "Georgian Grid Window", """
for y in [m - 12, m + 8] { o.push(bx(-w / 2 + f, y, f, w / 2 - f, y + 5, h - f).material($Glass)); }
let nx = max(p.Columns, 1);
let nz = max(p.Rows, 1);
for i in 1..nx { let x = -w / 2 + f + (w - 2 * f) * i / nx; o.push(bx(x - 11, m - 22, f, x + 11, m + 22, h - f).material($Frame)); }
for j in 1..nz { let z = f + (h - 2 * f) * j / nz; o.push(bx(-w / 2 + f, m - 21, z - 11, w / 2 - f, m + 21, z + 11).material($Frame)); }
""", "Three by Four: ; Two by Three: Width=800, Height=1200, Columns=2, Rows=3; Loft Steel 2400 x 2200: Width=2400, Height=2200, Columns=5, Rows=4, Sill Height=400, Frame=Black Steel", "#Columns=3, #Rows=4")

window(W2, "Ribbon Window", """
let n = max(floor(w / max(p.Module, 300) + 0.5).to_int(), 1);
for i in 0..n { let c = (w - 2 * f) / (n * 1.0); for y in [m - 12, m + 8] { o.push(bx(-w / 2 + f + c * i, y, f, -w / 2 + f + c * (i + 1), y + 5, h - f).material($Glass)); } if i > 0 { o.push(bx(-w / 2 + f + c * i - 25, y0, f, -w / 2 + f + c * i + 25, y1, h - f).material($Frame)); } }
""", "6000 x 1200: ; 3600 x 600 Clerestory: Width=3600, Height=600, Sill Height=2200; 9000 x 1500: Width=9000, Height=1500", "Module=1200", base=WIN.replace("Width=1200, Height=1400", "Width=6000, Height=1200"), look=WLOOK.replace("White Lacquer", "Cast Iron", 1))

window(W2, "Shopfront Window", """
let k = p.Stall_Height;
o.push(bx(-w / 2 + f, m - 25, f, w / 2 - f, m + 40, k).material($Panel));
let n = max(floor(w / 1300.0 + 0.5).to_int(), 1);
let c = (w - 2 * f) / (n * 1.0);
for i in 0..n { o.push(bx(-w / 2 + f + c * i + 60, m + 40, f + 70, -w / 2 + f + c * (i + 1) - 60, m + 52, k - 70).material($Panel)); }
let u = h - p.Fascia;
for i in 1..n { o.push(bx(-w / 2 + f + c * i - 25, y0, k, -w / 2 + f + c * i + 25, y1, u).material($Frame)); }
o.push(bx(-w / 2 + f, y0, k, w / 2 - f, y1 + 30, k + 45).material($Frame));
for y in [m - 12, m + 8] { o.push(bx(-w / 2 + f, y, k + 45, w / 2 - f, y + 5, u).material($Glass)); }
o.push(bx(-w / 2 + f, m - 30, u, w / 2 - f, y1 + 40, h - f).material($Panel));
o.push(bx(-w / 2, m, h - f, w / 2, y1 + 130, h).material($Panel));
""", "3600 x 2900: ; 2400 x 2700: Width=2400, Height=2700; Red 3600 x 2900: Panel=Signal Red, Frame=Signal Red", "Stall Height=500, Fascia=450", base="Width=3600, Height=2900, Sill Height=0, Frame Width=60, Frame Depth=90, Setback=20", look="@Frame=Ink Blue Lacquer, @Glass=Clear Glass, @Sill=Dark Stone, @Panel=Ink Blue Lacquer")

ROUND = [("o.push(slab(ngon(w / 2, 40), -t / 2 - 50, t / 2 + 50).move(0, 0, w / 2));", {"void": True, "cuts": "host"})]
family(W2, "Round Window", "Width=900, Height=900, Sill Height=750, Frame Width=55, Frame Depth=80, Setback=70, ?Cross=no, @Frame=White Lacquer, @Glass=Clear Glass", "", "900: ; 600: Width=600, Height=600, Sill Height=900; 1200 with Cross: Width=1200, Height=1200, Cross=yes, Sill Height=600",
       category="window", operation="fixed", forms=[*ROUND, ("""
let f = p.Frame_Width;
let y1 = t / 2 - min(p.Setback, t / 3);
let y0 = y1 - min(p.Frame_Depth, t);
let m = (y0 + y1) / 2;
let r = w / 2.0;
let at = |s| s.move(0, 0, r);
o.push(at.call(slab(ngon(r, 40).hole(ngon(r - f, 40)), y0, y1)).material($Frame));
for y in [m - 12, m + 8] { o.push(at.call(slab(ngon(r - f, 40), y, y + 5)).material($Glass)); }
if p.Cross { o.push(bx(-13, m - 22, f, 13, m + 22, w - f).material($Frame)); o.push(bx(-r + f, m - 21, r - 13, r - f, m + 21, r + 13).material($Frame)); }
o.push(at.call(slab(ngon(r + 60, 40).hole(ngon(r - 2, 40)), t / 2, t / 2 + 20)).material($Frame));
""", {"visibility": {"plan": False}})], symbols=[FACES[0], *FACES[-2:], *WJ])

window(W2, "Arched Window", """
let r = w / 2.0;
let q = [[-r, 0], [r, 0]];
for i in 0..=16 { q.push([r * cosd(i * 11.25), h - r + r * sind(i * 11.25)]); }
let e = [[-r + f, f], [r - f, f]];
for i in 0..=16 { e.push([(r - f) * cosd(i * 11.25), h - r + (r - f) * sind(i * 11.25)]); }
o.push(slab(polygon(q).hole(polygon(e)), y0, y1).material($Frame));
for y in [m - 12, m + 8] { o.push(slab(polygon(e), y, y + 5).material($Glass)); }
o.push(bx(-12, m - 22, f, 12, m + 22, h - r).material($Frame));
o.push(bx(-r + f, m - 23, h - r - 14, r - f, m + 23, h - r + 14).material($Frame));
for a in [45, 90, 135] { o.push(bx(60, -20, -11, r - f, 20, 11).rotate_y(-a).move(0, m, h - r).material($Frame)); }
o.push(slab(ngon(70, 20), m - 20, m + 20).move(0, 0, h - r).material($Frame));
let n = floor((h - r) / 380).to_int();
for j in 1..n { o.push(bx(-r + f, m - 21, f + (h - r - f) * j / n - 11, r - f, m + 21, f + (h - r - f) * j / n + 11).material($Frame)); }
""", "1000 x 1800: ; 1400 x 2200: Width=1400, Height=2200, Sill Height=600; Black 1000 x 1800: Frame=Black Steel", base=WIN.replace("Width=1200, Height=1400", "Width=1000, Height=1800"), ringed=False, forms=arched())

family(W2, "Bay Window", "Width=2400, Height=1600, Sill Height=600, Projection=600, Frame Width=60, @Frame=White Lacquer, @Glass=Clear Glass, @Roof=Cast Iron, @Base=White Lacquer", "", "2400 x 1600: ; 3000 x 1800: Width=3000, Height=1800, Projection=750; Sage 2400 x 1600: Base=Sage Lacquer",
       category="window", operation="fixed", hidden="""
let f = p.Frame_Width;
let e = p.Projection;
let y = t / 2;
let a = w / 2;
let b = a - e * 0.75;
let base = |g, k| [[-a - g, y + k], [a + g, y + k], [b + g, y + e + g], [-b - g, y + e + g]];
let flat = |g, z0, z1| extrude(polygon(base.call(g, 0)), z0, z1);
o.push(flat.call(20, -40, 30).material($Base));
o.push(flat.call(0, -330, -40).material($Base));
o.push(flat.call(45, h, h + 45).material($Base));
let up = |q, z| q.map(|v| [v[0], v[1], z]);
o.push(stack([up.call(base.call(30, 0), h + 45), up.call([[-a * 0.9, y], [a * 0.9, y], [b * 0.8, y + 70], [-b * 0.8, y + 70]], h + 330)]).material($Roof));
o.push(bx(-a, -t / 2, -25, a, t / 2, 0).material($Frame));
// three lights: a side, the front, a side
for q in [[[-a, y], [-b, y + e]], [[-b, y + e], [b, y + e]], [[b, y + e], [a, y]]] {
    let v = [q[1][0] - q[0][0], q[1][1] - q[0][1]];
    let l = sqrt(v[0] * v[0] + v[1] * v[1]);
    let g = atan(v[1] / v[0]) * 180 / PI();
    let n = if l > 1100 { 2 } else { 1 };
    for i in 0..n { o.push(mv(rz(sash(l * i / n + 2, 30, l * (i + 1) / n - 2, h, f, -70, -10, $Frame, $Glass), g), q[0][0], q[0][1], 0)); }
}
""", symbols=[line(("-Width / 2", T), ("-Width / 2 + Projection * 0.75", f"{T} + Projection"), ("Width / 2 - Projection * 0.75", f"{T} + Projection"), ("Width / 2", T)),
              line(("-Width / 2 + 85", T), ("-Width / 2 + Projection * 0.75 + 35", f"{T} + Projection - 70"), ("Width / 2 - Projection * 0.75 - 35", f"{T} + Projection - 70"), ("Width / 2 - 85", T)),
              line(("-Width / 2", f"-{T}"), ("Width / 2", f"-{T}"))])

window(W2, "Glass Block Panel", """
let e = p.Block;
let nx = max(floor((w - 2 * f) / (e + 10)).to_int(), 1);
let nz = max(floor((h - 2 * f) / (e + 10)).to_int(), 1);
let u = (w - 2 * f) / (nx * 1.0);
let v = (h - 2 * f) / (nz * 1.0);
o.push(bx(-w / 2 + f, m - 30, f, w / 2 - f, m + 30, h - f).material("White Lacquer"));
for i in 0..nx { for j in 0..nz { let x = -w / 2 + f + u * i; let z = f + v * j; o.push(bx(x + 5, m - 40, z + 5, x + u - 5, m + 40, z + v - 5).material($Glass)); } }
""", "1000 x 1600: ; 600 x 2000: Width=600, Height=2000, Sill Height=100", "Block=190", base=WIN.replace("Width=1200, Height=1400", "Width=1000, Height=1600").replace("Frame Width=55", "Frame Width=20"), look=WLOOK.replace("Clear Glass", "Frosted Glass"))

# louvres and shutters
SLATS = """
let n = max(floor((h - 2 * f) / max(p.Pitch, 25)).to_int(), 1);
let v = (h - 2 * f) / (n * 1.0);
"""
window(W3, "Ventilation Louvre", SLATS + "for i in 0..n { o.push(bx(-w / 2 + f, -38, -3, w / 2 - f, 38, 3).rotate_x(-40).move(0, m, f + v * (i + 0.5)).material($Frame)); }\n",
       "800 x 600: ; 1200 x 1200: Width=1200, Height=1200; 400 x 300: Width=400, Height=300, Sill Height=2100", "Pitch=60", base=WIN.replace("Width=1200, Height=1400, Sill Height=900", "Width=800, Height=600, Sill Height=1800").replace("Frame Width=55", "Frame Width=35"), look="@Frame=Galvanized Steel, @Glass=Clear Glass, @Sill=Galvanized Steel")
window(W3, "Glass Louvre Window", SLATS + """
for i in 0..n { o.push(bx(-w / 2 + f, -v * 0.56, -3, w / 2 - f, v * 0.56, 3).rotate_x(-90 + p.Open_Angle).move(0, m, f + v * (i + 0.5)).material($Glass)); }
for x in [-w / 2 + f, w / 2 - f - 14] { o.push(bx(x, m - 25, f, x + 14, m + 25, h - f).material($Handle)); }
o.push(rod([[w / 2 - f - 7, m - 25, h * 0.35], [w / 2 - f - 7, m - 80, h * 0.42]], 7).material($Handle));
""", "700 x 1200: ; 1000 x 600: Width=1000, Height=600, Sill Height=1500; Closed 700 x 1200: Open Angle=8", "Pitch=140, #Open Angle=45", base=WIN.replace("Width=1200, Height=1400", "Width=700, Height=1200"), look=WLOOK + ", @Handle=Brushed Steel")
family(W3, "Gable Louvre", "Width=900, Height=900, Sill Height=2600, Frame Width=60, Pitch=80, @Frame=White Lacquer", "", "Round 900: ; Round 600: Width=600, Height=600", category="window", operation="fixed", forms=[*ROUND, ("""
let r = w / 2.0;
let f = p.Frame_Width;
o.push(slab(ngon(r + 20, 40).hole(ngon(r - f, 40)), t / 2 - 60, t / 2 + 25).move(0, 0, r).material($Frame));
let n = floor((w - 2 * f) / max(p.Pitch, 30)).to_int();
let v = (w - 2 * f) / (n * 1.0);
for i in 0..n { let z = -r + f + v * (i + 0.5); let a = sqrt(max((r - f / 2) * (r - f / 2) - z * z, 100)); o.push(bx(-a, -34, -5, a, 34, 5).rotate_x(-38).move(0, t / 2 - 22, r + z).material($Frame)); }
""", {"visibility": {"plan": False}})], symbols=[box("-Width / 2 - 20", f"{T} - 60", "Width / 2 + 20", f"{T} + 25"), line(("-Width / 2", f"-{T}"), ("Width / 2", f"-{T}"))])
window(W3, "Shuttered Window", """
o.push(sash(-w / 2 + f + 3, f + 3, -1, h - f - 3, 55, m - 28, m + 34, $Frame, $Glass));
o.push(sash(1, f + 3, w / 2 - f - 3, h - f - 3, 55, m - 28, m + 34, $Frame, $Glass));
// louvred shutters folded back on the wall
let a = w / 2.0;
let q = [ring(0, 0, a, h, 65, 0, 34)];
q.push(slab(rect(60, h * 0.5 - 32, a - 60, h * 0.5 + 32), 0, 34));
for e in [[65, h * 0.5 - 32], [h * 0.5 + 32, h - 65]] { let n = floor((e[1] - e[0]) / 50).to_int(); for i in 0..n { q.push(bx(60, -17, -4, a - 60, 17, 4).rotate_x(-35).move(0, 17, e[0] + (i + 0.5) * (e[1] - e[0]) / n)); } }
let q = mt(mv(q, w / 2 + 12, t / 2 + 12, 0), $Shutters);
o.push(q);
o.push(mir(q));
""", "1000 x 1400: ; 1200 x 1600 Ink: Width=1200, Height=1600, Shutters=Ink Blue Lacquer; 800 x 1200 Clay: Width=800, Height=1200, Shutters=Clay Lacquer", op="double-swing", base=WIN.replace("Width=1200", "Width=1000", 1), look=WLOOK + ", @Shutters=Sage Lacquer",
       symbols=[*[box(a, f"{T} + 12", b, f"{T} + 46") for a, b in (("Width / 2 + 12", "Width + 12"), ("-Width - 12", "-Width / 2 - 12"))], box("-40", f"{WY0} + 12", "40", f"{WY1} - 4")])
window(W3, "Roller Shutter Window", """
o.push(sash(-w / 2 + f + 3, f + 3, w / 2 - f - 3, h - f - 3, 60, m - 28, m + 34, $Frame, $Glass));
let k = h * min(max(p.Closed, 0), 100) / 100.0;
o.push(rbox(-w / 2, y1, h - 170, w / 2, t / 2 + 25, h, 12).material($Shutter));
for x in [-w / 2, w / 2 - 40] { o.push(bx(x, y1, 0, x + 40, y1 + 30, h - 170).material($Shutter)); }
let n = floor(max(k - 170, 0) / 45).to_int();
for i in 0..n { o.push(bx(-w / 2 + 38, y1 + 8, h - 170 - 45 * (i + 1) + 2, w / 2 - 38, y1 + 20, h - 170 - 45 * i).material($Shutter)); }
""", "1200 x 1400 Half Down: ; 1200 x 1400 Open: Closed=0; 1200 x 1400 Down: Closed=100", "#Closed=50", op="swing", look=WLOOK + ", @Shutter=Cast Iron")
