"""Tables, beds, storage and office furniture. What stands against a wall has its back on the x axis and its front toward
-y; tables stand round their middle."""
import pathlib
from kit import family, high

T, D, B, S, O = "Tables", "Tables/Dining Sets", "Bedroom", "Storage", "Office"

CHAIR = """
// One chair, its seat's front edge on y 0 and its back toward -y: legs, seat and a curved rail
fn seat(sm, fm) {
    let q = [];
    for x in [-1, 1] {
        q.push(leg([x * 205, -30, 0], [x * 190, -45, 430], 10, 15).material(fm));
        q.push(rod([[x * 205, -430, 0], [x * 195, -410, 445], [x * 190, -455, 770]], 13).material(fm));
    }
    q.push(cush(-225, -445, 425, 225, 0, 470, 16).material(sm));
    q.push(extrude(polygon([[-215, -435], [-120, -462], [0, -470], [120, -462], [215, -435], [215, -457], [120, -484], [0, -492], [-120, -484], [-215, -457]]), 640, 790).material(fm));
    q
}
"""
family(D, "Round Dining Set", "Diameter=1200, Height=750, #Chairs=4, Tuck In=120, @Table=Oak, @Chair Frame=Oak, @Seat=Oat Fabric",
       CHAIR + """
let r = p.Diameter / 2;
o.push(lathe([[r - 25, h - 34], [r, h - 14], [r - 4, h]]).material($Table));
o.push(lathe([[r * 0.52, 0], [r * 0.52, 14], [r * 0.22, 60], [60, h * 0.45], [r * 0.18, h - 70], [r * 0.4, h - 34]]).material($Table));
// as many chairs as asked and as stand side by side round the edge
let out = r - p.Tuck_In;
let n = min(max(p.Chairs, 0), floor(2 * PI() * (out + 80) / 520).to_int());
for i in 0..n { o.push(mv(rz(mv(seat($Seat, p.Chair_Frame_Material), 0, -out, 0), i * 360.0 / n), 0, 0, 0)); }
""", "Four 1200: ; Two 800: Diameter=800, Chairs=2; Six 1500: Diameter=1500, Chairs=6; Eight 1800 Walnut: Diameter=1800, Chairs=8, Table=Walnut, Chair Frame=Walnut, Seat=Rust Fabric")

family(T, "Trestle Dining Table", "Length=2200, Width=950, Height=750, @Top=Oak, @Trestles=Black Steel", """
let l = p.Length;
o.push(rbox(-l / 2, -w / 2, h - 38, l / 2, w / 2, h, 18).material($Top));
for s in [-1, 1] {
    let x = s * (l / 2 - 380);
    for y in [-1, 1] { for k in [-1, 1] {
        o.push(sweep(rect(-20, -20, 20, 20), [[x + k * 170, y * (w / 2 - 110), 0], [x + k * 30, y * (w / 2 - 150), h - 78]]).material($Trestles));
    } o.push(bx(x - 125, y * (w / 2 - 122) - 12, 200, x + 125, y * (w / 2 - 122) + 12, 235).material($Trestles)); }
    o.push(bx(x - 55, -w / 2 + 70, h - 78, x + 55, w / 2 - 70, h - 38).material($Trestles));
}
""", "2200: ; 1800: Length=1800, Width=900; 2800: Length=2800, Width=1050, Top=Walnut")

family(T, "Refectory Table", "Length=2400, Width=900, Height=750, @Wood=Walnut", """
let l = p.Length;
o.push(rbox(-l / 2, -w / 2, h - 45, l / 2, w / 2, h, 40));
for s in [-1, 1] {
    let x = s * (l / 2 - 350);
    // solid ends, waisted like an hourglass
    o.push(slab(polygon([[-w / 2 + 120, 0], [w / 2 - 120, 0], [w / 2 - 190, 180], [w / 2 - 230, h / 2], [w / 2 - 190, h - 45], [-w / 2 + 190, h - 45], [-w / 2 + 230, h / 2], [-w / 2 + 190, 180]]), -30, 30).rotate_z(90).move(x, 0, 0));
}
o.push(bx(-l / 2 + 350, -22, 250, l / 2 - 350, 22, 340));
o = mt(o, $Wood);
""", "2400 Walnut: ; 2000 Oak: Length=2000, Wood=Oak")

family(T, "Pebble Coffee Table", "Length=1200, Width=720, Height=360, @Top=Walnut, @Legs=Walnut", """
let l = p.Length;
fn blob(l, w, z) { let q = []; for i in 0..32 { let a = i * 11.25; let k = 1 + 0.08 * cosd(3 * a + 40) - 0.05 * cosd(2 * a); q.push([l / 2 * k * cosd(a) * 0.94, w / 2 * k * sind(a) * 0.94, z]); } q }
o.push(stack([blob(l - 50, w - 50, h - 34), blob(l, w, h - 12), blob(l - 8, w - 8, h)]).material($Top));
for a in [55, 175, 300] { let x = l * 0.30 * cosd(a); let y = w * 0.27 * sind(a); o.push(cyl(x, y, 48, 0, h - 30).material($Legs)); }
""", "Walnut: ; Stone: Top=Pale Stone, Legs=Oak; Large: Length=1400, Width=850")

family(T, "Tray Coffee Table", "Length=1100, Width=600, Height=400, @Top=Clear Glass, @Shelf=Oak, @Frame=Brass", """
let l = p.Length;
let a = l / 2 - 10;
let b = w / 2 - 10;
for z in [140, h - 14] { o.push(sweep(rect(-8, -8, 8, 8), [[0, -b, z], [a, -b, z], [a, b, z], [-a, b, z], [-a, -b, z], [0, -b, z]]).material($Frame)); }
for x in [-a, a] { for y in [-b, b] { o.push(bx(x - 8, y - 8, 0, x + 8, y + 8, h - 6).material($Frame)); } }
o.push(bx(-a + 8, -b + 8, h - 16, a - 8, b - 8, h - 6).material($Top));
o.push(bx(-a + 8, -b + 8, 132, a - 8, b - 8, 148).material($Shelf));
""", "Brass and Oak: ; Black and Walnut: Frame=Black Steel, Shelf=Walnut; Square 900: Length=900, Width=900")

