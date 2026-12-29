"""Kitchens, appliances and bathrooms: backs on the x axis, fronts toward -y."""
import math

from kit import arc, family, high, line

K, A, B = "Kitchen", "Appliances", "Bathroom"
BATHS, SHOWERS = B + "/Baths", B + "/Showers"
UNIT = "Worktop=40, Plinth=100"
LOOK = "@Carcass=White Lacquer, @Fronts=Sage Lacquer, @Worktop=Pale Stone, @Handles=Brass"
BASE = """
let k = p.Plinth;
let top = h - p.Worktop;
let y = -d + 40;
o.push(bx(-w / 2 + 3, y + 50, 0, w / 2 - 3, -30, k).material($Carcass));
o.push(bx(-w / 2, y, k, w / 2, 0, top).material($Carcass));
"""
TOP = "o.push(bx(-w / 2, -d, top, w / 2, 0, h).material($Worktop));\n"
family(K, "Base Unit with Doors", f"Width=800, Depth=640, Height=900, {UNIT}, #Doors=2, {LOOK}", BASE + TOP + """
let n = max(p.Doors, 1);
let e = w * 1.0 / n;
for i in 0..n { let x = -w / 2 + e * i; o.push(front(x, k, x + e, top, y).material($Fronts)); o.push(mt(pull(if i % 2 == 0 && n > 1 || n == 1 { x + e - 40 } else { x + 40 }, top - 110, 140, true, y - 19), $Handles)); }
""", "Two Door 800: ; One Door 400: Width=400, Doors=1; One Door 600: Width=600, Doors=1; Two Door 1000: Width=1000")

family(K, "Drawer Unit", f"Width=800, Depth=640, Height=900, {UNIT}, #Drawers=3, {LOOK}", BASE + TOP + """
let n = max(p.Drawers, 1);
let z = top;
let first = if n > 2 { 150.0 } else { (top - k) * 1.0 / n };
for i in 0..n { let e = if i == 0 { first } else { (top - k - first) / (n - 1) }; o.push(front(-w / 2, z - e, w / 2, z, y).material($Fronts)); o.push(mt(pull(0, z - min(e / 2, 75), min(w - 120, 400), false, y - 19), $Handles)); z -= e; }
""", "Three Drawer 800: ; Three Drawer 600: Width=600; Four Drawer 400: Width=400, Drawers=4; Two Drawer 1000: Width=1000, Drawers=2")

family(K, "Sink Unit", f"Width=1000, Depth=640, Height=900, {UNIT}, Bowl Width=500, Bowl Depth=400, {LOOK}, @Bowl=Brushed Steel", BASE + """
let a = min(p.Bowl_Width, w - 160);
let b = min(p.Bowl_Depth, d - 200);
let m = -d / 2 - 25;
// the worktop round an undermounted bowl
o.push(bx(-w / 2, -d, top, -a / 2, 0, h).material($Worktop));
o.push(bx(a / 2, -d, top, w / 2, 0, h).material($Worktop));
o.push(bx(-a / 2, -d, top, a / 2, m - b / 2, h).material($Worktop));
o.push(bx(-a / 2, m + b / 2, top, a / 2, 0, h).material($Worktop));
o.push(tub(-a / 2 - 8, m - b / 2 - 8, h - 235, a / 2 + 8, m + b / 2 + 8, h - 38, 50, 10, 12, 190).material($Bowl));
o.push(cyl(0, m, 40, h - 228, h - 224).material($Handles));
o.push(mt(tap(0, m + b / 2 + 55, h, 330, 200), $Handles));
for s in [-1, 1] { o.push(front(min(0, s * w / 2), k, max(0, s * w / 2), top, y).material($Fronts)); o.push(mt(pull(s * 40, top - 110, 140, true, y - 19), $Handles)); }
""", "1000: ; 800: Width=800; 1200 Large Bowl: Width=1200, Bowl Width=800")

family(K, "Corner Base Unit", f"Width=900, Depth=640, Height=900, {UNIT}, {LOOK}", """
// an L in a room's corner: its corner at the back right, one run along x, one toward -y
let k = p.Plinth;
let top = h - p.Worktop;
let f = d - 40;
let x1 = w / 2;
o.push(bx(-x1, -f + 50, 0, x1, -30, k).material($Carcass));
o.push(bx(x1 - f + 50, -w, 0, x1 - 30, -f + 50, k).material($Carcass));
o.push(bx(-x1, -f, k, x1, 0, top).material($Carcass));
o.push(bx(x1 - f, -w, k, x1, -f, top).material($Carcass));
o.push(bx(-x1, -d, top, x1, 0, h).material($Worktop));
o.push(bx(x1 - d, -w, top, x1, -d, h).material($Worktop));
o.push(front(-x1, k, x1 - f - 19, top, -f).material($Fronts));
o.push(front(f + 19, k, w, top, 0).rotate_z(-90).move(x1 - f, 0, 0).material($Fronts));
o.push(mt(pull(-x1 + 40, top - 110, 140, true, -f - 19), $Handles));
""", "900: ; 1000: Width=1000")

family(K, "Wall Unit", "Width=800, Depth=350, Height=720, Bottom Height=1450, #Doors=2, ?Open=no, @Carcass=Oak, @Fronts=Sage Lacquer, @Handles=Brass", "", "Two Door 800: ; One Door 400: Width=400, Doors=1; Open 600: Width=600, Open=yes; Tall Two Door 800: Height=950", hidden="""
let b = p.Bottom_Height;
let y = -d + 20;
let n = max(p.Doors, 1);
if p.Open {
    for x in [-w / 2, w / 2 - 18] { o.push(bx(x, y, b, x + 18, 0, b + h).material($Carcass)); }
    for z in [b, b + h / 2 - 9, b + h - 18] { o.push(bx(-w / 2 + 18, y, z, w / 2 - 18, 0, z + 18).material($Carcass)); }
    o.push(bx(-w / 2 + 18, -10, b + 18, w / 2 - 18, 0, b + h - 18).material($Carcass));
} else {
    o.push(bx(-w / 2, y, b, w / 2, 0, b + h).material($Carcass));
    let e = w * 1.0 / n;
    for i in 0..n { let x = -w / 2 + e * i; o.push(front(x, b, x + e, b + h, y).material($Fronts)); o.push(mt(pull(if i % 2 == 0 && n > 1 || n == 1 { x + e - 40 } else { x + 40 }, b + 100, 120, true, y - 19), $Handles)); }
}
""", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0)])

