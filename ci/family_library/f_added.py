"""Faucets, wall basins, ladders, chimneys and the bigger heating units. What stands at a wall has its back on the x axis."""
from connections import duct
from kit import family

F, B, L, H = "Faucets", "Bathroom", "Ladders", "Heating and Services"
METAL = "@Metal=Brushed Steel"
LOOKS = "Steel: ; Brass: Metal=Brass; Black: Metal=Black Steel"

# A spout's path: up from (x, y, z), over an arch r in radius toward -y, and down `drop`
ARCH = """
fn arch(x, y, z, up, r, drop) { let q = [[x, y, z]]; for i in 0..=12 { q.push([x, y - r + r * cosd(i * 15), z + up + r * sind(i * 15)]); } if drop > 0 { q.push([x, y - 2 * r, z + up - drop]); } q }
"""
# A hose hanging from a and from b in a U, `sag` below the lower of them
HOSE = """
fn hose(a, b, sag) { let z = min(a[2], b[2]) - sag; let q = [a]; for i in 0..=12 { let t = (1 - cosd(i * 15)) / 2; q.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, z - 30 * sind(i * 15)]); } q.push(b); rod(q, 6) }
"""
# A round boss on a wall, its axis out of it: r in radius, from y0 out to y1
BOSS = """
fn boss(x, z, r, y0, y1) { cyl(0, 0, r, 0, y1 - y0).rotate_x(90).move(x, -y0, z) }
"""

family(F, "Basin Mixer", f"Height=160, Reach=125, Mounting Height=850, {METAL}", """
let z = p.Mounting_Height;
let r = p.Reach;
o.push(cyl(0, 0, 25, z, z + 6).material($Metal));
o.push(lathe([[22, z + 6], [20, z + h * 0.5], [21, z + h - 26], [19, z + h - 22]]).material($Metal));
o.push(loft(rounded_rect(36, 20, 6).move(-18, -10), rounded_rect(28, 12, 4).move(-14, -4), r).rotate_x(90).move(0, 0, z + h * 0.62).material($Metal));
o.push(cyl(0, -r + 12, 9, z + h * 0.62 - 14, z + h * 0.62).material($Metal));
o.push(lathe([[21, z + h - 20], [21, z + h - 4], [16, z + h]]).material($Metal));
o.push(rod([[0, 0, z + h - 10], [0, 70, z + h + 22]], 5).material($Metal));
""", "Steel: ; Brass: Metal=Brass; Black: Metal=Black Steel; Tall Steel: Height=300, Reach=160; Tall Brass: Height=300, Reach=160, Metal=Brass")

family(F, "Three-Hole Basin Faucet", f"Spread=200, Height=190, Reach=140, Mounting Height=850, {METAL}", ARCH + """
let z = p.Mounting_Height;
let r = p.Reach / 2.0;
o.push(lathe([[27, z], [27, z + 5], [17, z + 14], [14, z + 40]]).material($Metal));
o.push(rod(arch(0, 0, z + 30, max(h - 30 - r, 20), r, 25), 11).material($Metal));
for s in [-1, 1] {
    let x = s * p.Spread / 2;
    o.push(lathe([[25, z], [25, z + 5], [15, z + 14], [13, z + 48], [17, z + 54], [17, z + 62], [8, z + 68]]).move(x, 0, 0).material($Metal));
    // a cross handle
    for a in [0, 90] { o.push(cyl(0, 0, 6, -38, 38).rotate_y(90).rotate_z(a + 45).move(x, 0, z + 57).material($Metal)); }
}
""", LOOKS)

family(F, "Wall Basin Faucet", f"Reach=190, Spread=180, Mounting Height=1050, {METAL}", BOSS + """
let z = p.Mounting_Height;
o.push(boss(0, z, 30, 0, 8).material($Metal));
o.push(rod([[0, 0, z], [0, -p.Reach, z], [0, -p.Reach, z - 28]], 12).material($Metal));
for s in [-1, 1] {
    let x = s * p.Spread / 2;
    o.push(boss(x, z, 27, 0, 8).material($Metal));
    o.push(boss(x, z, 18, 8, 52).material($Metal));
    o.push(bx(x - 5, -48, z, x + 5, -38, z + 62).material($Metal));
}
""", LOOKS)