family(T, "Drum Side Table", "Diameter=450, Height=500, @Body=Sage Lacquer, @Top=Oak", """
let r = p.Diameter / 2;
let n = 20;
for i in 0..n { let a = i * 360.0 / n; o.push(cyl((r - 24) * cosd(a), (r - 24) * sind(a), 18, 0, h - 22).material($Body)); }
o.push(cyl(0, 0, r - 24, 20, 40).material($Body));
o.push(lathe([[r - 6, h - 22], [r, h - 14], [r, h - 4], [r - 6, h]]).material($Top));
""", "Sage: ; White: Body=White Lacquer; Low: Diameter=600, Height=380, Body=Clay Lacquer")

family(T, "Nesting Tables", "Diameter=600, Height=480, @Tops=Pale Stone, @Frame=Black Steel", """
fn small(r, h, tm, fm) {
    let q = [lathe([[r - 5, h - 20], [r, h - 14], [r, h]]).material(tm)];
    for i in 0..3 { let a = 30 + i * 120; q.push(rod([[(r - 40) * cosd(a), (r - 40) * sind(a), 0], [(r - 40) * cosd(a), (r - 40) * sind(a), h - 20]], 8).material(fm)); }
    let ring = [];
    for i in 0..=12 { ring.push([(r - 40) * cosd(30 + i * 30), (r - 40) * sind(30 + i * 30), 10]); }
    q.push(sweep(ngon(8, 8), ring).material(fm));
    q
}
let r = p.Diameter / 2;
o.push(small(r, h, $Tops, $Frame));
o.push(mv(small(r * 0.7, h * 0.78, $Tops, $Frame), r * 0.95, -r * 0.55, 0));
""", "Stone and Black: ; Walnut and Brass: Tops=Walnut, Frame=Brass")

family(T, "Hall Console", "Width=1200, Depth=350, Height=820, @Wood=Oak, @Legs=Black Steel", """
o.push(rbox(-w / 2, -d, h - 30, w / 2, 0, h, 60).material($Wood));
o.push(bx(-w / 2 + 120, -d + 25, h - 150, w / 2 - 120, -15, h - 30).material($Wood));
for x in [-1, 1] { let a = min(0, x * (w / 2 - 122)); let b = max(0, x * (w / 2 - 122)); o.push(front(a, h - 148, b, h - 34, -d + 25).material($Wood)); o.push(cyl(0, 0, 11, 0, 22).rotate_x(90).move((a + b) / 2, -d + 6, h - 90).material($Legs)); }
for x in [-1, 1] { for y in [-40, -d + 40] { o.push(rod([[x * (w / 2 - 80), y, 0], [x * (w / 2 - 80), y, h - 30]], 10).material($Legs)); } }
o.push(rod([[-w / 2 + 80, -d / 2, 160], [w / 2 - 80, -d / 2, 160]], 8).material($Legs));
""", "1200: ; 1500 Walnut: Width=1500, Wood=Walnut, Legs=Brass")

family(T, "Bistro Table", "Diameter=700, Height=740, @Top=Pale Stone, @Base=Cast Iron", """
let r = p.Diameter / 2;
o.push(lathe([[r - 3, h - 22], [r, h - 18], [r, h - 3], [r - 3, h]]).material($Top));
o.push(lathe([[210, 0], [210, 10], [120, 24], [38, 60], [30, 90], [26, h * 0.5], [30, h - 90], [90, h - 22]]).material($Base));
""", "Dining 700: ; Bar 600: Diameter=600, Height=1080; Dining 700 Oak: Top=Oak")

# Beds
BED = """
let l = p.Length;
let hb = p.Headboard_Height;
let top = p.Mattress_Height;
"""
MATTRESS = """
fn bedding(w, y0, y1, z0, z1, two, sheet, cover) {
    let q = [cush(-w / 2, y1, z0, w / 2, y0, z1, 45).material(sheet)];
    // a duvet turned back, and pillows
    let e = y0 - 620;
    q.push(cush(-w / 2 - 25, y1 - 15, z0 + 60, w / 2 + 25, e, z1 + 35, 40).material(cover));
    q.push(cush(-w / 2 - 25, e - 40, z1 + 10, w / 2 + 25, e + 160, z1 + 55, 22).material(sheet));
    let n = if two { 2 } else { 1 };
    let a = min((w - 60.0) / n - 30, 720);
    for i in 0..n { let x = (i - (n - 1) / 2.0) * (w / n); q.push(cush(x - a / 2, y0 - 420, z1 - 5, x + a / 2, y0 - 25, z1 + 105, 50).material(sheet)); }
    q
}
"""
SIZES = "Single 900: Width=900; Double 1400: Width=1400; Queen 1600: ; King 1800: Width=1800"
family(B, "Low Platform Bed", "Width=1600, Length=2000, Headboard Height=900, Mattress Height=480, @Frame=Oak, @Bedding=Linen, @Cover=Moss Fabric",
       MATTRESS + BED + """
// a deck wider than the mattress, floating on a set-back plinth
o.push(bx(-w / 2 + 120, -l + 60, 0, w / 2 - 120, -120, 170).material($Frame));
o.push(rbox(-w / 2 - 90, -l - 110, 170, w / 2 + 90, -25, 215, 30).material($Frame));
o.push(rbox(-w / 2 - 90, -25, 0, w / 2 + 90, 0, hb, 5).material($Frame));
for x in [-1, 1] { o.push(cush(-w / 4 + 20, -95, 0, w / 4 - 20, -25, hb - top - 60, 28).move(x * w / 4, 0, top + 40).material($Cover)); }
o.push(bedding(w, -80, -l - 40, 215, top, w > 1200, $Bedding, $Cover));
""", SIZES + "; Queen 1600 Walnut: Frame=Walnut, Cover=Rust Fabric")

family(B, "Channel Headboard Bed", "Width=1600, Length=2000, Headboard Height=1200, Mattress Height=560, @Upholstery=Rust Fabric, @Legs=Brass, @Bedding=Linen, @Cover=Oat Fabric",
       MATTRESS + BED + """
let n = max(floor((w + 80) / 150.0).to_int(), 2);
let e = (w + 80.0) / n;
for i in 0..n { o.push(cush(-w / 2 - 40 + e * i, -105, 0, -w / 2 - 40 + e * (i + 1), 0, hb, 40).material($Upholstery)); }
o.push(cush(-w / 2 - 40, -l - 125, 130, w / 2 + 40, -90, top - 220, 28).material($Upholstery));
for x in [-1, 1] { o.push(leg([x * (w / 2 - 20), -l - 60, 0], [x * (w / 2 - 35), -l - 75, 135], 12, 18).material($Legs)); }
o.push(bedding(w, -110, -l - 95, top - 230, top, w > 1200, $Bedding, $Cover));
""", SIZES + "; King 1800 Navy: Width=1800, Upholstery=Navy Fabric")