family(K, "Tall Larder", "Width=600, Depth=620, Height=2200, Plinth=100, Split=1250, @Carcass=White Lacquer, @Fronts=Sage Lacquer, @Handles=Brass", """
let k = p.Plinth;
let y = -d + 20;
o.push(bx(-w / 2 + 3, y + 50, 0, w / 2 - 3, -30, k).material($Carcass));
o.push(bx(-w / 2, y, k, w / 2, 0, h).material($Carcass));
o.push(front(-w / 2, k, w / 2, p.Split, y).material($Fronts));
o.push(front(-w / 2, p.Split, w / 2, h, y).material($Fronts));
o.push(mt(pull(w / 2 - 45, p.Split - 220, 320, true, y - 19), $Handles));
o.push(mt(pull(w / 2 - 45, p.Split + 220, 320, true, y - 19), $Handles));
""", "600: ; 400: Width=400; 600 Oak: Fronts=Oak, Carcass=Oak, Handles=Black Steel")

family(K, "Kitchen Island", f"Width=2200, Depth=1000, Height=900, Overhang=300, {UNIT}, #Stools=3, {LOOK}, @Stool=Oak", """
// cupboards toward -y, and a breakfast bar to sit at behind
let k = p.Plinth;
let top = h - p.Worktop;
let y = -d + 40;
let b = -p.Overhang;
o.push(bx(-w / 2 + 40, y + 50, 0, w / 2 - 40, b - 40, k).material($Carcass));
o.push(bx(-w / 2 + 20, y, k, w / 2 - 20, b, top).material($Carcass));
o.push(rbox(-w / 2, -d, top, w / 2, 0, h, 12).material($Worktop));
let n = max(floor(w / 600.0).to_int(), 1);
let e = (w - 40.0) / n;
for i in 0..n { let x = -w / 2 + 20 + e * i; for q in [[k, k + (top - k) * 0.42], [k + (top - k) * 0.42, k + (top - k) * 0.8], [k + (top - k) * 0.8, top]] { o.push(front(x, q[0], x + e, q[1], y).material($Fronts)); o.push(mt(pull(x + e / 2, q[1] - 45, e * 0.45, false, y - 19), $Handles)); } }
let n = max(p.Stools, 0);
for i in 0..n { let x = (i - (n - 1) / 2.0) * w / max(n, 1); let c = 30;
    o.push(cyl(x, c, 175, 625, 660).material($Stool));
    for a in [45, 135, 225, 315] { o.push(leg([x + 210 * cosd(a), c + 210 * sind(a), 0], [x + 130 * cosd(a), c + 130 * sind(a), 625], 11, 16).material($Stool)); } }
""", "2200: ; 1600: Width=1600, Stools=2; 3000 Ink: Width=3000, Stools=4, Fronts=Ink Blue Lacquer, Depth=1100")

HOB = """
let z = p.Counter_Height;
let y = -60;
o.push(rbox(-w / 2, y - d, z, w / 2, y, z + 8, 12).material($Glass));
let at = if p.Zones > 4 { [[-0.32, -0.27, 80], [-0.32, -0.72, 95], [0, -0.45, 125], [0.32, -0.27, 95], [0.32, -0.68, 80]] } else if p.Zones > 2 { [[-0.24, -0.27, 80], [-0.24, -0.70, 100], [0.24, -0.27, 100], [0.24, -0.66, 80]] } else { [[0, -0.27, 80], [0, -0.68, 85]] };
for q in at {
    let x = q[0] * w;
    let c = y + q[1] * d;
    if gas {
        o.push(cyl(x, c, q[2] * 0.45, z + 8, z + 24).material($Metal));
        for a in [0, 90] { o.push(bx(-q[2], -5, z + 26, q[2], 5, z + 38).rotate_z(a + 45).move(x, c, 0).material($Metal)); }
        for a in 0..4 { o.push(bx(q[2] - 12, -5, z + 8, q[2], 5, z + 26).rotate_z(a * 90 + 45).move(x, c, 0).material($Metal)); }
    } else { o.push(extrude(ngon(q[2], 28).hole(ngon(q[2] - 5, 28)), z + 8, z + 9).move(x, c, 0).material($Knobs)); }
}
if gas { for i in 0..min(p.Zones, 5) { o.push(cyl((i - (min(p.Zones, 5) - 1) / 2.0) * 60, y - d + 32, 15, z + 8, z + 32).material($Knobs)); } }
"""
family(A, "Induction Hob", "Width=600, Depth=520, Counter Height=900, #Zones=4, @Glass=Screen, @Metal=Cast Iron, @Knobs=Brushed Steel", "let gas = false;" + HOB,
       "600: ; 300: Width=300, Zones=2, Load=3600; 800: Width=800, Zones=5, Load=9000")
family(A, "Gas Hob", "Width=600, Depth=520, Counter Height=900, #Zones=4, @Glass=Brushed Steel, @Metal=Cast Iron, @Knobs=Brushed Steel", "let gas = true;" + HOB,
       "600: ; 900: Width=900, Zones=5; 600 Black: Glass=Screen")

OVEN = """
fn oven(w, z0, z1, y, glass, metal) {
    let v = z1 - z0;
    let q = [bx(-w / 2 + 3, y - 20, z0 + 3, w / 2 - 3, y, z1 - 3).material(glass), bx(-w / 2 + 3, y - 23, z1 - v * 0.17, w / 2 - 3, y - 20, z1 - 3).material(metal)];
    q.push(bx(-w / 2 + 50, y - 22, z0 + v * 0.14, w / 2 - 50, y - 20, z1 - v * 0.34).material("Clear Glass"));
    q.push(rod([[-w / 2 + 40, y - 55, z1 - v * 0.24], [w / 2 - 40, y - 55, z1 - v * 0.24]], 9).material(metal));
    for s in [-1, 1] { q.push(rod([[s * (w / 2 - 70), y - 20, z1 - v * 0.24], [s * (w / 2 - 70), y - 55, z1 - v * 0.24]], 6).material(metal)); }
    q.push(bx(-70, y - 25, z1 - v * 0.13, 70, y - 23, z1 - v * 0.045).material("Screen"));
    for s in [-1, 1] { q.push(cyl(0, 0, v * 0.035, 0, 22).rotate_x(90).move(s * w * 0.33, y - 23, z1 - v * 0.088).material("Black Steel")); }
    q
}
"""
family(A, "Built-In Oven", "Width=600, Depth=560, Height=600, Bottom Height=700, @Glass=Screen, @Metal=Brushed Steel", OVEN + """
let z = p.Bottom_Height;
o.push(bx(-w / 2 + 10, -d, z, w / 2 - 10, 0, z + h).material($Metal));
o.push(oven(w, z, z + h, -d, $Glass, $Metal));
""", "Eye Level: ; Under Counter: Bottom Height=200; Compact 450: Height=450, Bottom Height=1310", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0)])