family(F, "Kitchen Swan-Neck Faucet", f"Height=420, Reach=210, Mounting Height=900, ?Pull Out Spray=yes, {METAL}", ARCH + """
let z = p.Mounting_Height;
let r = p.Reach / 2.0;
let up = max(h - 60 - r, 40);
o.push(cyl(0, 0, 28, z, z + 6).material($Metal));
o.push(cyl(0, 0, 23, z + 6, z + 90).material($Metal));
o.push(rod(arch(0, 0, z + 60, up, r, 60), 13).material($Metal));
if p.Pull_Out_Spray { o.push(lathe([[17, 0], [21, 12], [19, 95], [14, 105]]).move(0, -2 * r, z + 60 + up - 165).material("Rubber")); }
o.push(cyl(0, 0, 11, 20, 46).rotate_y(90).move(0, 0, z + 58).material($Metal));
o.push(rod([[40, 0, z + 58], [52, 20, z + 128]], 6).material($Metal));
""", "Steel: ; Black: Metal=Black Steel; Brass: Metal=Brass, Pull Out Spray=no")

family(F, "Kitchen Bridge Faucet", f"Spread=200, Height=330, Reach=220, Mounting Height=900, @Metal=Brass, @Handles=Glazed Ceramic", ARCH + """
let z = p.Mounting_Height;
let r = p.Reach / 2.0;
let k = p.Spread / 2;
for s in [-1, 1] {
    o.push(lathe([[27, z], [27, z + 6], [15, z + 16], [13, z + 78], [18, z + 84], [18, z + 96], [10, z + 104]]).move(s * k, 0, 0).material($Metal));
    // a lever of porcelain, out to the side
    o.push(rod([[s * k, 0, z + 98], [s * (k + 75), 0, z + 112]], 7).material($Handles));
}
o.push(rod([[-k, 0, z + 62], [k, 0, z + 62]], 11).material($Metal));
o.push(lathe([[17, z + 46], [17, z + 78], [12, z + 86]]).material($Metal));
o.push(rod(arch(0, 0, z + 80, max(h - 80 - r, 20), r, 20), 11).material($Metal));
""", "Brass: ; Steel: Metal=Brushed Steel; Black: Metal=Black Steel, Handles=Black Ash")

family(F, "Freestanding Bath Faucet", f"Height=1050, Reach=240, ?Hand Shower=yes, @Metal=Brass", ARCH + HOSE + """
let r = p.Reach / 2.0;
o.push(cyl(0, 0, 60, 0, 8).material($Metal));
o.push(rod(arch(0, 0, 8, max(h - 8 - r, 100), r, 40), 16).material($Metal));
let z = h * 0.70;
o.push(rod([[-85, 0, z], [85, 0, z]], 15).material($Metal));
for s in [-1, 1] { o.push(cyl(0, 0, 22, 0, 26).rotate_y(90).move(s * 85 - 13, 0, z).material($Metal)); }
if p.Hand_Shower {
    o.push(rod([[55, -10, z], [55, -40, z + 10]], 9).material($Metal));
    o.push(rod([[55, -40, z - 60], [55, -40, z + 150], [55, -75, z + 175]], 10).material($Metal));
    o.push(cyl(0, 0, 32, 0, 14).rotate_x(35).move(55, -82, z + 162).material($Metal));
    o.push(hose([55, -40, z - 55], [-30, -5, z], 330).material($Metal));
}
""", "Brass: ; Steel: Metal=Brushed Steel; Black: Metal=Black Steel")