family(B, "Spindle Bed", "Width=900, Length=2000, Headboard Height=950, Mattress Height=520, @Frame=Black Steel, @Bedding=Linen, @Cover=Charcoal Fabric",
       MATTRESS + BED + """
for q in [[-15, hb], [-l - 85, 620]] {
    for x in [-1, 1] { o.push(cyl(x * (w / 2 + 15), q[0], 16, 0, q[1]).material($Frame)); o.push(lathe([[8, 0], [20, 14], [20, 26], [6, 40]]).move(x * (w / 2 + 15), q[0], q[1]).material($Frame)); }
    for z in [300, q[1] - 30] { o.push(rod([[-w / 2 - 15, q[0], z], [w / 2 + 15, q[0], z]], 11).material($Frame)); }
    let n = max(floor(w / 130).to_int(), 2);
    for i in 1..n { let x = -w / 2 + i * w / n; o.push(rod([[x, q[0], 300], [x, q[0], q[1] - 30]], 6).material($Frame)); }
}
for x in [-1, 1] { o.push(bx(x * (w / 2 + 5) - 12, -l - 85, 270, x * (w / 2 + 5) + 12, -15, 320).material($Frame)); }
o.push(bx(-w / 2 + 10, -l - 70, 290, w / 2 - 10, -30, 312).material($Frame));
o.push(bedding(w, -40, -l - 50, 312, top, w > 1200, $Bedding, $Cover));
""", "Single 900: ; Double 1400: Width=1400; Queen 1600 Sage: Width=1600, Frame=Sage Lacquer")

family(B, "Canopy Bed", "Width=1800, Length=2000, Height=2100, Mattress Height=520, @Frame=Black Ash, @Bedding=Linen, @Cover=Oat Fabric",
       MATTRESS + """
let l = p.Length;
let top = p.Mattress_Height;
let a = w / 2 + 45;
for x in [-a, a] { for y in [-25, -l - 105] { o.push(bx(x - 25, y - 25, 0, x + 25, y + 25, h).material($Frame)); } }
for x in [-a, a] { o.push(bx(x - 20, -l - 80, h - 45, x + 20, -50, h - 5).material($Frame)); o.push(bx(x - 15, -l - 80, 200, x + 15, -50, 330).material($Frame)); }
for y in [-25, -l - 105] { o.push(bx(-a + 25, y - 20, h - 45, a - 25, y + 20, h - 5).material($Frame)); o.push(bx(-a + 25, y - 15, 200, a - 25, y + 15, if y == -25 { 1050 } else { 330 }).material($Frame)); }
o.push(bedding(w, -60, -l - 60, 300, top, true, $Bedding, $Cover));
""", "King 1800: ; Queen 1600 Oak: Width=1600, Frame=Oak")

family(B, "Bunk Bed", "Width=900, Length=2000, Height=1700, @Frame=Birch, @Bedding=Linen, @Cover=Moss Fabric, ?Ladder Left=no",
       MATTRESS + """
let l = p.Length;
let a = l / 2 + 40;
let b = w + 80;
// lengthways along the wall
for x in [-a, a] { for y in [-25, -b + 25] { o.push(bx(x - 25, y - 25, 0, x + 25, y + 25, h).material($Frame)); } }
for z in [300, h - 480] {
    for y in [-b + 25, -25] { o.push(bx(-a + 25, y - 14, z - 90, a - 25, y + 14, z + 30).material($Frame)); }
    for x in [-a, a] { o.push(bx(x - 14, -b + 50, z - 90, x + 14, -50, z + 30).material($Frame)); o.push(bx(x - 12, -b + 50, z + 200, x + 12, -50, z + 270).material($Frame)); }
    o.push(bx(-a + 25, -b + 40, z - 30, a - 25, -40, z - 10).material($Frame));
    o.push(mv(rz(bedding(w - 20, 0, -l + 20, z - 10, z + 150, false, $Bedding, $Cover), 90), -l / 2 + 10, -b / 2, 0));
}
let s = if p.Ladder_Left { -1 } else { 1 };
let x0 = s * (a - 240);
for z in [h - 270, h - 60] { o.push(bx(min(-s * (a - 25), x0 - s * 220), -b + 14, z, max(-s * (a - 25), x0 - s * 220), -b + 36, z + 60).material($Frame)); o.push(bx(-a + 25, -36, z, a - 25, -14, z + 60).material($Frame)); }
for k in [-200, 200] { o.push(bx(x0 + k - 15, -b - 15, 0, x0 + k + 15, -b + 11, h - 20).material($Frame)); }
for i in 1..6 { o.push(bx(x0 - 185, -b - 10, i * (h - 480) / 5.5 - 15, x0 + 185, -b + 11, i * (h - 480) / 5.5 + 15).material($Frame)); }
""", "900 x 2000: ; Ladder Left: Ladder Left=yes")

family(B, "Cot", "Width=700, Length=1300, Height=900, @Frame=Birch, @Bedding=Linen", """
let l = p.Length;
let a = l / 2;
for x in [-a + 20, a - 20] { for y in [-20, -w + 20] { o.push(cyl(x, y, 18, 0, h).material($Frame)); } }
for z in [330, h - 40] {
    for y in [-20, -w + 20] { o.push(bx(-a + 30, y - 12, z, a - 30, y + 12, z + 40).material($Frame)); }
    for x in [-a + 20, a - 20] { o.push(bx(x - 12, -w + 30, z, x + 12, -30, z + 40).material($Frame)); }
}
let n = floor((l - 80) / 85.0).to_int();
for i in 1..n { let x = -a + 20 + i * (l - 40.0) / n; for y in [-20, -w + 20] { o.push(bx(x - 8, y - 8, 370, x + 8, y + 8, h - 40).material($Frame)); } }
let n = floor((w - 40) / 85.0).to_int();
for i in 1..n { let y = -20 - i * (w - 40.0) / n; for x in [-a + 20, a - 20] { o.push(bx(x - 8, y - 8, 370, x + 8, y + 8, h - 40).material($Frame)); } }
o.push(cush(-a + 35, -w + 35, 350, a - 35, -35, 460, 35).material($Bedding));
""", "1300 x 700: ; Sage: Frame=Sage Lacquer")