family(A, "Range Cooker", "Width=900, Depth=640, Height=900, @Body=Ink Blue Lacquer, @Metal=Brass, @Hob=Cast Iron", """
let y = -d + 40;
for x in [-1, 1] { for q in [-60, y + 40] { o.push(cyl(x * (w / 2 - 50), q, 22, 0, 100).material($Hob)); } }
o.push(bx(-w / 2, y, 100, w / 2, 0, h - 30).material($Body));
o.push(bx(-w / 2, -d + 20, h - 30, w / 2, 0, h).material($Hob));
let split = w * 0.12;
for q in [[-w / 2 + 15, split - 8], [split + 8, w / 2 - 15]] {
    o.push(bx(q[0], y - 25, 270, q[1], y, h - 190).material($Body));
    o.push(bx(q[0] + 55, y - 28, 340, q[1] - 55, y - 25, h - 330).material("Screen"));
    o.push(bx(q[0], y - 25, 115, q[1], y, 255).material($Body));
    for z in [h - 235, 215] { o.push(rod([[q[0] + 25, y - 65, z], [q[1] - 25, y - 65, z]], 9).material($Metal)); for x in [q[0] + 45, q[1] - 45] { o.push(rod([[x, y - 25, z], [x, y - 65, z]], 6).material($Metal)); } }
}
let n = 7;
for i in 0..n { o.push(cyl(0, 0, 20, 0, 34).rotate_x(90).move(-w / 2 + 80 + i * (w - 160.0) / (n - 1), y, h - 105).material($Metal)); }
let m = max(floor(w / 300.0).to_int(), 2);
for i in 0..m { for v in [-0.3, -0.7] { let x = -w / 2 + (i + 0.5) * w / m; let c = v * (d - 40); o.push(cyl(x, c, 45, h, h + 14).material($Metal)); for a in [45, 135] { o.push(bx(-115, -5, h + 16, 115, 5, h + 28).rotate_z(a).move(x, c, 0).material($Hob)); } } }
""", "900 Ink: ; 1100 Red: Width=1100, Body=Signal Red, Metal=Brushed Steel; 900 Cream: Body=Sand Lacquer")

family(A, "Extractor Hood", "Width=900, Depth=500, Bottom Height=1600, Canopy Height=180, Ceiling Height=2500, @Metal=Brushed Steel, @Trim=Screen", """
let b = p.Bottom_Height;
let e = p.Canopy_Height;
o.push(bx(-w / 2, -d, b, w / 2, 0, b + 40).material($Metal));
o.push(stack([rr(-w / 2, -d, w / 2, 0, 2, b + 40), rr(-150, -290, 150, 0, 2, b + 40 + e)]).material($Metal));
o.push(bx(-140, -280, b + 40 + e, 140, 0, max(p.Ceiling_Height, b + e + 60)).material($Metal));
o.push(bx(-110, -d - 2, b + 10, 110, -d, b + 30).material($Trim));
""", "900: ; 600: Width=600; 900 Black: Metal=Black Steel", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0)])

family(A, "Fridge Freezer", "Width=600, Depth=660, Height=1900, Freezer Height=700, ?Side by Side=no, @Body=White Lacquer, @Handles=Brushed Steel", """
let y = -d + 60;
o.push(bx(-w / 2 + 20, y + 40, 0, w / 2 - 20, -30, 45).material("Black Steel"));
o.push(bx(-w / 2, y, 45, w / 2, 0, h).material($Body));
let f = |x0, z0, x1, z1| rbox(x0 + 2, y - 60, z0 + 3, x1 - 2, y - 6, z1 - 3, 14);
if p.Side_by_Side {
    let c = -w * 0.08;
    o.push(f.call(-w / 2, 45, c, h).material($Body));
    o.push(f.call(c, 45, w / 2, h).material($Body));
    for x in [c - 45, c + 45] { o.push(mt(pull(x, h * 0.5, 700, true, y - 60), $Handles)); }
    o.push(bx(-w / 2 + 90, y - 63, h * 0.55, c - 110, y - 60, h * 0.72).material("Screen"));
} else {
    o.push(f.call(-w / 2, 45, w / 2, p.Freezer_Height).material($Body));
    o.push(f.call(-w / 2, p.Freezer_Height, w / 2, h).material($Body));
    o.push(mt(pull(w / 2 - 50, p.Freezer_Height - 210, 300, true, y - 60), $Handles));
    o.push(mt(pull(w / 2 - 50, p.Freezer_Height + 260, 400, true, y - 60), $Handles));
}
""", "600 White: ; 600 Steel: Body=Brushed Steel, Handles=Black Steel; Side by Side 910: Width=910, Depth=730, Height=1800, Side by Side=yes, Body=Brushed Steel, Handles=Black Steel; 600 Sage: Body=Sage Lacquer, Handles=Brass")

family(A, "Under-Counter Fridge", "Width=600, Depth=580, Height=850, @Body=White Lacquer, @Handles=Brushed Steel", """
o.push(bx(-w / 2, -d + 50, 30, w / 2, 0, h).material($Body));
o.push(bx(-w / 2 + 15, -d + 90, 0, w / 2 - 15, -40, 30).material("Black Steel"));
o.push(rbox(-w / 2 + 2, -d, 80, w / 2 - 2, -d + 46, h - 30, 12).material($Body));
o.push(mt(pull(w / 2 - 45, h - 200, 220, true, -d), $Handles));
""", "White: ; Red: Body=Signal Red")