family(F, "Thermostatic Shower Set", f"Height=2150, Bar Height=1100, Reach=380, Head Diameter=250, {METAL}", BOSS + HOSE + """
let z = p.Bar_Height;
let y = -65;
for s in [-1, 1] { o.push(boss(s * 75, z, 32, 0, 10).material($Metal)); o.push(rod([[s * 75, 0, z], [s * 75, y, z]], 12).material($Metal)); }
// the bar valve between its two knobs
o.push(rod([[-110, y, z], [110, y, z]], 21).material($Metal));
for s in [-1, 1] { o.push(cyl(0, 0, 25, -24, 24).rotate_y(90).move(s * 136, y, z).material($Metal)); }
o.push(rod([[0, y, z], [0, y, h], [0, -p.Reach, h]], 11).material($Metal));
o.push(rod([[0, 0, h - 120], [0, y, h - 120]], 8).material($Metal));
o.push(cyl(0, -p.Reach, 14, h - 45, h).material($Metal));
o.push(cyl(0, -p.Reach, p.Head_Diameter / 2, h - 55, h - 45).material($Metal));
// the hand shower on its slider
o.push(bx(-16, y - 34, z + 480, 16, y + 12, z + 520).material($Metal));
o.push(rod([[0, y - 40, z + 360], [0, y - 40, z + 560], [0, y - 75, z + 590]], 11).material($Metal));
o.push(cyl(0, 0, 45, 0, 14).rotate_x(35).move(0, y - 84, z + 576).material($Metal));
o.push(hose([0, y - 40, z + 365], [60, y, z - 10], 330).material($Metal));
""", LOOKS)

family(F, "Garden Faucet", "Mounting Height=700, Reach=110, @Metal=Brass, @Wheel=Signal Red", BOSS + """
let z = p.Mounting_Height;
let r = p.Reach;
o.push(boss(0, z, 28, 0, 8).material($Metal));
o.push(rod([[0, 0, z], [0, -r * 0.65, z], [0, -r, z - r * 0.3], [0, -r, z - r * 0.62]], 12).material($Metal));
o.push(cyl(0, -r, 16, z - r * 0.62 - 22, z - r * 0.62).material($Metal));
o.push(cyl(0, -r * 0.5, 13, z, z + 44).material($Metal));
o.push(extrude(ngon(34, 24).hole(ngon(25, 24)), 9).move(0, -r * 0.5, z + 44).material($Wheel));
for a in [0, 90] { o.push(bx(-26, -4, z + 45, 26, 4, z + 52).rotate_z(a).move(0, -r * 0.5, 0).material($Wheel)); }
""", "Brass: ; Black: Metal=Black Steel, Wheel=Black Steel")