family(B, "Nightstand", "Width=480, Depth=400, Height=520, @Body=Oak, @Front=Oak, @Handles=Brass", """
for l in legs(w, d, 160, 50, 20, 10, 16) { o.push(l.material($Body)); }
o.push(bx(-w / 2, -d + 20, 160, w / 2, 0, 180).material($Body));
o.push(bx(-w / 2, -d + 20, h - 20, w / 2, 0, h).material($Body));
for x in [-1, 1] { o.push(bx(min(x * w / 2, x * (w / 2 - 20)), -d + 20, 180, max(x * w / 2, x * (w / 2 - 20)), 0, h - 20).material($Body)); }
o.push(bx(-w / 2 + 20, -12, 180, w / 2 - 20, 0, h - 20).material($Body));
o.push(bx(-w / 2 + 20, -d + 40, h - 190, w / 2 - 20, -12, h - 175).material($Body));
o.push(front(-w / 2 + 18, h - 175, w / 2 - 18, h - 20, -d + 38).material($Front));
o.push(cyl(0, 0, 13, 0, 24).rotate_x(90).move(0, -d + 19, h - 98).material($Handles));
""", "Oak: ; White: Body=White Lacquer, Front=White Lacquer; Walnut and Clay: Body=Walnut, Front=Clay Lacquer")

family(B, "Dressing Table", "Width=1100, Depth=450, Height=750, Mirror Diameter=600, @Wood=Walnut, @Mirror=Mirror, @Metal=Brass", """
for l in legs(w, d, h - 130, 50, 25, 10, 16) { o.push(l.material($Wood)); }
o.push(bx(-w / 2 + 20, -d + 25, h - 130, w / 2 - 20, -10, h - 22).material($Wood));
o.push(rbox(-w / 2, -d, h - 22, w / 2, 0, h, 40).material($Wood));
for i in 0..3 { let e = (w - 44.0) / 3; let x = -w / 2 + 22 + e * i; o.push(front(x, h - 128, x + e, h - 26, -d + 25).material($Wood)); o.push(cyl(0, 0, 9, 0, 20).rotate_x(90).move(x + e / 2, -d + 6, h - 77).material($Metal)); }
let r = p.Mirror_Diameter / 2;
o.push(cyl(0, 0, r, 0, 14).rotate_x(90).move(0, -30, h + 60 + r).material($Metal));
o.push(cyl(0, 0, r - 12, 0, 4).rotate_x(90).move(0, -44, h + 60 + r).material($Mirror));
o.push(cyl(0, -36, 9, h, h + 70).material($Metal));
""", "Walnut: ; Oak: Wood=Oak, Metal=Black Steel")

# Storage
family(S, "Open Bookcase", "Width=900, Depth=320, Height=2000, #Shelves=5, ?Books=yes, @Frame=Oak, @Book Covers=Ink Blue Lacquer", """
let k = 22;
for x in [-w / 2, w / 2 - k] { o.push(bx(x, -d, 0, x + k, 0, h).material($Frame)); }
o.push(bx(-w / 2 + k, -10, 60, w / 2 - k, 0, h - k).material($Frame));
let n = max(p.Shelves, 1);
let e = (h - 60 - k) / n;
for i in 0..=n { let z = 60 + e * i; o.push(bx(-w / 2 + k, -d + 5, z, w / 2 - k, -10, z + k).material($Frame)); }
if p.Books {
    // runs of books of many heights, with gaps left for other things
    let seed = 7;
    for i in 0..n {
        let x = -w / 2 + k + 12;
        let end = w / 2 - k - 60;
        while x < end {
            seed = (seed * 37 + 11) % 101;
            let b = 45 + seed % 5 * 22;
            let up = (e - k - 25) * (0.62 + (seed % 7) * 0.055);
            if seed % 5 > 0 && x + b < end { o.push(bx(x, -d + 60 + seed % 3 * 15, 60 + e * i + k, x + b, -20, 60 + e * i + k + up).material(if seed % 2 == 0 { p.Book_Covers_Material } else if seed % 3 == 0 { "Clay Lacquer" } else { "Linen" })); }
            x += b + 3;
        }
    }
}
""", "900 x 2000: ; 1200 x 1200: Width=1200, Height=1200, Shelves=3; Empty 900 x 2000: Books=no; Walnut 1800 x 2200: Width=1800, Height=2200, Shelves=6, Frame=Walnut")

family(S, "Cube Shelf", "Cube=380, Depth=380, #Columns=4, #Rows=3, @Body=White Lacquer, @Boxes=Cane", """
let c = p.Cube;
let nx = max(p.Columns, 1);
let nz = max(p.Rows, 1);
let k = 25;
let w = nx * c + k;
let h = nz * c + k;
for i in 0..=nx { let x = -w / 2 + i * c; o.push(bx(x, -d, 0, x + k, 0, h).material($Body)); }
for i in 0..nx { for j in 0..=nz { let x = -w / 2 + i * c + k; o.push(bx(x, -d + 3, j * c, x + c - k, 0, j * c + k).material($Body)); } }
for i in 0..nx { for j in 0..nz { if (i * 2 + j * 3) % 4 == 0 { let x = -w / 2 + i * c + k; o.push(bx(x + 8, -d + 12, j * c + k, x + c - k - 8, -15, (j + 1) * c - 25).material($Boxes)); } } }
""", "4 x 3: ; 2 x 4: Columns=2, Rows=4; 4 x 1 Bench: Columns=4, Rows=1; 5 x 5: Columns=5, Rows=5")

family(S, "Tall Wardrobe", "Width=1500, Depth=600, Height=2250, #Doors=3, @Body=White Lacquer, @Doors=Oak, @Handles=Black Steel", """
o.push(bx(-w / 2 + 20, -d + 60, 0, w / 2 - 20, -20, 70).material($Body));
o.push(bx(-w / 2, -d + 20, 70, w / 2, 0, h).material($Body));
let n = max(p.Doors, 1);
let e = w * 1.0 / n;
for i in 0..n {
    let x = -w / 2 + e * i;
    o.push(front(x, 70, x + e, h, -d + 20).material($Doors));
    let left = i % 2 == 0 && i < n - 1 || i % 2 == 0 && n == 1;
    o.push(mt(pull(if left { x + e - 35 } else { x + 35 }, h * 0.48, 420, true, -d + 1), $Handles));
}
""", "Three Door 1500: ; Two Door 1000: Width=1000, Doors=2; Four Door 2000 Sage: Width=2000, Doors=4, Doors Material=Sage Lacquer")