family(A, "Dishwasher", "Width=600, Depth=600, Height=850, @Body=Brushed Steel, @Panel=Screen", """
o.push(bx(-w / 2, -d + 30, 90, w / 2, 0, h).material($Body));
o.push(bx(-w / 2 + 10, -d + 70, 0, w / 2 - 10, -30, 90).material($Panel));
o.push(front(-w / 2, 90, w / 2, h - 110, -d + 30).material($Body));
o.push(front(-w / 2, h - 110, w / 2, h, -d + 30).material($Panel));
o.push(bx(-w / 2 + 60, -d - 20, h - 165, w / 2 - 60, -d - 8, h - 147).material($Body));
for x in [-1, 1] { o.push(bx(x * (w / 2 - 80) - 6, -d - 8, h - 163, x * (w / 2 - 80) + 6, -d + 12, h - 149).material($Body)); }
""", "600: ; 450 White: Width=450, Body=White Lacquer")

FRONT_LOADER = """
o.push(bx(-w / 2, -d + 25, 20, w / 2, 0, h).material($Body));
for x in [-1, 1] { for y in [-60, -d + 80] { o.push(cyl(x * (w / 2 - 50), y, 22, 0, 20).material("Rubber")); } }
o.push(front(-w / 2 - 2, 20, w / 2 + 2, h - 120, -d + 25).material($Body));
o.push(bx(-w / 2, -d + 4, h - 120, w / 2, -d + 25, h).material($Panel));
let c = h * 0.44;
o.push(extrude(ngon(200, 32).hole(ngon(160, 32)), 26).rotate_x(90).move(0, -d + 7, c).material($Ring));
o.push(cyl(0, 0, 160, 0, 14).rotate_x(90).move(0, -d + 7, c).material($Door));
"""
family(A, "Washing Machine", "Width=600, Depth=600, Height=850, @Body=White Lacquer, @Panel=White Steel, @Ring=Brushed Steel, @Door=Screen", FRONT_LOADER + """
o.push(cyl(0, 0, 32, 0, 24).rotate_x(90).move(0, -d + 4, h - 60).material($Ring));
o.push(bx(-w / 2 + 20, -d + 1, h - 100, -w / 2 + 190, -d + 4, h - 20).material($Body));
o.push(bx(70, -d + 1, h - 85, w / 2 - 40, -d + 4, h - 40).material($Door));
""", "White: ; Graphite: Body=Cast Iron, Panel=Cast Iron")

family(A, "Tumble Dryer", "Width=600, Depth=620, Height=850, @Body=White Lacquer, @Panel=White Steel, @Ring=White Steel, @Door=Brushed Steel", FRONT_LOADER + """
o.push(cyl(0, 0, 32, 0, 24).rotate_x(90).move(w / 2 - 80, -d + 4, h - 60).material($Door));
o.push(bx(-90, -d + 1, h - 85, 90, -d + 4, h - 40).material("Screen"));
o.push(bx(150, -d - 26, c - 60, 170, -d - 7, c + 60).material($Ring));
""", "White: ; Graphite: Body=Cast Iron, Panel=Cast Iron")

family(A, "Microwave Oven", "Width=500, Depth=380, Height=290, Counter Height=900, @Body=Brushed Steel, @Door=Screen", """
let z = p.Counter_Height;
o.push(rbox(-w / 2, -d + 20, z + 10, w / 2, 0, z + h, 10).material($Body));
for x in [-1, 1] { for y in [-40, -d + 60] { o.push(cyl(x * (w / 2 - 40), y, 12, z, z + 10).material("Rubber")); } }
o.push(bx(-w / 2 + 6, -d, z + 16, w / 2 - 125, -d + 20, z + h - 6).material($Door));
o.push(bx(w / 2 - 121, -d, z + 16, w / 2 - 6, -d + 20, z + h - 6).material($Body));
o.push(bx(w / 2 - 105, -d - 2, z + h - 70, w / 2 - 22, -d, z + h - 28).material($Door));
o.push(cyl(0, 0, 24, 0, 20).rotate_x(90).move(w / 2 - 63, -d, z + 80).material($Door));
o.push(bx(w / 2 - 140, -d - 26, z + 40, w / 2 - 128, -d - 16, z + h - 30).material($Body));
""", "Countertop: ; White: Body=White Lacquer")

family(A, "Countertop Set", "Counter Height=900, @Metal=Brushed Steel, @Accent=Clay Lacquer, @Wood=Oak", """
// a kettle, a toaster, a blender and boards: something for a worktop
let z = p.Counter_Height;
o.push(lathe([[78, 0], [82, 12], [80, 90], [58, 175], [40, 190], [10, 196]]).move(-330, -300, z).material($Accent));
o.push(lathe([[8, 196], [12, 208], [4, 218]]).move(-330, -300, z).material($Wood));
o.push(rod([[-270, -300, z + 50], [-215, -300, z + 60], [-215, -300, z + 170], [-285, -300, z + 178]], 9).material($Wood));
o.push(loft(rect(-14, -14, 14, 14), rect(-7, -7, 7, 7), 60).rotate_y(-55).move(-398, -300, z + 120).material($Accent));
o.push(cush(-120, -330, z + 8, 140, -170, z + 190, 28).material($Metal));
for y in [-275, -225] { o.push(bx(-85, y - 13, z + 186, 105, y + 13, z + 193).material("Screen")); }
o.push(bx(140, -262, z + 110, 160, -238, z + 125).material("Rubber"));
o.push(lathe([[75, 0], [80, 20], [62, 110], [50, 120]]).move(290, -260, z).material($Accent));
o.push(lathe([[48, 120], [72, 330], [68, 330], [46, 128]]).move(290, -260, z).material("Clear Glass"));
o.push(lathe([[72, 330], [74, 350], [20, 362]]).move(290, -260, z).material("Rubber"));
for i in 0..2 { o.push(rbox(-110, -9, 0, 110, 9, 340 - i * 60, 6).rotate_x(-8).move(-10 + i * 70, -30 - i * 24, z).material($Wood)); }
""", "Clay: ; Sage: Accent=Sage Lacquer")