# ---- basins fixed to a wall, one bowl or more in a deck
DECK = """
// the deck's outline: square at the wall, its two front corners quarters of an ellipse rx by ry; k in from each side
fn deck(w, d, rx, ry, k, z) {
    let q = [];
    let a = w / 2.0 - k;
    let e = d - k;
    let u = rx * a / (w / 2.0);
    let v = ry * e / d;
    q.push([a, 0, z]);
    q.push([-a, 0, z]);
    for i in 0..=14 { let t = 180 + i * 90 / 14.0; q.push([-a + u + u * cosd(t), -e + v + v * sind(t), z]); }
    for i in 0..=14 { let t = 270 + i * 90 / 14.0; q.push([a - u + u * cosd(t), -e + v + v * sind(t), z]); }
    q
}
fn flat(q) { polygon(q.map(|c| [c[0], c[1]])) }
"""
BASIN = """
let e = w * 1.0 / n;
let c = -(d - 95) / 2 - 80;
let top = deck(w, d, rx, ry, 0, 0);
let plate = flat(top);
for i in 0..n { plate = plate.hole(flat(bowl(-w / 2 + e * (i + 0.5), c, a, b, 0))); }
o.push(extrude(plate, h - 120, h).material($Ceramic));
o.push(stack([deck(w, d, rx, ry, 70, h - 165), deck(w, d, rx, ry, 12, h - 120)]).material($Ceramic));
for i in 0..n {
    let x = -w / 2 + e * (i + 0.5);
    o.push(stack([bowl(x, c, a, b, h - 119), bowl(x, c, a, b, h - 1), bowl(x, c, a - 5, b - 5, h - 1), bowl(x, c, a * 0.80, b * 0.78, h - 80), bowl(x, c, a * 0.45, b * 0.42, h - 108)]).material($Ceramic));
    o.push(cyl(x, c, 22, h - 109, h - 105).material($Metal));
    if p.Faucets { o.push(mt(tap(x, -48, h, 130, 125), $Metal)); }
    // the bottle trap
    o.push(cyl(x, c, 16, h - 290, h - 160).material($Metal));
    o.push(cyl(x, c, 30, h - 330, h - 230).material($Metal));
    o.push(rod([[x, c, h - 255], [x, 0, h - 255]], 14).material($Metal));
}
"""
SET = "?Faucets=yes, @Ceramic=Glazed Ceramic, @Metal=Brushed Steel"
OVAL = """
fn bowl(x, y, a, b, z) { let q = []; for i in 0..40 { q.push([x + a * cosd(i * 9), y + b * sind(i * 9), z]); } q }
let a = min(w * 0.5 / n - 55, 240);
let b = (d - 95) / 2 - 20;
let rx = if n > 1 { min(w / 4.0, 300) } else { w / 2.0 - 1 };
let ry = d * 0.72;
"""
RECTANGULAR = """
fn bowl(x, y, a, b, z) { rr(x - a, y - b, x + a, y + b, 34, z) }
let a = min(w * 0.5 / n - 32, 270);
let b = (d - 95) / 2 - 10;
let rx = 18;
let ry = 18;
"""
for shape, bowl in (("Oval", OVAL), ("Rectangular", RECTANGULAR)):
    family(B, f"{shape} Wall Basin", f"Width=600, Depth=460, Height=850, {SET}", DECK + "let n = 1;" + bowl + BASIN, "600: ; 500: Width=500, Depth=420; 600 Brass: Metal=Brass")
    family(B, f"Double {shape} Wall Basin", f"Width=1200, Depth=460, Height=850, {SET}", DECK + "let n = 2;" + bowl + BASIN, "1200: ; 1400 Black: Width=1400, Metal=Black Steel")

# ---- ladders: fixed to a wall behind them, up to a landing Height above their foot
LADDER = """
let y = -p.Wall_Distance;
let g = max(p.Rung_Spacing, 150);
let up = max(p.Rise_Above, 0);
let x = w / 2;
// the rungs, the last one level with the landing
let n = min(floor((h - 100) * 1.0 / g), 200).to_int();
for i in 0..=n { o.push(extrude(ngon(14, 12), w - 20).rotate_y(90).move(-w / 2 + 10, y, h - i * g).material($Metal)); }
for s in [-1, 1] {
    o.push(bx(s * x - 15, y - 32, 0, s * x + 15, y + 32, h + 60).material($Metal));
    o.push(bx(s * x - 45, y - 45, 0, s * x + 45, y + 45, 10).material($Metal));
    // brackets back to the wall, two metres apart at the most
    let m = max(ceiling((h - 600) / 2000.0).to_int(), 1);
    for i in 0..=m { let z = 300 + (h - 600) * i / m; o.push(bx(s * x - 5, y, z - 30, s * x + 5, 0, z + 30).material($Metal)); o.push(bx(s * x - 40, -8, z - 50, s * x + 40, 0, z + 50).material($Metal)); }
    // the handrails: out to a passage, up, and back down on the landing
    if up > 0 { let k = s * max(x + 70, 300); o.push(rod([[s * x, y, h + 20], [k, y, h + 220], [k, y, h + up - 20]], 20).material($Metal)); o.push(rod([[k, y, h + up - 60], [k, y, h + up], [k, 350, h + up], [k, 350, h]], 20).material($Metal)); }
}
"""
SIZES = "~Height=3600, Width=450, Rung Spacing=300, Wall Distance=200, ~Rise Above=1100"
family(L, "Wall Ladder", f"{SIZES}, @Metal=Galvanized Steel", LADDER,
       "Galvanized: ; Black: Metal=Black Steel; Narrow Steel: Width=400, Rung Spacing=280, Metal=Brushed Steel")