family(S, "Sliding Wardrobe", "Width=2400, Depth=650, Height=2300, #Doors=3, @Body=White Lacquer, @Doors=Birch, @Mirror=Mirror, @Track=Brushed Steel", """
let k = 25;
for x in [-w / 2, w / 2 - k] { o.push(bx(x, -d, 0, x + k, 0, h).material($Body)); }
o.push(bx(-w / 2 + k, -12, 0, w / 2 - k, 0, h).material($Body));
o.push(bx(-w / 2 + k, -d, h - k, w / 2 - k, -12, h).material($Body));
o.push(bx(-w / 2 + k, -d, 0, w / 2 - k, -d + 95, 45).material($Track));
let n = max(p.Doors, 2);
let e = (w - 2 * k + 40.0 * (n - 1)) / n;
for i in 0..n {
    let x = -w / 2 + k + (e - 40) * i;
    let y = -d + if i % 2 == 0 { 50 } else { 10 };
    let glass = i % 2 == 1;
    o.push(slab(rect(x, 45, x + e, h - k).hole(rect(x + 22, 67, x + e - 22, h - k - 22)), y, y + 30).material($Track));
    o.push(bx(x + 22, y + 10, 67, x + e - 22, y + 20, h - k - 22).material(if glass { $Mirror } else { $Doors }));
}
""", "Three Door 2400: ; Two Door 1800: Width=1800, Doors=2; Four Door 3000: Width=3000, Doors=4")

family(S, "Chest of Drawers", "Width=900, Depth=450, Height=850, #Drawers=4, @Body=Oak, @Fronts=Oak, @Handles=Black Steel", """
for l in legs(w, d, 130, 50, 15, 11, 17) { o.push(l.material($Body)); }
o.push(bx(-w / 2, -d + 20, 130, w / 2, 0, h - 22).material($Body));
o.push(rbox(-w / 2 - 10, -d - 5, h - 22, w / 2 + 10, 0, h, 12).material($Body));
// drawers deeper toward the floor
let n = max(p.Drawers, 1);
let all = 0.0;
for i in 0..n { all += 1 + 0.18 * i; }
let z = h - 24.0;
for i in 0..n {
    let e = (h - 154) * (1 + 0.18 * i) / all;
    o.push(front(-w / 2, z - e, w / 2, z, -d + 20).material($Fronts));
    for x in [-1, 1] { o.push(mt(pull(x * w / 4, z - e / 2, 130, false, -d + 1), $Handles)); }
    z -= e;
}
""", "Four Drawer 900: ; Five Drawer 600: Width=600, Height=1150, Drawers=5; Three Drawer 1200 Ink: Width=1200, Height=750, Drawers=3, Fronts=Ink Blue Lacquer")

family(S, "Ribbed Sideboard", "Width=1800, Depth=450, Height=760, @Body=Walnut, @Doors=Walnut, @Legs=Brass", """
for x in [-1, 1] { for y in [-60, -d + 80] { o.push(cyl(x * (w / 2 - 120), y, 14, 0, 150).material($Legs)); } }
o.push(bx(-w / 2, -d + 25, 150, w / 2, 0, h - 25).material($Body));
o.push(rbox(-w / 2, -d, h - 25, w / 2, 0, h, 15).material($Body));
// tambour doors
let n = floor((w - 30) / 36.0).to_int();
let e = (w - 30.0) / n;
for i in 0..n { let x = -w / 2 + 15 + e * (i + 0.5); o.push(extrude(polygon([[-e / 2 + 1.5, 0], [-e / 2 + 5, -13], [e / 2 - 5, -13], [e / 2 - 1.5, 0]]), 155, h - 30).move(x, -d + 25, 0).material($Doors)); }
""", "1800 Walnut: ; 1400 Oak: Width=1400, Body=Oak, Doors=Oak; 2200 Black: Width=2200, Body=Black Ash, Doors=Black Ash")

family(S, "Media Unit", "Width=2000, Depth=400, Height=450, ?Television=yes, Screen Width=1230, @Body=Oak, @Fronts=White Lacquer, @Screen=Screen", """
o.push(bx(-w / 2, -d, h - 22, w / 2, 0, h).material($Body));
o.push(bx(-w / 2, -d, 110, w / 2, 0, 132).material($Body));
for x in [-w / 2, -w / 6 - 11, w / 6 - 11, w / 2 - 22] { o.push(bx(x, -d, 132, x + 22, 0, h - 22).material($Body)); }
o.push(bx(-w / 2 + 22, -10, 132, w / 2 - 22, 0, h - 22).material($Body));
for x in [-1, 1] { o.push(front(min(x * (w / 2 - 22), x * (w / 6 + 11)), 132, max(x * (w / 2 - 22), x * (w / 6 + 11)), h - 22, -d + 22).material($Fronts)); }
for x in [-1, 1] { o.push(bx(x * (w / 2 - 260) - 15, -d + 40, 0, x * (w / 2 - 260) + 15, -40, 110).material($Body)); }
if p.Television {
    let a = p.Screen_Width / 2;
    let v = a * 2 * 0.575;
    o.push(bx(-a, -d / 2 - 16, h + 60, a, -d / 2 + 16, h + 60 + v).material($Screen));
    for x in [-1, 1] { o.push(bx(x * a * 0.6 - 12, -d / 2 - 110, h, x * a * 0.6 + 12, -d / 2 + 110, h + 10).material($Screen)); o.push(bx(x * a * 0.6 - 12, -d / 2 - 8, h + 10, x * a * 0.6 + 12, -d / 2 + 8, h + 70).material($Screen)); }
}
""", "2000: ; 1600 Walnut: Width=1600, Body=Walnut, Fronts=Sage Lacquer, Screen Width=1100; Without Television: Television=no")

family(S, "Glass Cabinet", "Width=900, Depth=400, Height=1900, #Shelves=4, @Frame=Black Steel, @Glass=Clear Glass, @Base=Walnut", """
o.push(bx(-w / 2, -d, 0, w / 2, 0, 420).material($Base));
for x in [-1, 1] { o.push(front(min(0, x * w / 2), 60, max(0, x * w / 2), 420, -d).material($Base)); }
let k = 20;
for x in [-w / 2, w / 2 - k] { for y in [-d, -k] { o.push(bx(x, y, 420, x + k, y + k, h).material($Frame)); } }
for z in [420, h - k] { for y in [-d, -k] { o.push(bx(-w / 2 + k, y, z, w / 2 - k, y + k, z + k).material($Frame)); } for x in [-w / 2, w / 2 - k] { o.push(bx(x, -d + k, z, x + k, -k, z + k).material($Frame)); } }
o.push(bx(-w / 2 + k, -d + k, h - 12, w / 2 - k, -k, h - 6).material($Glass));
o.push(bx(-10, -d, 440, 10, -d + k, h - k).material($Frame));
for x in [-1, 1] { o.push(bx(min(x * 10, x * (w / 2 - k)), -d + 6, 440, max(x * 10, x * (w / 2 - k)), -d + 12, h - k).material($Glass)); o.push(bx(min(x * (w / 2 - 12), x * (w / 2 - 6)), -d + k, 440, max(x * (w / 2 - 12), x * (w / 2 - 6)), -k, h - k).material($Glass)); }
let n = max(p.Shelves, 1);
for i in 1..n { let z = 440 + i * (h - 460.0) / n; o.push(bx(-w / 2 + k, -d + k, z, w / 2 - k, -8, z + 8).material($Glass)); }
""", "900: ; 1200 Brass: Width=1200, Frame=Brass")