# Bathroom
family(B, "Close-Coupled Toilet", "Width=380, Depth=660, Height=800, Seat Height=420, @Ceramic=Glazed Ceramic, @Metal=Brushed Steel", """
let s = p.Seat_Height;
fn bowl(a, y0, y1, z) { let q = []; for i in 0..40 { let t = i * 9; let m = (y0 + y1) / 2 + 30; let e = if sind(t) > 0 { (y1 - m) } else { (m - y0) }; q.push([a * cosd(t) * (if sind(t) > 0 { 1.0 } else { 1.0 }), m + e * sind(t), z]); } q }
let a = w / 2;
o.push(stack([bowl(a * 0.55, -d * 0.72, -60, 0), bowl(a * 0.52, -d * 0.70, -60, 150), bowl(a * 0.92, -d + 12, -130, s - 60), bowl(a * 0.96, -d + 4, -130, s - 22)]).material($Ceramic));
o.push(stack([bowl(a, -d, -135, s - 20), bowl(a, -d, -135, s + 4), bowl(a * 0.96, -d + 8, -140, s + 18)]).material($Ceramic));
o.push(cush(-a, -170, s - 30, a, 0, h - 28, 25).material($Ceramic));
o.push(cush(-a - 6, -178, h - 34, a + 6, 0, h, 12).material($Ceramic));
o.push(bx(-a * 0.7, -140, 0, a * 0.7, -20, s - 20).material($Ceramic));
o.push(cyl(0, -88, 22, h, h + 6).material($Metal));
""", "Standard: ; Comfort Height: Seat Height=470, Height=850")

family(B, "Wall-Hung Toilet", "Width=370, Depth=540, Seat Height=430, ?Flush Plate=yes, @Ceramic=Glazed Ceramic, @Plate=Brushed Steel", """
let s = p.Seat_Height;
let a = w / 2;
fn d_shape(a, y0, z) { let q = [[a, 0, z]]; for i in 0..=16 { let t = -i * 180.0 / 16; q.push([a * cosd(t), y0 + a * 1.15 + a * 1.15 * sind(t), z]); } q.push([-a, 0, z]); q.reverse(); q }
o.push(stack([d_shape(a * 0.45, -d * 0.55, s - 290), d_shape(a * 0.72, -d * 0.82, s - 190), d_shape(a * 0.95, -d + 8, s - 45), d_shape(a * 0.97, -d + 4, s - 24)]).material($Ceramic));
o.push(stack([d_shape(a, -d, s - 22), d_shape(a, -d, s + 6), d_shape(a * 0.95, -d + 10, s + 16)]).material($Ceramic));
if p.Flush_Plate { o.push(rbox(-125, -12, 1000, 125, 0, 1165, 6).material($Plate)); for x in [-52, 52] { o.push(cyl(0, 0, 36, 0, 5).rotate_x(90).move(x, -12, 1082).material($Plate)); } }
""", "Standard: ; Compact: Depth=480, Width=350; Black: Plate=Black Steel, Ceramic=Dark Stone")

family(B, "Bidet", "Width=370, Depth=560, Height=410, ?Wall Hung=no, @Ceramic=Glazed Ceramic, @Tap=Brushed Steel", """
let a = w / 2;
let z = if p.Wall_Hung { 140 } else { 0 };
let c = -d / 2;
fn oval(y, a, b, z) { let q = []; for i in 0..40 { q.push([a * cosd(i * 9), y + b * sind(i * 9), z]); } q }
o.push(stack([oval(c + 40, a * 0.6, d * 0.33, z), oval(c + 20, a * 0.62, d * 0.36, z + 120), oval(c, a * 0.95, d / 2 - 8, h - 45), oval(c, a, d / 2 - 3, h - 12), oval(c, a * 0.96, d / 2 - 10, h), oval(c - 25, a * 0.76, d * 0.35, h), oval(c - 25, a * 0.45, d * 0.2, h - 120)]).material($Ceramic));
o.push(bx(-a * 0.75, -d * 0.16, z + 60, a * 0.75, 0, h - 30).material($Ceramic));
o.push(mt(tap(0, -62, h - 2, 95, 95), $Tap));
""", "Floor Standing: ; Wall Hung: Wall Hung=yes",
       symbols=[line(*((f"Width * {0.38 * math.cos(math.radians(i * 10)):.4f}", f"Depth * {0.35 * math.sin(math.radians(i * 10)) - 0.5:.4f} - 25") for i in range(37)))])

family(B, "Pedestal Basin", "Width=560, Depth=460, Height=850, @Ceramic=Glazed Ceramic, @Tap=Brushed Steel", """
let c = -d / 2;
o.push(lathe([[115, 0], [120, 20], [82, 120], [74, 400], [95, h - 180]]).move(0, -170, 0).material($Ceramic));
o.push(sink(-w / 2, -d, h - 190, w / 2, 0, h, 150, 42, 95, 120, $Ceramic));
o.push(bx(-w / 2 + 90, -92, h - 60, w / 2 - 90, -6, h + 1).material($Ceramic));
o.push(mt(tap(0, -58, h, 110, 110), $Tap));
o.push(cyl(0, c - 10, 20, h - 121, h - 116).material($Tap));
""", "560: ; 460: Width=460, Depth=380")

VANITY = """
let k = h - 60;
let b = p.Bottom_Height;
o.push(bx(-w / 2, -d + 20, b, w / 2, 0, k).material($Body));
let e = w * 1.0 / n;
for i in 0..n {
    let x = -w / 2 + e * i;
    let m = (b + k) / 2;
    o.push(front(x, b, x + e, m, -d + 20).material($Fronts));
    o.push(front(x, m, x + e, k, -d + 20).material($Fronts));
    for z in [m - 55, k - 55] { o.push(mt(pull(x + e / 2, z, 200, false, -d + 1), $Metal)); }
}
o.push(bx(-w / 2 - 5, -d - 5, k, w / 2 + 5, 0, h).material($Top));
"""
BOWLS = """
for i in 0..n {
    let x = -w / 2 + e * (i + 0.5);
    o.push(lathe([[120, 0], [185, 60], [205, 125], [198, 128], [176, 62], [110, 14]]).move(x, -d / 2 - 20, h).material($Basin));
    o.push(mt(tap(x, -52, h, 230, 130), $Metal));
}
"""
FINISH = "@Body=Oak, @Fronts=Oak, @Top=Pale Stone, @Basin=Glazed Ceramic, @Metal=Brass"
family(B, "Vanity Unit", f"Width=900, Depth=480, Height=800, Bottom Height=300, {FINISH}", "let n = 1;" + VANITY + BOWLS, "900: ; 600: Width=600; 1200 Ink: Width=1200, Fronts=Ink Blue Lacquer, Body=Ink Blue Lacquer")
family(B, "Double Vanity Unit", f"Width=1400, Depth=480, Height=800, Bottom Height=300, {FINISH}", "let n = 2;" + VANITY + BOWLS, "1400: ; 1600 Ink: Width=1600, Fronts=Ink Blue Lacquer, Body=Ink Blue Lacquer")