family(L, "Cage Ladder", SIZES.replace("Height=3600", "Height=6000", 1) + ", Cage Start=2300, Cage Diameter=700, Hoop Spacing=900, #Cage Bars=5, @Metal=Galvanized Steel", LADDER + """
let r = max(p.Cage_Diameter / 2, x + 30);
let c = y - 60;
let top = h + max(up, 0);
let z0 = min(p.Cage_Start, top - 400);
// a hoop: from the ladder's one side round to the other
let q = [[x, y - 30], [r, c]];
for i in 1..24 { q.push([r * cosd(i * 7.5), c - r * 1.05 * sind(i * 7.5)]); }
q += [[-r, c], [-x, y - 30], [-x + 7, y - 30], [-r + 8, c]];
for i in 1..24 { q.push([-(r - 8) * cosd(i * 7.5), c - (r * 1.05 - 8) * sind(i * 7.5)]); }
q += [[r - 8, c], [x - 7, y - 30]];
let hoop = extrude(polygon(q), 50);
let m = max(ceiling((top - z0 - 50) * 1.0 / max(p.Hoop_Spacing, 300)).to_int(), 1);
for i in 0..=m { o.push(hoop.move(0, 0, z0 + (top - z0 - 50) * i / m).material($Metal)); }
let v = max(p.Cage_Bars, 3);
for i in 0..v { let t = 20 + 140.0 * i / (v - 1); o.push(bx(-20, -4, z0, 20, 4, top).rotate_z(t - 90).move((r - 12) * cosd(t), c - (r * 1.05 - 12) * sind(t), 0).material($Metal)); }
""", "Galvanized: ; Black: Metal=Black Steel; Wide Cage: Cage Diameter=800, Width=500, Cage Bars=7")

# ---- chimneys
STACK = """
let e = w * 1.0 / n;
let r = max(min(p.Flue_Diameter / 2.0, min(e, d * 1.0) / 2 - 60), 20);
let shaft = rect(-w / 2, -d / 2, w / 2, d / 2);
let k = p.Cap_Overhang;
let cap = rect(-w / 2 - k, -d / 2 - k, w / 2 + k, d / 2 + k);
let band = rect(-w / 2 - k / 2, -d / 2 - k / 2, w / 2 + k / 2, d / 2 + k / 2);
// open from top to bottom, a flue at a time
for i in 0..n { let f = ngon(r, 24).move(-w / 2 + e * (i + 0.5), 0); shaft = shaft.hole(f); cap = cap.hole(f); band = band.hole(f); }
let t = h - p.Cap_Thickness;
o.push(extrude(shaft, 0, t - 150).material($Body));
o.push(extrude(band, t - 150, t).material($Body));
o.push(extrude(cap, t, h).material($Cap));
if p.Pot_Height > 0 { for i in 0..n {
    let u = p.Pot_Height;
    o.push(lathe([[r + 34, 0], [r + 26, u * 0.12], [r + 14, u * 0.82], [r + 26, u * 0.86], [r + 26, u], [r, u], [r, 1]]).move(-w / 2 + e * (i + 0.5), 0, h).material($Pots));
} }
"""
FLUES = "Depth=600, ~Height=6000, Flue Diameter=220, Cap Overhang=60, Cap Thickness=90, Pot Height=350, @Body=Firebrick, @Cap=Cast Concrete, @Pots=Terracotta"
for n, name, wide in ((1, "Masonry Chimney", 600), (2, "Two-Flue Masonry Chimney", 1000), (3, "Three-Flue Masonry Chimney", 1400)):
    family(H, name, f"Width={wide}, {FLUES}", f"let n = {n};" + STACK, f"{wide}: ; {wide} Rendered: Body=White Lacquer, Cap=Dark Stone, Pot Height=0",
           joins=[duct("Flue" if n == 1 else f"Flue {i + 1}", "exhaust_air", "in", (f"Width * {(i + 0.5) / n - 0.5:.6f}", 0, 0), "-z", "Flue Diameter", back=0) for i in range(n)])