family(S, "Shoe Cabinet", "Width=800, Depth=180, Height=1050, #Flaps=3, @Body=White Lacquer, @Top=Oak", """
o.push(bx(-w / 2, -d + 20, 80, w / 2, 0, h - 20).material($Body));
o.push(bx(-w / 2, -d - 5, h - 20, w / 2, 0, h).material($Top));
let n = max(p.Flaps, 1);
let e = (h - 104.0) / n;
for i in 0..n { let z = 82 + e * i; o.push(front(-w / 2, z, w / 2, z + e, -d + 20).material($Body)); o.push(bx(-60, -d - 11, z + e - 30, 60, -d + 1, z + e - 14).material($Top)); }
""", "Three Flap: ; Two Flap: Flaps=2, Height=750; Wide Sage: Width=1000, Body=Sage Lacquer")

family(S, "Coat Stand", "Diameter=460, Height=1750, @Wood=Oak", """
let r = p.Diameter / 2;
for i in 0..3 {
    let a = 90 + i * 120;
    // three staves that cross at the waist
    o.push(leg([r * cosd(a), r * sind(a), 0], [(r - 20) * cosd(a + 160), (r - 20) * sind(a + 160), h], 13, 13));
    o.push(rod([[r * 0.68 * cosd(a + 160), r * 0.68 * sind(a + 160), h - 190], [r * 0.95 * cosd(a + 200), r * 0.95 * sind(a + 200), h - 130]], 9));
}
o.push(cyl(0, 0, 55, h * 0.47, h * 0.47 + 22));
o = mt(o, $Wood);
""", "Oak: ; Black: Wood=Black Ash")

family(S, "Peg Rail and Bench", "Width=1200, Depth=380, Height=1700, @Wood=Oak, @Pegs=Black Steel", """
o.push(bx(-w / 2, -22, h - 160, w / 2, 0, h).material($Wood));
o.push(bx(-w / 2, -200, h, w / 2, 0, h + 22).material($Wood));
let n = max(floor(w / 170.0).to_int(), 2);
for i in 0..n { let x = -w / 2 + (i + 0.5) * w / n; o.push(rod([[x, -22, h - 95], [x, -95, h - 75]], 10).material($Pegs)); }
o.push(bx(-w / 2, -d, 420, w / 2, 0, 450).material($Wood));
for x in [-1, 1] { o.push(bx(min(x * w / 2, x * (w / 2 - 30)), -d + 10, 0, max(x * w / 2, x * (w / 2 - 30)), 0, 420).material($Wood)); }
o.push(bx(-w / 2 + 30, -d + 20, 130, w / 2 - 30, -10, 150).material($Wood));
""", "1200: ; 1600 Walnut: Width=1600, Wood=Walnut", symbols=[high("-Width / 2", -200, "Width / 2", 0)])

family(S, "Floating Shelves", "Width=900, Depth=220, Bottom Height=1200, Spacing=350, #Shelves=3, @Wood=Oak", """
let n = max(p.Shelves, 1);
for i in 0..n { let z = p.Bottom_Height + p.Spacing * i; let s = if i % 2 == 0 { 0 } else { 60 }; o.push(rbox(-w / 2 + s, -d, z, w / 2 - s, 0, z + 34, 14)); }
o = mt(o, $Wood);
""", "Three 900: ; One 1200: Width=1200, Shelves=1; Four 600 White: Width=600, Shelves=4, Wood=White Lacquer", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0)])

# Office
family(O, "Writing Desk", "Width=1400, Depth=700, Height=750, #Drawers=2, @Wood=Oak, @Legs=Oak, @Handles=Brass", """
for l in legs(w, d, h - 120, 55, 30, 13, 21) { o.push(l.material($Legs)); }
o.push(bx(-w / 2 + 40, -d + 40, h - 120, w / 2 - 40, -20, h - 25).material($Wood));
o.push(rbox(-w / 2, -d, h - 25, w / 2, 0, h, 25).material($Wood));
let n = max(p.Drawers, 1);
let e = (w - 84.0) / n;
for i in 0..n { let x = -w / 2 + 42 + e * i; o.push(front(x, h - 118, x + e, h - 28, -d + 40).material($Wood)); o.push(mt(pull(x + e / 2, h - 73, 160, false, -d + 21), $Handles)); }
""", "1400: ; 1200 One Drawer: Width=1200, Depth=600, Drawers=1; 1600 Walnut: Width=1600, Depth=800, Wood=Walnut, Legs=Walnut")

family(O, "Pedestal Desk", "Width=1600, Depth=800, Height=740, ?Pedestal Left=no, @Top=White Lacquer, @Frame=Black Steel, @Pedestal=Sage Lacquer", """
let s = if p.Pedestal_Left { -1 } else { 1 };
o.push(rbox(-w / 2, -d, h - 25, w / 2, 0, h, 10).material($Top));
let x = -s * (w / 2 - 50);
o.push(slab(rect(-d / 2 + 20, 0, d / 2 - 20, h - 25).hole(rect(-d / 2 + 60, 40, d / 2 - 60, h - 65)), -20, 20).rotate_z(90).move(x, -d / 2, 0).material($Frame));
let a = min(s * (w / 2 - 20), s * (w / 2 - 440));
o.push(bx(a, -d + 60, 40, a + 420, -30, h - 25).material($Pedestal));
let z = [40.0, h * 0.42, h * 0.68, h - 25.0];
for i in 0..3 { o.push(front(a, z[i], a + 420, z[i + 1], -d + 60).material($Pedestal)); o.push(mt(pull(a + 210, z[i + 1] - 50, 180, false, -d + 41), $Frame)); }
o.push(bx(min(x, a), -60, h - 330, max(x, a), -42, h - 60).material($Frame));
""", "1600: ; 1400 Pedestal Left: Width=1400, Depth=700, Pedestal Left=yes; 1800 Oak: Width=1800, Top=Oak, Pedestal=White Lacquer")