family(B, "Cloakroom Basin", "Width=400, Depth=250, Height=850, @Ceramic=Glazed Ceramic, @Metal=Black Steel", """
o.push(sink(-w / 2, -d, h - 130, w / 2, 0, h, 25, 16, 6, 95, $Ceramic));
o.push(bx(w / 2 - 105, -d + 14, h - 40, w / 2 - 14, -14, h + 1).material($Ceramic));
o.push(mt(rz(tap(0, 0, 0, 105, 105), -90), $Metal).map(|q| q.move(w / 2 - 55, -d / 2, h)));
o.push(cyl(-20, -d / 2, 16, h - 330, h - 130).material($Metal));
o.push(rod([[-20, -d / 2, h - 315], [-20, 0, h - 315]], 14).material($Metal));
""", "400: ; 500 Terracotta: Width=500, Ceramic=Terracotta, Metal=Brass")

family(B, "Trough Basin", "Width=1500, Depth=450, Height=850, #Taps=3, @Trough=Cast Concrete, @Metal=Black Steel", """
o.push(sink(-w / 2, -d, h - 170, w / 2, 0, h, 20, 28, 4, 130, $Trough));
for x in [-1, 1] { o.push(bx(x * (w / 2 - 200) - 15, -d + 40, h - 210, x * (w / 2 - 200) + 15, 0, h - 170).material($Metal)); }
// the rail on the wall that feeds the taps, and the trap under the trough
o.push(rod([[-w / 2 + 40, 0, h + 160], [-w / 2 + 40, -30, h + 160], [w / 2 - 40, -30, h + 160], [w / 2 - 40, 0, h + 160]], 13).material($Metal));
o.push(cyl(0, -d / 2, 32, h - 215, h - 168).material($Metal));
let n = max(p.Taps, 1);
for i in 0..n { let x = -w / 2 + (i + 0.5) * w / n; o.push(rod([[x, 0, h + 160], [x, -190, h + 160], [x, -190, h + 130]], 12).material($Metal)); o.push(cyl(0, 0, 30, 0, 10).rotate_x(90).move(x, 0, h + 160).material($Metal)); o.push(cyl(0, 0, 18, 0, 45).rotate_x(90).move(x + 90, 0, h + 160).material($Metal)); }
""", "Three Taps: ; Two Taps: Width=1100, Taps=2; Four Taps 2200: Width=2200, Taps=4")

family(BATHS, "Freestanding Bath", "Length=1700, Width=780, Height=580, @Outside=White Lacquer, @Inside=Glazed Ceramic, @Metal=Brass", """
let l = p.Length;
let a = l / 2;
let b = w / 2;
// a boat with its ends rising
fn oval(a, b, z, rise) { let q = []; for i in 0..32 { let t = i * 11.25; let c = cosd(t); let s = sind(t); let e = abs(c); q.push([a * (if c < 0 { -1 } else { 1 }) * e ** 0.8, b * (if s < 0 { -1 } else { 1 }) * abs(s) ** 0.8, z + rise * c * c]); } q }
o.push(vessel([oval(a * 0.70, b * 0.62, 0, 0), oval(a * 0.74, b * 0.68, 40, 0), oval(a * 0.93, b * 0.92, h - 130, 40), oval(a * 0.985, b * 0.97, h - 59, 60), oval(a, b, h - 45, 60)],
    [oval(a * 0.95, b * 0.88, h - 45, 60), oval(a * 0.94, b * 0.86, h - 60, 58), oval(a * 0.84, b * 0.76, h - 250, 20), oval(a * 0.70, b * 0.60, 130, 0)], 3, $Outside, $Inside));
o.push(cyl(0, 0, 32, 131, 136).material($Metal));
o.push(mt([cyl(0, b + 90, 45, 0, 15), rod([[0, b + 90, 15], [0, b + 90, h + 330], [0, b - 100, h + 330], [0, b - 100, h + 270]], 13), rod([[-60, b + 90, h + 180], [60, b + 90, h + 180]], 11)], $Metal));
""", "1700: ; 1500: Length=1500, Width=720; 1700 Ink: Outside=Ink Blue Lacquer", symbols=[arc(0, 0, 32, 0, 360)])

family(BATHS, "Built-In Bath", "Length=1700, Width=750, Height=560, ?Screen=yes, @Bath=Glazed Ceramic, @Panel=Oak, @Glass=Clear Glass, @Metal=Brushed Steel", """
// along the wall, its taps at the left end
let l = p.Length;
o.push(bx(-l / 2, -w, 0, l / 2, -w + 18, h - 40).material($Panel));
for x in [-l / 2, l / 2 - 18] { o.push(bx(x, -w + 18, 0, x + 18, 0, h - 40).material($Panel)); }
o.push(vessel([rr(-l / 2 + 60, -w + 60, l / 2 - 60, -60, 120, 60), rr(-l / 2 + 40, -w + 40, l / 2 - 40, -40, 120, h - 41), rr(-l / 2, -w, l / 2, 0, 8, h - 40), rr(-l / 2, -w, l / 2, 0, 8, h)],
    [rr(-l / 2 + 75, -w + 70, l / 2 - 70, -70, 110, h), rr(-l / 2 + 80, -w + 75, l / 2 - 80, -75, 110, h - 20), rr(-l / 2 + 130, -w + 120, l / 2 - 260, -120, 100, 150)], 0, $Bath, $Bath));
o.push(cyl(-l / 2 + 260, -w / 2, 32, 150, 155).material($Metal));
let x = -l / 2;
o.push(rod([[x + 45, -w / 2 - 170, 950], [x + 45, -w / 2 + 10, 950]], 20).material($Metal));
o.push(mt([rod([[x, -w / 2, h + 170], [x + 170, -w / 2, h + 170], [x + 170, -w / 2, h + 140]], 14), rod([[x + 12, -w / 2 - 80, 950], [x + 45, -w / 2 - 80, 950], [x + 45, -w / 2 - 80, 2050], [x + 330, -w / 2 - 80, 2050], [x + 330, -w / 2 - 80, 2010]], 10), cyl(x + 330, -w / 2 - 80, 110, 1998, 2010)], $Metal));
if p.Screen { o.push(bx(x + 10, -w + 22, h, x + 820, -w + 30, h + 1450).material($Glass)); o.push(bx(x, -w + 14, h, x + 14, -w + 38, h + 1450).material($Metal)); }
""", "1700: ; 1600 x 700: Length=1600, Width=700; 1800 without Screen: Length=1800, Width=800, Screen=no", symbols=[arc("-Length / 2 + 260", "-Width / 2", 32, 0, 360)])