family(H, "Steel Chimney", "Diameter=250, ~Height=6000, Section Length=1000, Wall Distance=150, ?Rain Cap=yes, @Metal=Brushed Steel", """
let r = p.Diameter / 2;
let y = -p.Wall_Distance - r;
let s = max(p.Section_Length, 300);
o.push(cyl(0, y, r, 150, h).material($Metal));
// the tee it is swept through at its foot
o.push(cyl(0, y, r + 8, 100, 150).material($Metal));
o.push(rod([[0, y, 450], [0, 0, 450]], r * 0.98).material($Metal));
let n = min(floor((h - 200.0) / s), 60).to_int();
for i in 1..=n { let z = 150 + i * s; if z < h - 60 { o.push(cyl(0, y, r + 6, z - 25, z + 25).material($Metal)); } }
// brackets, one to every other section
for i in 0..=(n / 2) { let z = 900 + i * 2 * s; if z < h - 300 {
    o.push(extrude(ngon(r + 14, 24).hole(ngon(r, 24)), z, z + 45).move(0, y, 0).material("Black Steel"));
    for x in [-1, 1] { o.push(bx(x * r * 0.8 - 5, y, z, x * r * 0.8 + 5, 0, z + 45).material("Black Steel")); }
    o.push(bx(-r - 40, -8, z - 25, r + 40, 0, z + 70).material("Black Steel"));
} }
if p.Rain_Cap {
    for a in 0..4 { o.push(cyl((r - 12) * cosd(45 + a * 90), y + (r - 12) * sind(45 + a * 90), 6, h, h + r * 0.9).material($Metal)); }
    o.push(lathe([[r * 1.45, 0], [r * 1.45, 10], [20, r * 0.55], [4, r * 0.58]]).move(0, y, h + r * 0.85).material($Metal));
}
""", "250: ; 150: Diameter=150, Wall Distance=100; 350 Black: Diameter=350, Metal=Black Steel")

# ---- heating units
family(H, "Warm Air Furnace", "Width=530, Depth=740, Height=1100, Plenum Height=450, Flue Height=2400, @Casing=White Steel, @Ducts=Galvanized Steel", """
o.push(bx(-w / 2 + 20, -d + 20, 0, w / 2 - 20, -20, 40).material("Rubber"));
o.push(rbox(-w / 2, -d, 40, w / 2, 0, h, 8).material($Casing));
let m = 40 + (h - 40) * 0.48;
// the blower's door below, the burner's above with its louvres and sight glass
for q in [[60, m - 8], [m + 8, h - 20]] { o.push(rbox(-w / 2 + 14, -d - 14, q[0], w / 2 - 14, -d, q[1], 6).material($Casing)); }
for i in 0..7 { o.push(bx(-w / 2 + 70, -d - 18, h - 70 - i * 24, w / 2 - 70, -d - 12, h - 60 - i * 24).material("Cast Iron")); }
o.push(cyl(0, 0, 32, 0, 8).rotate_x(90).move(0, -d - 13, m + 90).material("Cast Iron"));
o.push(cyl(0, 0, 22, 0, 6).rotate_x(90).move(0, -d - 17, m + 90).material("Flame"));
for z in [m - 60, m + 50] { o.push(bx(w / 2 - 140, -d - 24, z - 8, w / 2 - 50, -d - 12, z + 8).material("Cast Iron")); }
o.push(bx(-w / 2 + 50, -d - 18, m - 130, -w / 2 + 170, -d - 12, m - 60).material("Screen"));
// gas in on the right
o.push(rod([[w / 2, -d + 160, m + 60], [w / 2 + 90, -d + 160, m + 60], [w / 2 + 90, -d + 160, h + 300]], 13).material("Brass"));
let f = max(p.Flue_Height, h + 200);
o.push(cyl(-w / 2 + 110, -d + 130, 60, h, f).material($Ducts));
{
    // the warm air's plenum over it, the return coming down beside it to the blower
    let u = h + p.Plenum_Height;
    o.push(bx(-w / 2 + 30, -d + 220, h, w / 2 - 30, -30, u).material($Ducts));
    o.push(bx(-w / 2 + 22, -d + 212, h + 40, w / 2 - 22, -22, h + 65).material($Ducts));
    o.push(bx(-w / 2 - 290, -d + 180, 100, -w / 2, -80, 480).material($Ducts));
    o.push(bx(-w / 2 - 290, -d + 180, 480, -w / 2 - 40, -80, u).material($Ducts));
    o.push(bx(-w / 2 - 298, -d + 172, 640, -w / 2 - 32, -72, 665).material($Ducts));
}
""", "530: ; 620: Width=620, Height=1200; Graphite 530: Casing=Cast Iron")