family(O, "Sit-Stand Desk", "Width=1600, Depth=800, Height=740, @Top=Birch, @Frame=White Steel", """
o.push(rbox(-w / 2, -d, h - 25, w / 2, 0, h, 50).material($Top));
for x in [-1, 1] {
    let a = x * (w / 2 - 300);
    o.push(rbox(a - 40, -d + 60, 0, a + 40, -60, 28, 20).material($Frame));
    o.push(bx(a - 38, -d / 2 - 30, 28, a + 38, -d / 2 + 30, min(h - 60, 620)).material($Frame));
    if h > 690 { o.push(bx(a - 32, -d / 2 - 24, 620, a + 32, -d / 2 + 24, h - 60).material($Frame)); }
    o.push(bx(a - 35, -d + 110, h - 60, a + 35, -110, h - 25).material($Frame));
}
o.push(bx(-w / 2 + 335, -d / 2 - 35, h - 60, w / 2 - 335, -d / 2 + 35, h - 30).material($Frame));
o.push(rbox(w / 2 - 260, -d - 6, h - 42, w / 2 - 150, -d + 40, h - 26, 8).material("Black Steel"));
""", "Sitting: ; Standing: Height=1150; Sitting 1400 Black: Width=1400, Depth=700, Top=Black Ash, Frame=Black Steel")

family(O, "Corner Desk", "Width=1800, Length=1600, Depth=700, Height=740, @Top=Oak, @Frame=Black Steel", """
let l = max(p.Length, d + 200);
let x1 = w / 2;
o.push(rbox(-x1, -d, h - 28, x1, 0, h, 12).material($Top));
o.push(rbox(x1 - d, -l, h - 28, x1, -d, h, 12).material($Top));
for q in [[-x1 + 40, -40], [-x1 + 40, -d + 40], [x1 - 40, -40], [x1 - 40, -l + 40], [x1 - d + 40, -l + 40]] { o.push(bx(q[0] - 20, q[1] - 20, 0, q[0] + 20, q[1] + 20, h - 28).material($Frame)); }
o.push(bx(-x1 + 60, -52, h - 68, x1 - 60, -28, h - 28).material($Frame));
o.push(bx(x1 - 52, -l + 60, h - 68, x1 - 28, -60, h - 28).material($Frame));
""", "1800 x 1600: ; 1600 x 1400 White: Width=1600, Length=1400, Top=White Lacquer")

family(O, "Workstation Bench", "Desk Width=1600, Desk Depth=800, Height=740, Screen Height=400, #Places Along=2, ?Computers=yes, @Tops=White Lacquer, @Frame=Black Steel, @Screens=Moss Fabric", """
// two rows, back to back, about a run of screens
let e = p.Desk_Width;
let k = p.Desk_Depth;
let n = max(p.Places_Along, 1);
let w = n * e;
for i in 0..n { for s in [-1, 1] {
    let x = -w / 2 + e * i;
    o.push(bx(x + 3, min(s * 20, s * (20 + k)), h - 25, x + e - 3, max(s * 20, s * (20 + k)), h).material($Tops));
    if p.Computers {
        let c = x + e / 2;
        let q = [bx(-270, 190, h + 120, 270, 215, h + 440).material("Screen"), bx(-22, 170, h, 22, 190, h + 300).material("Black Steel"), rbox(-110, 130, h, 110, 280, h + 12, 20).material("Black Steel"), rbox(-210, 440, h, 210, 570, h + 18, 8).material("Black Steel"), rbox(250, 460, h, 310, 565, h + 30, 25).material("Black Steel")];
        o.push(mv(rz(q, if s == 1 { 0 } else { 180 }), c, 0, 0));
    }
} o.push(rbox(-w / 2 + e * i + 20, -15, h - 200, -w / 2 + e * (i + 1) - 20, 15, h + p.Screen_Height, 10).material($Screens)); }
for i in 0..=n { let x = min(max(-w / 2 + e * i, -w / 2 + 40), w / 2 - 40);
    for s in [-1, 1] { o.push(bx(x - 25, s * (k - 40) - 25, 0, x + 25, s * (k - 40) + 25, h - 25).material($Frame)); }
    o.push(bx(x - 20, -k + 65, h - 65, x + 20, k - 65, h - 25).material($Frame)); }
""", "Four Places: ; Two Places: Places Along=1; Six Places: Places Along=3; Eight Places 1400: Places Along=4, Desk Width=1400, Screens=Charcoal Fabric")

family(O, "Boardroom Table", "Length=3200, Width=1200, Height=740, Chair Spacing=720, ?Chairs=yes, @Top=Walnut, @Base=Black Steel, @Upholstery=Charcoal Fabric", """
fn seat(m, f) {
    let q = [cush(-250, -500, 420, 250, 0, 480, 25).material(m), cush(-240, -545, 460, 240, -480, 860, 28).material(m), cyl(0, -250, 25, 40, 420).material(f)];
    for i in 0..4 { q.push(rod([[0, -250, 60], [260 * cosd(45 + 90 * i), -250 + 260 * sind(45 + 90 * i), 14]], 14).material(f)); }
    q
}
let l = p.Length;
// a boat-shaped top, its long sides bowed
let a = [];
let b = [];
for i in 0..=12 { let k = i / 6.0 - 1; a.push([l / 2 * k, -w / 2 + (w * 0.11) * k * k]); b.push([l / 2 * k, w / 2 - (w * 0.11) * k * k]); }
b.reverse();
o.push(extrude(polygon(a + b), h - 32, h).material($Top));
let feet = max(floor(l / 1700.0).to_int() + 1, 2);
for i in 0..feet { let x = -l / 2 + 600 + i * (l - 1200.0) / (feet - 1); o.push(rbox(x - 45, -w / 2 + 330, 0, x + 45, w / 2 - 330, h - 32, 40).material($Base)); }
if p.Chairs {
    let n = floor((l - 500) / max(p.Chair_Spacing, 560.0)).to_int();
    for i in 0..n { let x = (i - (n - 1) / 2.0) * max(p.Chair_Spacing, 560.0); let nip = w * 0.11 * (2 * x / l) * (2 * x / l);
        o.push(mv(seat($Upholstery, $Base), x, -w / 2 + 130 + nip, 0)); o.push(mv(rz(seat($Upholstery, $Base), 180), x, w / 2 - 130 - nip, 0)); }
    o.push(mv(rz(seat($Upholstery, $Base), -90), -l / 2 + 130, 0, 0));
    o.push(mv(rz(seat($Upholstery, $Base), 90), l / 2 - 130, 0, 0));
}
""", "Ten Seats 3200: ; Six Seats 2000: Length=2000; Fourteen Seats 4600: Length=4600, Width=1400; Table Only 3200: Chairs=no")