SHOWER = """
fn rain(x, y, m, hand) {
    let q = [bx(x - 80, y - 32, 1080, x + 80, y, 1120), rod([[x, y - 45, 1120], [x, y - 45, 2150], [x, y - 380, 2150], [x, y - 380, 2110]], 11), cyl(x, y - 380, 125, 2096, 2110)];
    for z in [1500, 2000] { q.push(rod([[x, y, z], [x, y - 45, z]], 8)); }
    for s in [-1, 1] { q.push(cyl(0, 0, 22, 0, 40).rotate_y(90).move(if s == 1 { x + 80 } else { x - 120 }, y - 16, 1100)); }
    mt(q, m)
}
"""
family(SHOWERS, "Corner Shower", "Width=900, Depth=900, Height=2000, @Tray=Glazed Ceramic, @Glass=Clear Glass, @Metal=Brushed Steel", SHOWER + """
// its corner at the back right; glass to the left and in front, the door in front
o.push(stack([rr(-w / 2, -d, w / 2, 0, 6, 0), rr(-w / 2, -d, w / 2, 0, 6, 45), rr(-w / 2 + 35, -d + 35, w / 2 - 25, -25, 25, 45), rr(-w / 2 + 45, -d + 45, w / 2 - 35, -35, 25, 28)]).material($Tray));
o.push(cyl(0, -d / 2, 45, 28, 33).material($Metal));
o.push(bx(-w / 2 + 8, -d + 12, 45, -w / 2 + 16, -4, h).material($Glass));
o.push(bx(-w / 2 + 14, -d + 8, 55, w / 2 - 30, -d + 16, h - 8).material($Glass));
for q in [[-w / 2 + 2, -d + 2], [w / 2 - 22, -d + 2], [-w / 2 + 2, -20]] { o.push(bx(q[0], q[1], 45, q[0] + 20, q[1] + 20, h).material($Metal)); }
o.push(bx(-w / 2 + 22, -d + 4, h, w / 2 - 22, -d + 20, h + 20).material($Metal));
o.push(rod([[-w / 2 + 90, -d - 25, 900], [-w / 2 + 90, -d - 25, 1250]], 9).material($Metal));
o.push(rain(0, -4, $Metal, true));
""", "900 x 900: ; 1200 x 800: Width=1200, Depth=800; 800 x 800 Black: Width=800, Depth=800, Metal=Black Steel")

family(SHOWERS, "Walk-In Shower", "Width=1400, Depth=900, Height=2000, @Tray=Dark Stone, @Glass=Clear Glass, @Metal=Black Steel", SHOWER + """
o.push(rbox(-w / 2, -d, 0, w / 2, 0, 28, 6).material($Tray));
o.push(bx(w / 2 - 95, -d + 80, 28, w / 2 - 40, -80, 31).material($Metal));
o.push(bx(-w / 2 + 450, -d + 8, 28, w / 2, -d + 18, h).material($Glass));
o.push(bx(-w / 2 + 450, -d + 4, h, w / 2, -d + 22, h + 16).material($Metal));
o.push(bx(w / 2 - 16, -d + 2, 28, w / 2, -d + 24, h).material($Metal));
o.push(rod([[-w / 2 + 460, -d + 13, h + 8], [-w / 2 + 460, 0, h + 8]], 8).material($Metal));
o.push(rain(w / 2 - 330, -2, $Metal, true));
""", "1400 x 900: ; 1700 x 800: Width=1700, Depth=800; 1200 White Tray: Width=1200, Tray=Glazed Ceramic, Metal=Brushed Steel")

family(B, "Urinal", "Width=360, Depth=330, Height=620, Lip Height=600, ?Divider=no, @Ceramic=Glazed Ceramic, @Metal=Brushed Steel", """
let z = p.Lip_Height + h / 2 - 70;
// an egg standing on its blunt end, seen from the front: k of its size, its top y0 and its foot y1 off the wall
fn egg(a, b, k, z, y0, y1) { let q = []; for i in 0..40 { let s = sind(i * 9); q.push([a * k * cosd(i * 9) * (1 - 0.13 * s), y0 + (y1 - y0) * (1 - s) / 2, z + b * k * s]); } q }
let a = w / 2;
let b = h / 2;
// the shell out from the wall to its lip, and back down into the bowl
o.push(stack([egg(a, b, 0.80, z, 0, 0), egg(a, b, 0.93, z, -40, -d * 0.35), egg(a, b, 1.0, z, -100, -d * 0.80), egg(a, b, 0.98, z, -118, -d),
    egg(a, b, 0.88, z, -118, -d), egg(a, b, 0.80, z, -100, -d * 0.72), egg(a, b, 0.62, z, -60, -d * 0.36), egg(a, b, 0.42, z, -40, -60)]).material($Ceramic));
o.push(cyl(0, 0, 26, 0, 6).rotate_x(75).move(0, -d * 0.26, z - b * 0.45).material($Metal));
o.push(cyl(0, 0, 13, 0, 24).rotate_x(90).move(0, -40, z + b * 0.33).material($Metal));
o.push(rbox(-60, -12, z + b + 90, 60, 0, z + b + 210, 6).material($Metal));
o.push(cyl(0, 0, 16, 0, 5).rotate_x(90).move(0, -12, z + b + 150).material("Screen"));
if p.Divider { o.push(rbox(w / 2 + 170, -430, 450, w / 2 + 185, 0, 1350, 5).material("Frosted Glass")); }
""", "Standard: ; With Divider: Divider=yes")