family(H, "Twin-Fan Heat Pump", "Width=1100, Depth=460, Height=1550, ?Feet=yes, @Casing=White Steel, @Grilles=Cast Iron", """
let k = if p.Feet { 110 } else { 0 };
if p.Feet { for x in [-1, 1] { o.push(bx(x * (w / 2 - 170) - 35, -d - 60, 0, x * (w / 2 - 170) + 35, 60, 60).material("Rubber")); o.push(bx(x * (w / 2 - 170) - 25, -d - 20, 60, x * (w / 2 - 170) + 25, 20, k).material("Galvanized Steel")); } }
o.push(rbox(-w / 2, -d, k, w / 2, 0, h, 30).material($Casing));
// the fans, one over the other, in a dark front set beside the service panel
let s = max(w * 0.24, 200);
let x0 = -w / 2 + 40;
let x1 = w / 2 - s;
o.push(bx(x0, -d - 6, k + 45, x1, -d, h - 45).material($Grilles));
let e = (h - k - 90) / 2.0;
let r = min((x1 - x0) / 2.0 - 25, e / 2 - 22);
let c = (x0 + x1) / 2;
for i in 0..2 {
    let z = k + 45 + e * (i + 0.5);
    o.push(extrude(ngon(r + 14, 36).hole(ngon(r, 36)), 22).rotate_x(90).move(c, -d - 6, z).material($Casing));
    for a in 0..5 { o.push(bx(20, 0, -r * 0.16, r - 12, 5, r * 0.16).rotate_x(24).rotate_y(a * 72 + i * 30).move(c, -d - 12, z).material("Black Steel")); }
    for j in 1..5 { let u = r * j / 5.0; o.push(extrude(ngon(u, 28).hole(ngon(u - 4, 28)), 5).rotate_x(90).move(c, -d - 24, z).material($Casing)); }
    for a in 0..4 { o.push(bx(-r, 0, -3, r, 5, 3).rotate_y(a * 45).move(c, -d - 28, z).material($Casing)); }
    o.push(cyl(0, 0, r * 0.2, 0, 26).rotate_x(90).move(c, -d - 12, z).material($Casing));
}
// the panel: its joint, a handle and the pipes' valves
o.push(bx(x1 + 14, -d - 2, k + 45, x1 + 18, -d, h - 45).material($Grilles));
o.push(bx(x1 + 70, -d - 4, h * 0.55, w / 2 - 50, -d, h * 0.55 + 28).material($Grilles));
for z in [k + 130, k + 210] { o.push(cyl(0, 0, 20, 0, 70).rotate_y(90).move(w / 2 - 5, -d * 0.35, z).material("Brass")); }
// the coil's fins on its back and its left side
for i in 0..12 { let z = k + 80 + (h - k - 160) * i / 11.0; o.push(bx(-w / 2 + 40, 0, z, w / 2 - 60, 6, z + 8).material($Grilles)); o.push(bx(-w / 2 - 5, -d + 50, z, -w / 2, -50, z + 8).material($Grilles)); }
""", "14 kW: ; 18 kW: Width=1200, Height=1700, Depth=500; Graphite 14 kW: Casing=Cast Iron, Grilles=Black Steel")