family(O, "Reception Desk", "Width=2400, Depth=900, Height=1100, Desk Height=740, @Front=Oak, @Top=Pale Stone, @Plinth=Black Steel", """
let k = p.Desk_Height;
o.push(bx(-w / 2 + 40, -d + 60, 0, w / 2 - 40, -d + 200, 90).material($Plinth));
// a front of upright battens
let n = floor(w / 60.0).to_int();
let e = w * 1.0 / n;
for i in 0..n { o.push(bx(-w / 2 + e * i + 6, -d + 10, 90, -w / 2 + e * (i + 1) - 6, -d + 40, h - 40).material($Front)); }
o.push(bx(-w / 2, -d + 40, 90, w / 2, -d + 65, h - 40).material($Front));
o.push(rbox(-w / 2 - 20, -d - 20, h - 40, w / 2 + 20, -d + 300, h, 20).material($Top));
o.push(bx(-w / 2 + 30, -d + 65, k - 30, w / 2 - 30, 0, k).material($Top));
for x in [-w / 2, w / 2 - 30] { o.push(bx(x, -d + 65, 0, x + 30, 0, k).material($Front)); }
""", "2400: ; 1800: Width=1800; 3200 Dark: Width=3200, Front=Black Ash, Top=Dark Stone")

family(O, "Filing Cabinet", "Width=420, Depth=620, Height=1320, #Drawers=4, @Body=White Steel, @Handles=Black Steel", """
o.push(bx(-w / 2, -d + 20, 0, w / 2, 0, h).material($Body));
let n = max(p.Drawers, 1);
let e = (h - 40.0) / n;
for i in 0..n { let z = 30 + e * i; o.push(front(-w / 2 + 4, z, w / 2 - 4, z + e, -d + 20).material($Body)); o.push(bx(-70, -d - 12, z + e - 85, 70, -d + 1, z + e - 65).material($Handles)); o.push(bx(-40, -d - 2, z + e - 55, 40, -d + 1, z + e - 30).material($Handles)); }
""", "Four Drawer: ; Two Drawer: Height=700, Drawers=2; Lateral Three Drawer Sage: Width=900, Depth=470, Height=1050, Drawers=3, Body=Sage Lacquer")

family(O, "Locker Bank", "Locker Width=300, Depth=500, Height=1800, #Columns=4, #Rows=2, @Body=White Steel, @Doors=Ink Blue Lacquer, @Handles=Brushed Steel", """
let e = p.Locker_Width;
let n = max(p.Columns, 1);
let m = max(p.Rows, 1);
let w = e * n;
o.push(bx(-w / 2, -d + 40, 0, w / 2, 0, 100).material($Handles));
o.push(bx(-w / 2, -d + 20, 100, w / 2, 0, h).material($Body));
let z = (h - 104.0) / m;
for i in 0..n { for j in 0..m {
    let x = -w / 2 + e * i;
    let b = 102 + z * j;
    o.push(front(x + 4, b, x + e - 4, b + z, -d + 20).material($Doors));
    for k in 0..3 { o.push(bx(x + e / 2 - 50, -d - 2, b + z - 60 - k * 18, x + e / 2 + 50, -d + 1, b + z - 53 - k * 18).material($Handles)); }
    o.push(cyl(0, 0, 14, 0, 16).rotate_x(90).move(x + e - 40, -d + 1, b + z / 2).material($Handles));
} }
""", "4 x 2: ; 3 x 1: Columns=3, Rows=1; 4 x 4: Rows=4; 6 x 3 Clay: Columns=6, Rows=3, Doors=Clay Lacquer")

family(O, "Whiteboard", "Width=1800, Height=1200, Bottom Height=850, @Board=White Lacquer, @Frame=Brushed Steel", """
let b = p.Bottom_Height;
o.push(ring(-w / 2, b, w / 2, b + h, 18, -22, 0).material($Frame));
o.push(bx(-w / 2 + 18, -15, b + 18, w / 2 - 18, 0, b + h - 18).material($Board));
o.push(bx(-w / 4, -85, b - 8, w / 4, -20, b + 4).material($Frame));
""", "1800 x 1200: ; 1200 x 900: Width=1200, Height=900; 2400 x 1200: Width=2400")

family(O, "Mobile Screen", "Width=1600, Height=1600, @Fabric=Moss Fabric, @Frame=Oak", """
o.push(rbox(-w / 2, -22, 120, w / 2, 22, h, 20).material($Fabric));
for x in [-1, 1] { o.push(rbox(x * (w / 2 - 180) - 25, -230, 45, x * (w / 2 - 180) + 25, 230, 85, 20).material($Frame)); o.push(bx(x * (w / 2 - 180) - 20, -20, 85, x * (w / 2 - 180) + 20, 20, 120).material($Frame)); for y in [-200, 200] { o.push(cyl(0, 0, 22, -14, 14).rotate_y(90).move(x * (w / 2 - 180), y, 22).material("Rubber")); } }
""", "1600: ; 1200 Rust: Width=1200, Fabric=Rust Fabric; High 1600: Height=1900")

family(O, "Copier", "Width=620, Depth=700, Height=1150, @Body=White Steel, @Trays=Cast Iron", """
o.push(bx(-w / 2, -d + 40, 0, w / 2, 0, h - 330).material($Body));
for i in 0..3 { let z = 60 + i * (h - 430) / 3.0; o.push(front(-w / 2 + 10, z, w / 2 - 10, z + (h - 430) / 3.0, -d + 40).material(if i == 2 { $Trays } else { $Body })); o.push(bx(-60, -d + 12, z + 60, 60, -d + 21, z + 85).material($Trays)); }
o.push(bx(-w / 2, -d + 40, h - 330, -w / 2 + 90, 0, h - 160).material($Body));
o.push(bx(-w / 2 + 90, -60, h - 330, w / 2, 0, h - 160).material($Trays));
o.push(bx(-w / 2 - 10, -d + 20, h - 160, w / 2 + 10, 0, h - 90).material($Body));
o.push(rbox(-w / 2, -d + 60, h - 90, w / 2, -10, h, 25).material($Trays));
o.push(slab(rect(-130, 0, 130, 130), 0, 20).rotate_x(-55).move(w / 2 - 150, -d + 25, h - 130).material("Screen"));
""", "Floor Standing: ")