family(B, "Toilet Cubicles", "Cubicle Width=900, Depth=1500, Height=2000, #Cubicles=3, ?Toilets=yes, @Panels=Sage Lacquer, @Metal=Brushed Steel, @Ceramic=Glazed Ceramic", """
let e = p.Cubicle_Width;
let n = max(p.Cubicles, 1);
let w = e * n + 20;
let y = -d;
for i in 0..=n { let x = -w / 2 + e * i; o.push(bx(x, y + 20, 150, x + 20, 0, h).material($Panels)); o.push(cyl(x + 10, y + 60, 15, 0, 150).material($Metal)); }
for i in 0..n {
    let x = -w / 2 + e * i;
    let a = min(e - 200, 650);
    let l = (e + 20 - a) / 2;
    o.push(bx(x, y, 150, x + l - 3, y + 20, h).material($Panels));
    o.push(bx(x + l + a + 3, y, 150, x + e, y + 20, h).material($Panels));
    o.push(bx(x + l, y, 160, x + l + a, y + 20, h).material($Panels));
    o.push(cyl(0, 0, 22, 0, 14).rotate_x(90).move(x + l + a - 60, y, 1050).material($Metal));
    if p.Toilets {
        // the panel behind the pan, with the row's soil pipe and cisterns in it
        o.push(bx(x + 20, -150, 0, x + e, 0, 1200).material("White Lacquer"));
        let c = x + e / 2 + 10;
        o.push(stack([el(c, -480, 90, 150, 170), el(c, -480, 175, 235, 395), el(c, -480, 180, 240, 425)]).material($Ceramic));
        o.push(bx(c - 130, -270, 230, c + 130, -150, 400).material($Ceramic));
        o.push(bx(c - 110, -160, 960, c + 110, -150, 1110).material($Metal));
    }
}
o.push(bx(-w / 2, y - 3, h, w / 2, y + 23, h + 35).material($Metal));
""", "Three: ; One: Cubicles=1; Five: Cubicles=5; Accessible: Cubicles=1, Cubicle Width=1500, Depth=2200",
       symbols=[])

family(B, "Round Mirror", "Diameter=700, Centre Height=1550, @Frame=Brass, @Mirror=Mirror", """
let r = p.Diameter / 2;
o.push(cyl(0, 0, r, 0, 22).rotate_x(90).move(0, 0, p.Centre_Height).material($Frame));
o.push(cyl(0, 0, r - 14, 0, 3).rotate_x(90).move(0, -22, p.Centre_Height).material($Mirror));
""", "700: ; 500 Black: Diameter=500, Frame=Black Steel; 900: Diameter=900", symbols=[high("-Diameter / 2", -25, "Diameter / 2", 0)])

family(B, "Mirror Cabinet", "Width=800, Depth=140, Height=700, Bottom Height=1200, #Doors=2, @Body=White Lacquer, @Mirror=Mirror", """
let b = p.Bottom_Height;
o.push(bx(-w / 2, -d + 20, b, w / 2, 0, b + h).material($Body));
let n = max(p.Doors, 1);
let e = w * 1.0 / n;
for i in 0..n { o.push(front(-w / 2 + e * i, b, -w / 2 + e * (i + 1), b + h, -d + 20).material($Mirror)); }
o.push(bx(-w / 2 + 60, -d - 20, b + h, w / 2 - 60, -d + 40, b + h + 25).material("Opal Glass"));
""", "800: ; 600: Width=600; 1200: Width=1200, Doors=3", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0)])

family(B, "Towel Radiator", "Width=500, Height=1200, Bottom Height=600, @Metal=White Steel", """
let b = p.Bottom_Height;
for x in [-1, 1] { o.push(cyl(x * (w / 2 - 18), -70, 18, b, b + h)); for z in [b + 90, b + h - 90] { o.push(rod([[x * (w / 2 - 18), -70, z], [x * (w / 2 - 18), 0, z]], 9)); } }
// rungs in groups, gaps between to hang towels through
let z = b + 45;
let i = 0;
while z < b + h - 30 { o.push(rod([[-w / 2 + 18, -78, z], [w / 2 - 18, -78, z]], 11)); i += 1; z += if i % 5 == 0 { 130 } else { 48 }; }
o = mt(o, $Metal);
""", "500 x 1200: ; 600 x 1700: Width=600, Height=1700, Bottom Height=250; 500 x 800 Black: Height=800, Bottom Height=900, Metal=Black Steel")

family(B, "Grab Rail", "Length=600, Mounting Height=750, ?Upright=no, @Metal=Brushed Steel", """
let l = p.Length / 2;
let q = [rod([[-l, 0, 0], [-l, -75, 0], [l, -75, 0], [l, 0, 0]], 16)];
for x in [-l, l] { q.push(cyl(0, 0, 38, 0, 8).rotate_x(90).move(x, 0, 0)); }
for s in q { o.push((if p.Upright { s.rotate_y(90) } else { s }).move(0, 0, p.Mounting_Height + if p.Upright { l } else { 0 }).material($Metal)); }
""", "Level 600: ; Level 450: Length=450; Upright 600: Upright=yes, Mounting Height=800")

family(B, "Hand Dryer", "Width=280, Depth=180, Height=300, Bottom Height=1100, @Body=Brushed Steel", """
let b = p.Bottom_Height;
o.push(cush(-w / 2, -d, b, w / 2, 0, b + h, 45).material($Body));
o.push(cyl(0, -d * 0.6, 32, b - 25, b + 5).material("Rubber"));
o.push(bx(-35, -d - 1, b + h * 0.6, 35, -d + 4, b + h * 0.6 + 16).material("Screen"));
""", "Steel: ; White: Body=White Lacquer")

family(B, "Towel and Paper Set", "Rail Length=600, Rail Height=1100, @Metal=Black Steel, @Towel=Oat Fabric", """
let l = p.Rail_Length / 2;
let z = p.Rail_Height;
o.push(rod([[-l, 0, z], [-l, -70, z], [l, -70, z], [l, 0, z]], 8).material($Metal));
o.push(bx(-l * 0.65, -88, z - 420, l * 0.35, -78, z + 12).material($Towel));
o.push(bx(-l * 0.65, -62, z - 360, l * 0.35, -52, z + 12).material($Towel));
o.push(bx(-l * 0.65, -88, z + 10, l * 0.35, -52, z + 16).material($Towel));
o.push(rod([[l + 250, 0, z - 350], [l + 250, -60, z - 350], [l + 390, -60, z - 350]], 7).material($Metal));
o.push(extrude(ngon(55, 20).hole(ngon(20, 20)), 100).rotate_y(90).move(l + 270, -60, z - 350).material("White Lacquer"));
""", "Black: ; Brass and Rust: Metal=Brass, Towel=Rust Fabric")
