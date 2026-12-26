"""Lighting, building services, decor, leisure and outdoor."""
from kit import arc, family, high, line

L, H, D, S, G, V = "Lighting", "Heating and Services", "Decor", "Leisure", "Outdoor", "Vehicles"


def over(r=None, x=None, y=None):
    """A ceiling light hangs over a plan's cut: its outline, dashed, and a cross in it."""
    o = {"style": "Overhead Lines"}
    if r:
        k = f"({r}) * 0.7071"
        return dict(category="lighting", symbols=[arc(0, 0, r, 0, 360, **o), line((f"-{k}", f"-{k}"), (k, k), **o), line((f"-{k}", k), (k, f"-{k}"), **o)])
    a, b = f"({x})", f"({y})"
    return dict(category="lighting", symbols=[line((f"-{a}", f"-{b}"), (a, f"-{b}"), (a, b), (f"-{a}", b), (f"-{a}", f"-{b}"), **o),
                                              line((f"-{a}", f"-{b}"), (a, b), **o), line((f"-{a}", b), (a, f"-{b}"), **o)])



family(L, "Dome Pendant", "Diameter=450, Ceiling Height=2600, Bottom Height=1750, @Shade=Sage Lacquer, @Fitting=Brass", """
let r = p.Diameter / 2;
let b = p.Bottom_Height;
let c = max(p.Ceiling_Height, b + r + 60);
o.push(lathe([[r, b], [r * 0.93, b + r * 0.36], [r * 0.72, b + r * 0.64], [r * 0.4, b + r * 0.82], [35, b + r * 0.88], [32, b + r * 0.86], [r * 0.38, b + r * 0.80], [r * 0.70, b + r * 0.61], [r * 0.91, b + r * 0.34], [r - 6, b]]).material($Shade));
o.push(lathe([[26, b + r * 0.35], [48, b + r * 0.45], [40, b + r * 0.6], [20, b + r * 0.7], [20, b + r * 0.86]]).material("Opal Glass"));
o.push(cyl(0, 0, 24, b + r * 0.86, b + r * 1.05).material($Fitting));
o.push(cyl(0, 0, 4, b + r * 1.05, c - 25).material("Black Steel"));
o.push(cyl(0, 0, 55, c - 25, c).material($Fitting));
""", "450 Sage: ; 600 Clay: Diameter=600, Shade=Clay Lacquer; 300 Black: Diameter=300, Shade=Black Steel", **over(r="Diameter / 2"))

family(L, "Globe Cluster", "Width=700, Ceiling Height=2600, Bottom Height=1700, #Globes=5, @Glass=Opal Glass, @Metal=Brass", """
let c = max(p.Ceiling_Height, p.Bottom_Height + 700);
let n = max(p.Globes, 1);
o.push(cyl(0, 0, 130, c - 30, c).material($Metal));
for i in 0..n {
    let a = i * 137.5;
    let e = (w / 2 - 80) * sqrt((i + 0.3) / n);
    let r = 60 + (i * 7 % 4) * 14;
    let z = p.Bottom_Height + r + (i * 5 % 7) * 70;
    let ring = []; for j in 1..12 { ring.push([r * sind(j * 15.0), z - r * cosd(j * 15.0)]); }
    o.push(lathe(ring).move(e * cosd(a), e * sind(a), 0).material($Glass));
    o.push(cyl(e * cosd(a), e * sind(a), 16, z + r - 8, z + r + 40).material($Metal));
    o.push(rod([[e * cosd(a), e * sind(a), z + r + 40], [e * cosd(a) * 0.98, e * sind(a) * 0.98, c - 200], [90 * cosd(a), 90 * sind(a), c - 28]], 3).material("Black Steel"));
}
""", "Five: ; Nine: Width=1000, Globes=9; Three: Width=450, Globes=3", **over(r="Width / 2"))

family(L, "Ring Chandelier", "Diameter=900, Ceiling Height=2800, Bottom Height=1900, #Candles=10, @Metal=Black Steel", """
let r = p.Diameter / 2;
let b = p.Bottom_Height;
let c = max(p.Ceiling_Height, b + 500);
let q = [];
for i in 0..=30 { q.push([r * cosd(i * 12), r * sind(i * 12), b + 25]); }
o.push(sweep(rect(-9, -25, 9, 25), q).material($Metal));
let n = max(p.Candles, 3);
for i in 0..n { let a = i * 360.0 / n; o.push(cyl(r * cosd(a), r * sind(a), 30, b + 50, b + 58).material($Metal)); o.push(cyl(r * cosd(a), r * sind(a), 12, b + 58, b + 150).material("White Lacquer")); o.push(lathe([[8, 0], [17, 22], [4, 62]]).move(r * cosd(a), r * sind(a), b + 150).material("Opal Glass")); }
for i in 0..3 { let a = i * 120 + 15; o.push(rod([[r * cosd(a), r * sind(a), b + 40], [0, 0, c - 260]], 4).material($Metal)); }
o.push(cyl(0, 0, 14, c - 280, c - 30).material($Metal));
o.push(cyl(0, 0, 65, c - 30, c).material($Metal));
""", "900: ; 1200 Brass: Diameter=1200, Candles=14, Metal=Brass", **over(r="Diameter / 2"))

family(L, "Linear Pendant", "Length=1500, Ceiling Height=2600, Bottom Height=1800, @Body=Oak, @Diffuser=Opal Glass", """
let l = p.Length / 2;
let b = p.Bottom_Height;
let c = max(p.Ceiling_Height, b + 200);
o.push(rbox(-l, -28, b + 12, l, 28, b + 70, 10).material($Body));
o.push(bx(-l + 20, -20, b, l - 20, 20, b + 12).material($Diffuser));
for x in [-1, 1] { o.push(cyl(x * l * 0.7, 0, 2, b + 70, c - 20).material("Black Steel")); o.push(cyl(x * l * 0.7, 0, 40, c - 20, c).material("Black Steel")); }
""", "1500 Oak: ; 1200 Black: Length=1200, Body=Black Steel; 2000 Walnut: Length=2000, Body=Walnut", **over(x="Length / 2", y=30))

family(L, "Ceiling Disc", "Diameter=400, Ceiling Height=2600, @Rim=Oak, @Diffuser=Opal Glass", """
let r = p.Diameter / 2;
let c = p.Ceiling_Height;
o.push(lathe([[r * 0.5, c - 80], [r * 0.85, c - 74], [r - 14, c - 60], [r - 14, c - 10]]).material($Diffuser));
o.push(extrude(ngon(r, 32).hole(ngon(r - 13, 32)), c - 62, c).material($Rim));
o.push(cyl(0, 0, r * 0.4, c - 10, c).material($Rim));
""", "400: ; 600: Diameter=600; 300 White: Diameter=300, Rim=White Lacquer", **over(r="Diameter / 2"))

family(L, "Track Spotlights", "Length=1500, Ceiling Height=2600, #Spots=4, @Metal=Black Steel", """
let l = p.Length / 2;
let c = p.Ceiling_Height;
o.push(bx(-l, -18, c - 30, l, 18, c).material($Metal));
let n = max(p.Spots, 1);
for i in 0..n { let x = -l + (i + 0.5) * 2 * l / n; let s = if i % 2 == 0 { 1 } else { -1 };
    o.push(cyl(x, 0, 10, c - 85, c - 30).material($Metal));
    o.push(cyl(0, 0, 38, -130, 30).rotate_x(-35 * s).move(x, 0, c - 105).material($Metal));
    o.push(cyl(0, 0, 32, -133, -130).rotate_x(-35 * s).move(x, 0, c - 105).material("Opal Glass")); }
""", "Four: ; Three White: Length=1000, Spots=3, Metal=White Steel; Six: Length=2400, Spots=6", **over(x="Length / 2", y=40))

family(L, "Recessed Downlight", "Diameter=110, Ceiling Height=2600, @Rim=White Steel", """
let r = p.Diameter / 2;
let c = p.Ceiling_Height;
o.push(extrude(ngon(r, 28).hole(ngon(r - 14, 28)), c - 5, c).material($Rim));
o.push(cyl(0, 0, r - 14, c, c + 4).material("Opal Glass"));
o.push(cyl(0, 0, r - 8, c + 4, c + 85).material($Rim));
""", "110: ; 75 Brass: Diameter=75, Rim=Brass; 200: Diameter=200", **over(r="Diameter / 2"))

family(L, "Office Panel Light", "Width=600, Depth=600, Ceiling Height=2700, @Frame=White Steel", """
let c = p.Ceiling_Height;
o.push(extrude(rect(-w / 2, -d / 2, w / 2, d / 2).hole(rect(-w / 2 + 14, -d / 2 + 14, w / 2 - 14, d / 2 - 14)), c - 6, c + 10).material($Frame));
o.push(bx(-w / 2 + 14, -d / 2 + 14, c - 2, w / 2 - 14, d / 2 - 14, c + 6).material("Opal Glass"));
""", "600 x 600: ; 1200 x 300: Width=1200, Depth=300; 1200 x 600: Width=1200", **over(x="Width / 2", y="Depth / 2"))

family(L, "Tripod Floor Lamp", "Height=1550, Shade Diameter=450, @Legs=Oak, @Shade=Linen", """
let r = p.Shade_Diameter / 2;
let z = h - 300;
for i in 0..3 { let a = 90 + i * 120; o.push(leg([280 * cosd(a), 280 * sind(a), 0], [22 * cosd(a), 22 * sind(a), z - 40], 10, 14).material($Legs)); }
o.push(cyl(0, 0, 38, z - 50, z - 15).material("Brass"));
o.push(cyl(0, 0, 9, z - 15, z + 60).material("Brass"));
o.push(lathe([[r, z], [r * 0.82, h], [r * 0.82 - 4, h], [r - 4, z]]).move(0, 0, 0).material($Shade));
""", "Oak: ; Black: Legs=Black Ash, Shade=Charcoal Fabric", category="lighting")

family(L, "Arc Floor Lamp", "Reach=1300, Height=2050, @Metal=Brass, @Base=Dark Stone, @Shade=Black Steel", """
let e = p.Reach;
o.push(rbox(-160, -160, 0, 160, 160, 60, 30).material($Base));
let q = [[0, 0, 60], [0, 0, h * 0.55]];
for i in 1..=12 { let a = 180 - i * 13.5; q.push([e / 2 + e / 2 * cosd(a), 0, h * 0.55 + (h * 0.45 - 12) * sind(a)]); }
o.push(rod(q, 11).material($Metal));
let last = q[q.len() - 1];
o.push(lathe([[150, last[2] - 190], [140, last[2] - 110], [90, last[2] - 45], [14, last[2] + 4], [10, last[2] - 6], [86, last[2] - 52], [135, last[2] - 112], [145, last[2] - 190]]).move(last[0], 0, 0).material($Shade));
o.push(cyl(last[0], 0, 45, last[2] - 170, last[2] - 90).material("Opal Glass"));
""", "Brass: ; Steel and White: Metal=Brushed Steel, Shade=White Lacquer, Base=Pale Stone", category="lighting")

family(L, "Table Lamp", "Height=520, Shade Diameter=340, Table Height=740, @Base=Clay Lacquer, @Shade=Linen", """
let z = p.Table_Height;
let r = p.Shade_Diameter / 2;
o.push(lathe([[55, z], [92, z + 35], [98, z + 90], [70, z + 160], [24, z + 205], [18, z + 235]]).material($Base));
o.push(cyl(0, 0, 6, z + 235, z + h - 60).material("Brass"));
o.push(lathe([[r, z + h - 230], [r * 0.7, z + h], [r * 0.7 - 4, z + h], [r - 4, z + h - 230]]).material($Shade));
""", "Clay: ; Ink: Base=Ink Blue Lacquer; Bedside: Height=400, Shade Diameter=260, Table Height=520, Base=Sage Lacquer", category="lighting")

family(L, "Desk Lamp", "Height=480, Table Height=740, @Metal=Black Steel", """
let z = p.Table_Height;
o.push(lathe([[80, z], [80, z + 14], [20, z + 22]]).material($Metal));
o.push(rod([[0, 0, z + 20], [-110, 0, z + h * 0.55], [130, 0, z + h]], 7).material($Metal));
o.push(cyl(-110, 0, 15, z + h * 0.55 - 12, z + h * 0.55 + 12).material("Brass"));
o.push(lathe([[72, -95], [60, -40], [28, 0], [18, 25], [10, 20], [24, -4], [55, -44], [68, -95]]).rotate_y(-28).move(140, 0, z + h).material($Metal));
""", "Black: ; Sage: Metal=Sage Lacquer", category="lighting")

family(L, "Half-Moon Wall Light", "Width=260, Mounting Height=1800, @Shade=White Lacquer", """
let r = w / 2;
let z = p.Mounting_Height;
let at = |e, z| { let q = []; for i in 0..=12 { q.push([-e * cosd(180 - i * 15.0), -e * 0.75 * sind(i * 15.0), z]); } q };
let up = |e, z| { let q = at.call(e, z); q.reverse(); q };
o.push(stack([up.call(r * 0.45, z - r * 0.55), up.call(r * 0.8, z - r * 0.3), up.call(r, z + r * 0.2), up.call(r - 8, z + r * 0.2), up.call(r * 0.5, z - r * 0.35)]).material($Shade));
o.push(cyl(0, -35, 25, z - r * 0.3, z + 10).material("Opal Glass"));
""", "White: ; Clay: Shade=Clay Lacquer; Large Stone: Width=380, Shade=Pale Stone", category="lighting", symbols=[arc(0, 0, "Width / 2", 180, 360, style="Overhead Lines"), line(("-Width / 2", 0), ("Width / 2", 0), style="Overhead Lines")])

family(L, "Double Globe Wall Light", "Height=380, Mounting Height=1750, @Metal=Brass, @Glass=Opal Glass", """
let z = p.Mounting_Height;
o.push(cyl(0, 0, 45, 0, 16).rotate_x(90).move(0, 0, z).material($Metal));
o.push(rod([[0, -10, z], [0, -110, z]], 8).material($Metal));
o.push(cyl(0, -110, 8, z - h / 2 + 90, z + h / 2 - 90).material($Metal));
for s in [-1, 1] { let q = []; for i in 1..12 { q.push([58 * sind(i * 15.0), -58 * cosd(i * 15.0)]); } o.push(lathe(q).move(0, -110, z + s * (h / 2 - 50)).material($Glass)); }
""", "Brass: ; Black: Metal=Black Steel", category="lighting", symbols=[arc(0, -110, 58, 0, 360, style="Overhead Lines"), high(-45, -16, 45, 0)])

# Heating and services
family(H, "Panel Radiator", "Width=1000, Height=600, Depth=100, Bottom Height=120, @Metal=White Steel", """
let b = p.Bottom_Height;
o.push(bx(-w / 2, -d, b, w / 2, -d + 12, b + h));
o.push(bx(-w / 2, -45, b, w / 2, -33, b + h));
let n = floor(w / 50.0).to_int();
for i in 0..n { let x = -w / 2 + (i + 0.5) * w / n; o.push(bx(x - 14, -d - 6, b + 35, x + 14, -d, b + h - 35)); }
o.push(bx(-w / 2, -d + 12, b + h - 10, w / 2, -45, b + h));
for x in [-1, 1] { o.push(cyl(x * (w / 2 - 25), -60, 8, 0, b)); }
o = mt(o, $Metal);
o.push(cyl(0, 0, 22, 0, 70).rotate_y(90).move(w / 2, -60, b + h - 45).material("White Lacquer"));
""", "1000 x 600: ; 600 x 600: Width=600; 1600 x 400: Width=1600, Height=400; 500 x 1800: Width=500, Height=1800")

family(H, "Column Radiator", "Height=650, Section Width=55, #Sections=12, Depth=140, @Metal=Cast Iron", """
let e = p.Section_Width;
let n = max(p.Sections, 2);
let w = e * n;
for i in 0..n {
    let x = -w / 2 + e * (i + 0.5);
    for y in [-40, -40 - d / 2, -40 - d] { o.push(cyl(x, y, e * 0.33, 95, h - 30)); }
    for z in [75, h - 60] { o.push(cush(x - e * 0.44, -40 - d - e * 0.4, z, x + e * 0.44, -40 + e * 0.4, z + 60, 15)); }
}
for x in [-w / 2 + e / 2, w / 2 - e / 2] { for y in [-40, -40 - d] { o.push(leg([x, y, 0], [x, y, 80], 20, 14)); } }
o = mt(o, $Metal);
""", "Twelve Sections: ; Eight Sections: Sections=8; Low Sixteen White: Sections=16, Height=450, Metal=White Steel")

family(H, "Wall Boiler", "Width=440, Depth=340, Height=740, Bottom Height=1200, @Casing=White Lacquer", """
let b = p.Bottom_Height;
o.push(cush(-w / 2, -d, b, w / 2, 0, b + h, 14).material($Casing));
o.push(bx(-w / 2 + 40, -d - 3, b + 60, w / 2 - 40, -d + 3, b + 150).material("Screen"));
o.push(cyl(0, -d / 2, 50, b + h, b + h + 180).material("White Steel"));
for i in 0..5 { o.push(cyl(-130 + i * 65, -90, if i == 2 { 14 } else { 10 }, b - 200, b).material("Brushed Steel")); }
""", "Combi: ; Large: Width=600, Height=900")

family(H, "Hot Water Cylinder", "Diameter=560, Height=1600, @Casing=White Lacquer", """
let r = p.Diameter / 2;
for i in 0..3 { let a = 30 + i * 120; o.push(cyl((r - 60) * cosd(a), (r - 60) * sind(a), 25, 0, 60).material("Rubber")); }
o.push(lathe([[r - 30, 60], [r, 90], [r, h - 60], [r - 70, h - 15], [r * 0.3, h]]).material($Casing));
o.push(bx(-90, -r - 18, h * 0.32, 90, -r + 40, h * 0.46).material("Screen"));
for q in [[-60, 0], [60, 0], [0, 70]] { o.push(cyl(q[0], q[1], 14, h - 30, h + 90).material("Brushed Steel")); }
""", "200 Litre: ; 300 Litre: Diameter=650, Height=1850; 100 Litre: Diameter=480, Height=1050")

family(H, "Wall Air Conditioner", "Width=850, Depth=210, Height=290, Mounting Height=2150, @Body=White Lacquer", """
let b = p.Mounting_Height;
o.push(extrude(polygon([[0, 0], [0, h], [-d * 0.8, h], [-d, h - 45], [-d, h * 0.35], [-d * 0.7, 0]].map(|q| [q[0], q[1]])), w).rotate_x(90).rotate_z(90).move(-w / 2, 0, b).material($Body));
o.push(sweep(rect(-w / 2 + 35, -4, w / 2 - 35, 4), [[0, -d * 0.98, b + h * 0.30], [0, -d * 0.72, b - 2]]).material("White Steel"));
o.push(bx(w / 2 - 130, -d - 2, b + h * 0.6, w / 2 - 60, -d + 2, b + h * 0.6 + 20).material("Screen"));
""", "850: ; 1100: Width=1100, Height=320", category="furniture", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0)])

family(H, "Heat Pump Outdoor Unit", "Width=950, Depth=370, Height=800, @Casing=White Steel", """
for x in [-1, 1] { o.push(bx(x * (w / 2 - 150) - 30, -d - 20, 0, x * (w / 2 - 150) + 30, 20, 60).material("Rubber")); }
o.push(rbox(-w / 2, -d, 60, w / 2, 0, h, 18).material($Casing));
let n = 1;
let e = h - 60.0;
let r = min(e / 2 - 40, w * 0.32);
for i in 0..n { let z = 60 + e * (i + 0.5); let x = -w / 2 + r + 60;
    o.push(cyl(0, 0, r, 0, 6).rotate_x(90).move(x, -d, z).material("Screen"));
    for k in 1..5 { o.push(extrude(ngon(r * k / 4.0, 28).hole(ngon(r * k / 4.0 - 6, 28)), 8).rotate_x(90).move(x, -d - 6, z).material($Casing)); }
    for a in 0..4 { o.push(bx(-r, 0, -3, r, 6, 3).rotate_y(a * 45).move(x, -d - 14, z).material($Casing)); } }
for i in 0..6 { o.push(bx(w / 2 - 180, -d - 3, 200 + i * 40, w / 2 - 40, -d, 212 + i * 40).material("Cast Iron")); }
""", "Single Fan: ; Compact: Width=800, Depth=300, Height=620")

family(H, "Fire Extinguisher", "Height=560, Mounting Height=600, @Body=Signal Red", """
let z = p.Mounting_Height;
o.push(lathe([[70, z], [80, z + 12], [80, z + h * 0.68], [62, z + h * 0.78], [25, z + h * 0.84], [22, z + h * 0.88]]).move(0, -95, 0).material($Body));
o.push(bx(-14, -170, z + h * 0.92, 14, -75, z + h * 0.94).material("Black Steel"));
o.push(bx(-14, -160, z + h * 0.98, 14, -75, z + h).material("Black Steel"));
o.push(cyl(0, -95, 16, z + h * 0.86, z + h * 0.985).material("Black Steel"));
o.push(rod([[20, -95, z + h * 0.9], [95, -95, z + h * 0.84], [98, -95, z + h * 0.3]], 11).material("Rubber"));
o.push(bx(-34, -178, z + h * 0.25, 34, -160, z + h * 0.5).material("White Lacquer"));
o.push(bx(-30, -20, z + h * 0.3, 30, 0, z + h * 0.75).material("Black Steel"));
""", "6 kg: ; 2 kg: Height=400")

family(H, "Smoke Detector", "Diameter=110, Ceiling Height=2600, @Body=White Lacquer", """
let r = p.Diameter / 2;
let c = p.Ceiling_Height;
o.push(lathe([[r * 0.35, c - 48], [r * 0.7, c - 44], [r * 0.82, c - 22], [r, c - 18], [r, c]]).material($Body));
o.push(cyl(r * 0.45, 0, 4, c - 50, c - 40).material("Signal Red"));
""", "110: ", symbols=over(r="Diameter / 2")["symbols"])

family(H, "Wood Stove", "Width=500, Depth=420, Height=700, Flue Height=2600, ?Flue=yes, @Body=Cast Iron, @Hearth=Dark Stone", """
o.push(rbox(-w / 2 - 200, -d - 350, 0, w / 2 + 200, 0, 20, 10).material($Hearth));
let y = -120;
for x in [-1, 1] { for q in [y - 45, y - d + 45] { o.push(leg([x * (w / 2 - 20), q, 20], [x * (w / 2 - 45), q, 130], 13, 20).material($Body)); } }
o.push(cush(-w / 2, y - d, 130, w / 2, y, h - 25, 22).material($Body));
o.push(rbox(-w / 2 - 15, y - d - 15, h - 25, w / 2 + 15, y + 10, h, 25).material($Body));
o.push(ring(-w / 2 + 50, 220, w / 2 - 50, h - 90, 32, y - d - 16, y - d + 2).material($Body));
o.push(bx(-w / 2 + 82, y - d - 8, 252, w / 2 - 82, y - d - 3, h - 122).material("Flame"));
o.push(cyl(0, 0, 10, 0, 40).rotate_x(90).move(w / 2 - 62, y - d - 16, (h + 130) / 2).material("Brass"));
if p.Flue { o.push(cyl(0, y - d / 2, 75, h, max(p.Flue_Height, h + 100)).material($Body)); o.push(cyl(0, y - d / 2, 90, h, h + 30).material($Body)); }
""", "500: ; 700: Width=700, Height=750; Sage: Body=Sage Lacquer")

family(H, "Classic Fireplace", "Width=1500, Depth=300, Height=1200, Opening Width=800, Opening Height=750, @Surround=Pale Stone, @Lining=Firebrick, @Hearth=Dark Stone, ?Fire=yes", """
let a = p.Opening_Width / 2;
let b = p.Opening_Height;
for s in [-1, 1] {
    o.push(bx(min(s * a, s * (w / 2 - 40)), -d + 60, 40, max(s * a, s * (w / 2 - 40)), 0, h - 60).material($Surround));
    let x = s * (a + (w / 2 - 40 - a) / 2);
    let e = (w / 2 - 40 - a) / 2;
    // fluted pilasters
    o.push(bx(x - e + 10, -d + 25, 40, x + e - 10, -d + 60, 190).material($Surround));
    for i in 0..5 { o.push(cyl(x + (i - 2) * (e * 0.34), -d + 58, e * 0.13, 190, h - 260).material($Surround)); }
    o.push(bx(x - e + 10, -d + 25, h - 260, x + e - 10, -d + 60, h - 60).material($Surround));
}
o.push(bx(-a, -d + 60, b + 40, a, 0, h - 60).material($Surround));
o.push(bx(-w / 2 + 20, -d + 5, h - 90, w / 2 - 20, 0, h - 45).material($Surround));
o.push(bx(-w / 2, -d - 40, h - 45, w / 2, 0, h).material($Surround));
o.push(bx(-a, -20, 40, a, 0, b + 40).material($Lining));
o.push(bx(-w / 2, -d - 350, 0, w / 2, 0, 40).material($Hearth));
if p.Fire {
    for i in 0..5 { o.push(bx(-a * 0.55 + i * a * 0.27, -d + 90, 130, -a * 0.55 + i * a * 0.27 + 14, -60, 145).material("Cast Iron")); }
    for q in [[-70, 0], [30, 14], [-20, 28]] { o.push(cyl(0, 0, 38, -a * 0.5, a * 0.5).rotate_y(90).rotate_z(q[1]).move(0, -d / 2 + q[0] * 0.6, 185 + abs(q[1]) * 2.4).material("Walnut")); }
    for i in 0..5 { o.push(lathe([[30, 0], [44, 60], [22, 150 + (i * 3 % 4) * 30], [2, 230 + (i * 3 % 4) * 35]]).move(-a * 0.42 + i * a * 0.21, -d / 2, 240).material("Flame")); }
}
""", "1500 Stone: ; 1300 White: Width=1300, Opening Width=650, Opening Height=700, Surround=White Lacquer; 1800 Dark: Width=1800, Height=1300, Opening Width=1000, Surround=Dark Stone")

family(H, "Suspended Fireplace", "Diameter=1000, Bottom Height=350, Ceiling Height=2700, @Metal=Black Steel", """
let r = p.Diameter / 2;
let b = p.Bottom_Height;
let c = max(p.Ceiling_Height, b + 1400);
// a hanging drop, open across the front
o.push(lathe([[r * 0.35, b], [r * 0.8, b + 60], [r, b + 210], [r * 0.985, b + 260], [r * 0.93, b + 255], [r * 0.6, b + 200]]).material($Metal));
o.push(mt(wrap(0, 0, r * 0.985, r * 0.985, 20, 35, 145, 7, b + 250, b + 620), $Metal));
o.push(lathe([[r * 0.985, b + 600], [r * 0.93, b + 720], [r * 0.6, b + 860], [r * 0.25, b + 960], [r * 0.2, b + 1000]]).material($Metal));
o.push(cyl(0, 0, r * 0.2, b + 1000, c).material($Metal));
for i in 0..3 { o.push(cyl(0, 0, 40, -r * 0.4, r * 0.4).rotate_y(90).rotate_z(i * 55).move(0, 0, b + 235 + i * 25).material("Walnut")); }
for i in 0..4 { o.push(lathe([[25, 0], [40, 50], [2, 190 + i % 2 * 50]]).move(-120 + i * 80, 0, b + 290).material("Flame")); }
""", "1000: ; 800 White: Diameter=800, Metal=White Steel")

# Decor
family(D, "Potted Leaf Plant", "Height=1100, Pot Diameter=340, @Pot=Terracotta, @Leaves=Leaves", """
let r = p.Pot_Diameter / 2;
let k = r * 1.7;
o.push(lathe([[r * 0.7, 0], [r * 0.95, k - 40], [r, k - 40], [r, k], [r * 0.88, k], [r * 0.85, k - 40]]).material($Pot));
o.push(mt(tuft(22, h - k, 85, 75, k - 45), $Leaves));
""", "1100: ; Small 500: Height=500, Pot Diameter=180, Pot=White Lacquer; Tall 1700: Height=1700, Pot Diameter=420, Pot=Cast Concrete")

family(D, "Indoor Tree", "Height=2200, Pot Diameter=450, @Pot=Cast Concrete, @Leaves=Leaves, @Trunk=Walnut", """
let r = p.Pot_Diameter / 2;
let k = r * 1.6;
o.push(rbox(-r, -r, 0, r, r, k, 30).material($Pot));
o.push(bx(-r + 25, -r + 25, k, r - 25, r - 25, k + 3).material("Walnut"));
o.push(rod([[0, 0, k], [30, 10, k + (h - k) * 0.3], [-15, 0, k + (h - k) * 0.62]], 17).material($Trunk));
let e = (h - k) * 0.38;
o.push(mv(mt(tuft(18, e, 130, 130, 0), $Leaves), -15, 0, k + (h - k) * 0.62));
o.push(mv(mt(tuft(12, e * 0.8, 110, 125, 0), $Leaves), 10, 5, k + (h - k) * 0.42));
""", "2200: ; 1600: Height=1600, Pot Diameter=360, Pot=White Lacquer")

family(D, "Rug", "Length=2400, Width=1700, Border=120, ?Round=no, @Field=Oat Fabric, @Edge=Rust Fabric", """
let l = p.Length / 2;
let b = p.Border;
if p.Round { o.push(cyl(0, 0, l, 0, 10).material($Edge)); o.push(cyl(0, 0, max(l - b, 50), 10, 13).material($Field)); o.push(cyl(0, 0, max(l - 2.2 * b, 30), 13, 15).material($Edge)); o.push(cyl(0, 0, max(l - 2.5 * b, 20), 15, 17).material($Field)); }
else {
    o.push(bx(-l, -w / 2, 0, l, w / 2, 10).material($Edge));
    o.push(bx(-l + b, -w / 2 + b, 10, l - b, w / 2 - b, 13).material($Field));
    o.push(extrude(rect(-l + b * 1.6, -w / 2 + b * 1.6, l - b * 1.6, w / 2 - b * 1.6).hole(rect(-l + b * 1.9, -w / 2 + b * 1.9, l - b * 1.9, w / 2 - b * 1.9)), 13, 14).material($Edge));
}
""", "2400 x 1700: ; 3000 x 2000 Navy: Length=3000, Width=2000, Edge=Navy Fabric; Round 2000: Length=2000, Width=2000, Round=yes; Runner 3000 x 800: Length=3000, Width=800, Border=70, Edge=Moss Fabric")

family(D, "Curtains", "Width=2200, Height=2400, ?Drawn=no, @Fabric=Linen, @Rail=Black Steel", """
o.push(rod([[-w / 2 - 80, -90, h], [w / 2 + 80, -90, h]], 12).material($Rail));
for s in [-1, 1] { o.push(lathe([[8, -22], [24, 0], [8, 22]]).move(0, 0, 0).rotate_y(90).move(s * (w / 2 + 95), -90, h).material($Rail)); o.push(rod([[s * (w / 2 + 30), 0, h], [s * (w / 2 + 30), -90, h]], 7).material($Rail)); }
let part = if p.Drawn { w / 2 - 5 } else { w * 0.2 };
// pleats, each its own fold
let n = max(floor(part / 65.0).to_int(), 3);
for s in [-1, 1] { for i in 0..n { let x = s * (w / 2 - (i + 0.5) * part / n); o.push(stack([el(x, -90 + (i % 2) * 24 - 12, part / n * 0.72, 40, 15), el(x, -90 + (i % 2) * 14 - 7, part / n * 0.62, 26, h - 15)]).material($Fabric)); } }
""", "Open 2200: ; Drawn 2200: Drawn=yes; Open 1500 Moss: Width=1500, Fabric=Moss Fabric")

family(D, "Picture Frame", "Width=700, Height=900, Centre Height=1550, @Frame=Black Ash, @Mount=White Lacquer, @Art=Clay Lacquer, @Accent=Ink Blue Lacquer", """
let z = p.Centre_Height - h / 2;
o.push(ring(-w / 2, z, w / 2, z + h, 22, -28, 0).material($Frame));
o.push(bx(-w / 2 + 22, -12, z + 22, w / 2 - 22, 0, z + h - 22).material($Mount));
// a sun over hills
o.push(cyl(0, 0, w * 0.15, 0, 2).rotate_x(90).move(w * 0.08, -12, z + h * 0.62).material($Art));
o.push(slab(polygon([[-w * 0.32, z + h * 0.18], [w * 0.32, z + h * 0.18], [w * 0.32, z + h * 0.36], [w * 0.10, z + h * 0.47], [-w * 0.12, z + h * 0.34], [-w * 0.32, z + h * 0.42]]), -14, -12).material($Accent));
""", "700 x 900: ; 500 x 700 Oak: Width=500, Height=700, Frame=Oak; Wide 1400 x 800: Width=1400, Height=800", symbols=[high("-Width / 2", -28, "Width / 2", 0)])

family(D, "Wall Clock", "Diameter=350, Centre Height=1900, @Rim=Oak, @Face=White Lacquer", """
let r = p.Diameter / 2;
let z = p.Centre_Height;
o.push(extrude(ngon(r, 36).hole(ngon(r - 16, 36)), 38).rotate_x(90).move(0, 0, z).material($Rim));
o.push(cyl(0, 0, r - 16, 0, 20).rotate_x(90).move(0, 0, z).material($Face));
for i in 0..12 { o.push(bx(-4, -23, r * 0.68, 4, -20, r * 0.82).rotate_y(i * 30).move(0, 0, z).material("Black Steel")); }
o.push(bx(-5, -26, -15, 5, -23, r * 0.45).rotate_y(-55).move(0, 0, z).material("Black Steel"));
o.push(bx(-3, -29, -20, 3, -26, r * 0.7).rotate_y(48).move(0, 0, z).material("Black Steel"));
""", "350: ; 600 Black: Diameter=600, Rim=Black Steel", symbols=[high("-Diameter / 2", -38, "Diameter / 2", 0)])

family(D, "Vase Group", "Height=420, Table Height=0, @First=Clay Lacquer, @Second=Pale Stone, @Third=Ink Blue Lacquer", """
let z = p.Table_Height;
o.push(lathe([[h * 0.12, z], [h * 0.24, z + h * 0.25], [h * 0.20, z + h * 0.52], [h * 0.08, z + h * 0.75], [h * 0.11, z + h], [h * 0.085, z + h], [h * 0.05, z + h * 0.76]]).material($First));
o.push(lathe([[h * 0.14, z], [h * 0.20, z + h * 0.16], [h * 0.18, z + h * 0.34], [h * 0.09, z + h * 0.44], [h * 0.07, z + h * 0.40]]).move(h * 0.48, -h * 0.12, 0).material($Second));
o.push(lathe([[h * 0.08, z], [h * 0.09, z + h * 0.5], [h * 0.055, z + h * 0.62], [h * 0.06, z + h * 0.68], [h * 0.04, z + h * 0.66]]).move(h * 0.12, -h * 0.42, 0).material($Third));
""", "Floor 420: ; Table 220: Height=220, Table Height=740; Floor 700: Height=700")

family(D, "Aquarium", "Width=1000, Depth=400, Height=1300, Tank Height=500, @Cabinet=Black Ash", """
let z = h - p.Tank_Height;
o.push(bx(-w / 2, -d + 20, 0, w / 2, 0, z).material($Cabinet));
for s in [-1, 1] { o.push(front(min(0, s * w / 2), 0, max(0, s * w / 2), z, -d + 20).material($Cabinet)); }
o.push(bx(-w / 2 + 8, -d + 28, z + 8, w / 2 - 8, -8, z + 50).material("Sand"));
o.push(bx(-w / 2 + 8, -d + 28, z + 50, w / 2 - 8, -8, h - 60).material("Pool Water"));
o.push(bx(-w / 2, -d + 20, z, w / 2, -d + 28, h - 20).material("Clear Glass"));
for x in [-w / 2, w / 2 - 8] { o.push(bx(x, -d + 28, z, x + 8, 0, h - 20).material("Clear Glass")); }
o.push(bx(-w / 2, -d + 20, h - 35, w / 2, 0, h).material($Cabinet));
for q in [[-0.3, 0.45], [-0.22, 0.3], [0.25, 0.5], [0.33, 0.35]] { for s in [-1, 0, 1] { o.push(leg([q[0] * w, -d / 2, z + 50], [q[0] * w + s * 45, -d / 2 + s * 20, z + 50 + q[1] * p.Tank_Height], 9, 2).material("Leaves")); } }
""", "1000: ; 1500: Width=1500, Depth=500, Tank Height=600")

# Leisure
family(S, "Billiard Table", "Length=2540, Width=1400, Height=800, @Frame=Walnut, @Cloth=Meadow Green, @Legs=Walnut", """
fn ball() { let q = []; for i in 1..6 { q.push([28 * sind(i * 30), -28 * cosd(i * 30)]); } lathe(q) }
let a = p.Length / 2;
let b = w / 2;
for x in [-1, 1] { for y in [-1, 1] { o.push(lathe([[60, 0], [75, 30], [50, 90], [85, 320], [65, h - 220]]).move(x * (a - 260), y * (b - 230), 0).material($Legs)); } }
o.push(bx(-a + 100, -b + 90, h - 220, a - 100, b - 90, h - 60).material($Frame));
o.push(extrude(rounded_rect(2 * a, w, 60).move(-a, -b).hole(rect(-a + 130, -b + 130, a - 130, b - 130)), h - 70, h).material($Frame));
o.push(extrude(rect(-a + 95, -b + 95, a - 95, b - 95).hole(rect(-a + 150, -b + 150, a - 150, b - 150)), h, h + 3).material($Cloth));
o.push(bx(-a + 130, -b + 130, h - 60, a - 130, b - 130, h - 38).material($Cloth));
for x in [-a + 128, 0, a - 128] { for y in [-1, 1] { o.push(cyl(x, y * (b - (if x == 0 { 112 } else { 128 })), 56, h + 1, h + 5).material("Rubber")); } }
let k = 0;
for i in 0..5 { for j in 0..=i { o.push(ball().move(a * 0.38 + i * 50, (j - i / 2.0) * 58, h - 10).material(["Signal Red", "Brass", "Ink Blue Lacquer", "Clay Lacquer"][k % 4])); k += 1; } }
o.push(ball().move(-a * 0.45, 60, h - 10).material("White Lacquer"));
""",
       "8 ft Green: ; 7 ft Blue: Length=2240, Width=1250, Cloth=Ink Blue Lacquer; 9 ft Black: Length=2840, Width=1550, Frame=Black Ash, Legs=Black Ash")

family(S, "Table Tennis Table", "Length=2740, Width=1525, Height=760, @Top=Ink Blue Lacquer, @Lines=White Lacquer, @Frame=Black Steel", """
let a = p.Length / 2;
let b = w / 2;
for s in [-1, 1] {
    o.push(bx(min(s * 4, s * a), -b, h - 25, max(s * 4, s * a), b, h).material($Top));
    for y in [-1, 1] { o.push(rod([[s * (a - 350), y * (b - 200), 40], [s * (a - 350), y * (b - 200), h - 25]], 18).material($Frame)); o.push(rod([[s * 250, y * (b - 200), 40], [s * 250, y * (b - 200), h - 25]], 18).material($Frame)); o.push(rod([[s * 250, y * (b - 200), 60], [s * (a - 350), y * (b - 200), 60]], 16).material($Frame)); }
    for y in [-1, 1] { o.push(bx(min(s * 4, s * a), min(y * b, y * (b - 20)), h, max(s * 4, s * a), max(y * b, y * (b - 20)), h + 1).material($Lines)); }
    o.push(bx(min(s * a, s * (a - 20)), -b + 20, h, max(s * a, s * (a - 20)), b - 20, h + 1).material($Lines));
}
o.push(bx(-a + 20, -2, h, a - 20, 2, h + 1).material($Lines));
o.push(bx(-2, -b - 150, h + 1, 2, b + 150, h + 145).material("Frosted Glass"));
for y in [-1, 1] { o.push(cyl(0, y * (b + 150), 8, h - 20, h + 155).material($Frame)); }
""", "Blue: ; Green: Top=Meadow Green")

family(S, "Upright Piano", "Width=1500, Depth=620, Height=1220, ?Stool=yes, @Case=Black Ash", """
let k = 720;
o.push(bx(-w / 2, -d * 0.55, 0, w / 2, 0, h - 25).material($Case));
o.push(rbox(-w / 2 - 12, -d * 0.55 - 12, h - 25, w / 2 + 12, 0, h, 10).material($Case));
o.push(bx(-w / 2, -d, k - 110, w / 2, -d * 0.55, k - 20).material($Case));
for x in [-w / 2, w / 2 - 55] { o.push(bx(x, -d, k - 20, x + 55, -d * 0.55, k + 50).material($Case)); o.push(bx(x + 5, -d + 20, 0, x + 50, -d + 70, k - 110).material($Case)); o.push(bx(x, -d + 10, 0, x + 55, -d * 0.55, 60).material($Case)); }
o.push(bx(-w / 2 + 55, -d + 15, k - 20, w / 2 - 55, -d * 0.55 - 5, k + 2).material("White Lacquer"));
// black keys, in twos and threes
let e = (w - 110) / 52.0;
for i in 0..51 { let n = i % 7; if n != 1 && n != 4 { o.push(bx(-w / 2 + 55 + e * (i + 1) - 6, -d + 65, k + 2, -w / 2 + 55 + e * (i + 1) + 6, -d * 0.55 - 5, k + 14).material("Rubber")); } }
o.push(bx(-330, -d * 0.55 - 40, k + 130, 330, -d * 0.55, k + 145).material($Case));
for i in 0..3 { o.push(bx(-70 + i * 60, -d * 0.55 - 70, 50, -50 + i * 60, -d * 0.55, 62).material("Brass")); }
if p.Stool { o.push(cush(-280, -d - 520, 440, 280, -d - 180, 500, 20).material("Charcoal Fabric")); for x in [-1, 1] { for y in [-1, 1] { o.push(bx(x * 240 - 18, -d - 350 + y * 140 - 18, 0, x * 240 + 18, -d - 350 + y * 140 + 18, 440).material($Case)); } } }
""", "Black: ; Walnut: Case=Walnut; Without Stool: Stool=no")

family(S, "Grand Piano", "Width=1500, Length=1900, Height=1010, @Case=Black Ash", """
let l = p.Length;
let k = 720;
let z0 = h - 340;
// the case and its lid, curved on the right: toward -y the keys
let y0 = -l + 380;
let n = 12;
let right = |t| w / 2 - (w * 0.52) * (t * t * (3 - 2 * t));
let lid = [[-w / 2, y0]];
for i in 0..=n { let t = i / (n * 1.0); lid.push([right.call(t), y0 - y0 * t]); }
lid.push([-w / 2, 0]);
o.push(extrude(polygon(lid), z0, h - 60).material($Case));
let up = extrude(polygon(lid), 22).move(w / 2, 0, 0).rotate_y(-28).move(-w / 2, 0, h - 58);
o.push(up.material($Case));
o.push(rod([[w * 0.30, y0 + 120, h - 60], [w * 0.22, y0 + 150, h + 335]], 9).material($Case));
o.push(bx(-w / 2, -l, k - 110, w / 2, y0, k - 20).material($Case));
for x in [-w / 2, w / 2 - 55] { o.push(bx(x, -l, k - 20, x + 55, y0, h - 60).material($Case)); }
o.push(bx(-w / 2 + 55, -l + 15, k - 20, w / 2 - 55, y0 - 90, k + 2).material("White Lacquer"));
o.push(bx(-w / 2 + 55, y0 - 90, k - 20, w / 2 - 55, y0, h - 60).material($Case));
let e = (w - 110) / 52.0;
for i in 0..51 { let n = i % 7; if n != 1 && n != 4 { o.push(bx(-w / 2 + 55 + e * (i + 1) - 6, -l + 65, k + 2, -w / 2 + 55 + e * (i + 1) + 6, y0 - 90, k + 14).material("Rubber")); } }
for q in [[-w / 2 + 130, y0 + 60], [w / 2 - 150, y0 + 60], [-w / 2 + 330, -220]] { o.push(lathe([[25, 0], [45, 60], [40, 140], [70, z0 - 40], [80, z0]]).move(q[0], q[1], 0).material($Case)); }
o.push(bx(-60, y0 + 40, 80, 60, y0 + 70, z0).material($Case));
for i in 0..3 { o.push(bx(-50 + i * 40, y0 - 40, 70, -30 + i * 40, y0 + 40, 80).material("Brass")); }
""", "1900: ; 2700 Concert: Length=2700, Width=1560; 1600 White: Length=1600, Case=White Lacquer")

family(S, "Treadmill", "Width=800, Length=1800, Height=1400, @Frame=Cast Iron, @Accent=Clay Lacquer", """
let l = p.Length;
// the runner faces the wall: the console at the back
o.push(cush(-w / 2, -360, 0, w / 2, 0, 250, 40).material($Frame));
o.push(bx(-w / 2 + 40, -l, 40, w / 2 - 40, -300, 150).material($Frame));
o.push(bx(-w / 2 + 130, -l + 20, 150, w / 2 - 130, -340, 158).material("Rubber"));
for x in [-1, 1] { o.push(sweep(rect(-22, -40, 22, 40), [[x * (w / 2 - 50), -230, 180], [x * (w / 2 - 50), -330, h - 180]]).material($Frame)); o.push(rod([[x * (w / 2 - 50), -340, h - 220], [x * (w / 2 - 50), -800, h - 260]], 20).material("Rubber")); o.push(bx(x * (w / 2 - 70) - 8, -l + 40, 150, x * (w / 2 - 70) + 8, -380, 165).material($Accent)); }
o.push(cush(-w / 2 + 20, -45, -40, w / 2 - 20, 45, 230, 25).rotate_x(-28).move(0, -350, h - 230).material($Frame));
o.push(bx(-180, -48, 40, 180, -44, 190).rotate_x(-28).move(0, -350, h - 230).material("Screen"));
""", "1800: ")

family(S, "Exercise Bike", "Width=520, Length=1150, Height=1300, @Frame=Cast Iron, @Accent=Clay Lacquer", """
let l = p.Length;
for y in [-60, -l + 60] { o.push(rod([[-w / 2, y, 35], [w / 2, y, 35]], 32).material($Frame)); }
o.push(sweep(rect(-28, -35, 28, 35), [[0, -60, 60], [0, -l + 60, 60]]).material($Frame));
o.push(cyl(0, 0, 230, -30, 30).rotate_y(90).move(0, -340, 330).material($Accent));
o.push(cyl(0, 0, 190, -36, 36).rotate_y(90).move(0, -340, 330).material($Frame));
o.push(sweep(rect(-25, -32, 25, 32), [[0, -270, 60], [0, -220, h - 220]]).material($Frame));
o.push(sweep(rect(-25, -32, 25, 32), [[0, -620, 60], [0, -760, 900]]).material($Frame));
o.push(stack([rr(-40, -900, 40, -640, 38, 905), rr(-95, -930, 95, -640, 60, 930), rr(-85, -925, 85, -650, 60, 965)]).material("Rubber"));
o.push(rod([[-220, -420, h - 190], [-220, -240, h - 180], [220, -240, h - 180], [220, -420, h - 190]], 16).material("Rubber"));
o.push(bx(-110, -215, h - 170, 110, -190, h).material("Screen"));
for s in [-1, 1] { o.push(bx(min(s * 40, s * 55), -580, min(320, 320 - s * 150), max(s * 40, s * 55), -540, max(320, 320 - s * 150)).material($Frame)); o.push(bx(min(s * 55, s * 160), -600, 310 - s * 150, max(s * 55, s * 160), -520, 335 - s * 150).material("Rubber")); }
""", "Upright: ")

family(S, "Weight Bench", "Width=1500, Length=1250, @Frame=Black Steel, @Pad=Charcoal Fabric, @Plates=Cast Iron", """
let l = p.Length;
o.push(bx(-30, -l + 60, 60, 30, -100, 110).material($Frame));
o.push(bx(-250, -l + 40, 0, 250, -l + 100, 60).material($Frame));
o.push(bx(-30, -l + 50, 60, 30, -l + 100, 380).material($Frame));
o.push(cush(-140, -l, 380, 140, -60, 450, 25).material($Pad));
for x in [-1, 1] { o.push(bx(x * 480 - 30, -160, 0, x * 480 + 30, -100, 1000).material($Frame)); o.push(bx(x * 480 - 30, -360, 0, x * 480 + 30, 60, 50).material($Frame)); o.push(bx(x * 480 - 20, -210, 960, x * 480 + 20, -160, 1010).material($Frame)); }
o.push(bx(-450, -150, 200, 450, -110, 250).material($Frame));
o.push(rod([[-w / 2 - 150, -190, 1025], [w / 2 + 150, -190, 1025]], 14).material("Brushed Steel"));
for x in [-1, 1] { for q in [[0, 215, 40], [45, 160, 30]] { let a = x * (w / 2 - 130 + q[0]); o.push(cyl(0, 0, q[1], min(0, x * q[2]), max(0, x * q[2])).rotate_y(90).move(a, -190, 1025).material($Plates)); } }
""", "Olympic Bar: ")

family(S, "Wall Television", "Width=1230, Centre Height=1250, @Screen=Screen", """
let v = w * 0.575;
let z = p.Centre_Height - v / 2;
o.push(bx(-w / 2, -55, z, w / 2, -25, z + v).material($Screen));
o.push(bx(-200, -25, z + v / 2 - 150, 200, 0, z + v / 2 + 150).material("Black Steel"));
o.push(bx(-w / 2 + 40, -45, z - 130, w / 2 - 40, 0, z - 60).material("Charcoal Fabric"));
""", "55 inch: ; 43 inch: Width=960; 75 inch: Width=1670")

family(S, "Hi-Fi Set", "Width=1800, Depth=450, Height=1000, @Cabinet=Walnut, @Grille=Charcoal Fabric", """
for x in [-1, 1] { let a = x * (w / 2 - 150);
    o.push(bx(a - 130, -d + 40, 25, a + 130, -40, h).material($Cabinet)); o.push(bx(a - 145, -d + 25, 0, a + 145, -25, 25).material("Black Steel"));
    o.push(bx(a - 118, -d + 30, 37, a + 118, -d + 40, h - 12).material($Grille));
    for q in [[h * 0.3, 85], [h * 0.55, 85], [h * 0.8, 35]] { o.push(cyl(0, 0, q[1], 0, 6).rotate_x(90).move(a, -d + 30, q[0]).material("Rubber")); } }
let b = w / 2 - 340;
o.push(bx(-b, -d + 20, 0, b, 0, 30).material($Cabinet));
for x in [-b, b - 20] { o.push(bx(x, -d + 20, 30, x + 20, 0, 480).material($Cabinet)); }
for z in [240, 480] { o.push(bx(-b, -d + 20, z, b, 0, z + 20).material($Cabinet)); }
o.push(bx(-b + 60, -d + 50, 260, b - 60, -60, 390).material("Brushed Steel"));
for i in 0..4 { o.push(cyl(0, 0, 18, 0, 22).rotate_x(90).move(-b + 130 + i * 70, -d + 50, 325).material("Black Steel")); }
o.push(bx(-b + 50, -d + 45, 500, b - 50, -50, 570).material($Cabinet));
o.push(cyl(-30, -d / 2 - 10, 150, 570, 590).material("Rubber"));
o.push(rod([[b - 100, -100, 610], [b - 100, -d + 160, 610], [60, -d / 2 - 60, 600]], 6).material("Brushed Steel"));
o.push(cyl(b - 100, -100, 22, 570, 615).material("Brushed Steel"));
for i in 0..14 { o.push(bx(-b + 40 + i * 14, -330, 30, -b + 50 + i * 14, -20, 225).material(["Clay Lacquer", "Ink Blue Lacquer", "White Lacquer", "Sage Lacquer"][i % 4])); }
""", "Walnut: ; Black: Cabinet=Black Ash")

# Outdoor
family(G, "Park Bench", "Width=1800, Depth=620, Height=820, @Slats=Oak, @Frame=Cast Iron", """
for x in [-1, 0, 1] { let a = x * (w / 2 - 150);
    o.push(sweep(rect(-22, -14, 22, 14), [[a, -d + 40, 0], [a, -d + 60, 400], [a, -190, 380], [a, -30, h - 20]]).material($Frame));
    o.push(sweep(rect(-22, -14, 22, 14), [[a, -20, 0], [a, -190, 380]]).material($Frame));
    if x != 0 { o.push(sweep(rect(-22, -12, 22, 12), [[a, -d + 55, 390], [a, -d + 70, 620], [a, -110, 640]]).material($Frame)); } }
for i in 0..5 { o.push(rbox(-w / 2, -d + 45 + i * 80, 412 - i * 4, w / 2, -d + 113 + i * 80, 444 - i * 4, 8).material($Slats)); }
for i in 0..4 { o.push(rbox(-w / 2, -16, 0, w / 2, 16, 70, 8).move(0, -165 + i * 36, 480 + i * 85).material($Slats)); }
""", "1800: ; 1200: Width=1200; 2400: Width=2400")

family(G, "Picnic Table", "Length=1800, Width=1500, Height=740, @Wood=Oak", """
let l = p.Length / 2;
for i in 0..5 { o.push(bx(-l, -375 + i * 150 + 4, h - 40, l, -375 + (i + 1) * 150 - 4, h)); }
for s in [-1, 1] { for i in 0..2 { o.push(bx(-l, s * (w / 2 - 75 - i * 145) - 68, 410, l, s * (w / 2 - 75 - i * 145) + 68, 450)); } }
for x in [-1, 1] { let a = x * (l - 280);
    for s in [-1, 1] { o.push(sweep(rect(-22, -45, 22, 45), [[a, s * 620, 0], [a, s * 260, h - 45]])); }
    o.push(bx(a - 65, -w / 2 + 20, 320, a - 22, w / 2 - 20, 410)); o.push(bx(a - 65, -350, h - 130, a - 22, 350, h - 40)); }
o = mt(o, $Wood);
""", "1800: ; 2400: Length=2400; Sage 1800: Wood=Sage Lacquer")

family(G, "Sun Lounger", "Length=1950, Width=680, Back Angle=35, @Frame=Oak, @Cushion=Oat Fabric", """
let l = p.Length;
for x in [-1, 1] { o.push(bx(x * (w / 2 - 20) - 20, -l, 230, x * (w / 2 - 20) + 20, 0, 290).material($Frame)); for y in [-180, -l + 200] { o.push(bx(x * (w / 2 - 20) - 20, y - 30, 0, x * (w / 2 - 20) + 20, y + 30, 230).material($Frame)); } }
let k = 720;
let n = floor((l - k) / 95).to_int();
for i in 0..n { o.push(bx(-w / 2 + 40, -l + 10 + i * 95, 262, w / 2 - 40, -l + 85 + i * 95, 284).material($Frame)); }
o.push(cush(-w / 2 + 35, -l + 15, 288, w / 2 - 35, -k, 360, 30).material($Cushion));
o.push(bx(-w / 2 + 45, 0, -28, w / 2 - 45, k, 0).rotate_x(p.Back_Angle).move(0, -k + 5, 290).material($Frame));
o.push(cush(-w / 2 + 35, 0, 0, w / 2 - 35, k, 72, 30).rotate_x(p.Back_Angle).move(0, -k + 5, 290).material($Cushion));
""", "Raised: ; Flat: Back Angle=2; Navy Raised: Cushion=Navy Fabric, Frame=White Lacquer")

family(G, "Parasol", "Diameter=3000, Height=2600, @Canopy=Linen, @Pole=Oak, @Base=Cast Concrete", """
let r = p.Diameter / 2;
o.push(cyl(0, 0, 260, 0, 80).material($Base));
o.push(cyl(0, 0, 24, 80, h).material($Pole));
let n = 8;
let ring = |e, z| { let q = []; for i in 0..n { q.push([e * cosd(i * 45 + 22.5), e * sind(i * 45 + 22.5), z]); } q };
o.push(stack([ring.call(r, h - 520), ring.call(r, h - 370), ring.call(r * 0.5, h - 160), ring.call(30, h), ring.call(26, h - 12), ring.call(r * 0.5 - 6, h - 175), ring.call(r - 8, h - 384), ring.call(r - 8, h - 520)]).material($Canopy));
for i in 0..n { o.push(rod([[24 * cosd(i * 45 + 22.5), 24 * sind(i * 45 + 22.5), h - 620], [r * 0.5 * cosd(i * 45 + 22.5), r * 0.5 * sind(i * 45 + 22.5), h - 185]], 9).material($Pole)); }
""", "3000: ; 2000 Moss: Diameter=2000, Height=2300, Canopy=Moss Fabric; 4000: Diameter=4000, Height=3000")

family(G, "Planter Box", "Width=1200, Depth=450, Height=500, @Box=Cast Concrete, @Leaves=Leaves", """
o.push(tub(-w / 2, -d, 0, w / 2, 0, h, 6, 35, 2, 70).material($Box));
o.push(bx(-w / 2 + 37, -d + 37, h - 72, w / 2 - 37, -37, h - 40).material("Walnut"));
let n = max(floor(w / 330.0).to_int(), 1);
for i in 0..n { o.push(mv(mt(tuft(14, 420, 40, 62, 0), $Leaves), -w / 2 + (i + 0.5) * w / n, -d / 2, h - 45)); }
""", "1200: ; 600: Width=600, Depth=600; 1800 Oak: Width=1800, Box=Oak")

family(G, "Bicycle", "Length=1750, @Frame=Sage Lacquer, @Saddle=Tan Leather", """
fn wheel(r) { let q = []; for i in 0..=28 { let a = i * 360.0 / 28; q.push([r * cosd(a), 0, r * sind(a)]); } sweep(ngon(17, 8), q) }
let r = 335;
let a = p.Length / 2 - r;
for x in [-a, a] { o.push(wheel(r).move(x, 0, r + 17).material("Rubber")); for i in 0..8 { o.push(rod([[x, 0, r + 17], [x + (r - 14) * cosd(i * 45 + 10), 0, r + 17 + (r - 14) * sind(i * 45 + 10)]], 1.5).material("Brushed Steel")); } o.push(cyl(0, 0, 22, -45, 45).rotate_x(90).move(x, 0, r + 17).material("Brushed Steel")); }
let z = r + 17;
let bb = [-60, 0, 290];
let seat = [-210, 0, 760];
let head = [a - 175, 0, 800];
o.push(mt([rod([bb, seat], 15), rod([seat, head], 14), rod([bb, [a - 150, 0, 730]], 17), rod([[a - 145, 0, 690], [a - 190, 0, 880]], 17)], $Frame));
for y in [-1, 1] { o.push(rod([[-a, y * 55, z], [-60, y * 30, 290]], 8).material($Frame)); o.push(rod([[-a, y * 55, z], [-205, y * 20, 740]], 7).material($Frame)); o.push(rod([[a, y * 55, z], [a - 130, y * 45, 690]], 10).material($Frame)); }
o.push(rod([[-210, 0, 750], [-240, 0, 890]], 12).material("Brushed Steel"));
o.push(stack([rr(-370, -60, -110, 60, 58, 890), rr(-385, -75, -100, 75, 70, 915), rr(-375, -65, -115, 65, 62, 940)]).material($Saddle));
o.push(rod([[a - 190, 0, 880], [a - 210, 0, 980]], 12).material("Brushed Steel"));
o.push(rod([[a - 330, -290, 960], [a - 210, -200, 985], [a - 190, 0, 985], [a - 210, 200, 985], [a - 330, 290, 960]], 11).material("Brushed Steel"));
o.push(cyl(0, 0, 85, -5, 5).rotate_x(90).move(-60, -50, 290).material("Brushed Steel"));
for y in [-1, 1] { o.push(rod([[-60, y * 65, 290], [-60 + y * 165, y * 75, 290]], 8).material("Brushed Steel")); o.push(bx(-60 + y * 165 - 45, min(y * 80, y * 160), 280, -60 + y * 165 + 45, max(y * 80, y * 160), 302).material("Rubber")); }
""", "Sage: ; Red: Frame=Signal Red; Black: Frame=Black Steel, Saddle=Rubber")

family(G, "Bicycle Rack", "Hoop Spacing=700, Height=800, Hoop Width=750, #Hoops=4, @Metal=Galvanized Steel", """
let n = max(p.Hoops, 1);
let a = p.Hoop_Width / 2;
for i in 0..n { let x = (i - (n - 1) / 2.0) * p.Hoop_Spacing;
    let q = [[x, -a, 0], [x, -a, h - 200]];
    for k in 1..=6 { q.push([x, -a + 200 - 200 * cosd(k * 15), h - 200 + 200 * sind(k * 15)]); }
    for k in 0..=6 { q.push([x, a - 200 + 200 * sind(k * 15), h - 200 + 200 * cosd(k * 15)]); }
    q.push([x, a, 0]);
    o.push(rod(q, 24).material($Metal)); for y in [-a, a] { o.push(cyl(x, y, 60, 0, 10).material($Metal)); } }
""", "Four Hoops: ; One Hoop: Hoops=1; Eight Hoops: Hoops=8")

family(G, "Bollard", "Diameter=170, Height=950, @Body=Cast Iron", """
let r = p.Diameter / 2;
o.push(lathe([[r * 1.25, 0], [r * 1.25, 60], [r, 90], [r * 0.85, h - 190], [r * 1.02, h - 175], [r * 1.02, h - 140], [r * 0.82, h - 125], [r * 0.9, h - 50], [r * 0.6, h - 12], [r * 0.2, h]]).material($Body));
""", "Cast Iron: ; Concrete: Diameter=300, Height=600, Body=Cast Concrete")

family(G, "Lit Bollard", "Diameter=140, Height=800, @Body=Cast Iron", """
let r = p.Diameter / 2;
o.push(cyl(0, 0, r, 0, h - 220).material($Body)); o.push(cyl(0, 0, r - 15, h - 220, h - 60).material("Opal Glass")); for i in 0..3 { o.push(extrude(ngon(r, 24).hole(ngon(r - 18, 24)), h - 185 + i * 45, h - 178 + i * 45).material($Body)); } o.push(cyl(0, 0, r, h - 60, h).material($Body));
""", "800: ; 1000 Black: Height=1000, Body=Black Steel")

family(G, "Street Lamp", "Height=5000, Arm Length=1100, #Arms=1, @Metal=Cast Iron", """
o.push(lathe([[140, 0], [140, 20], [85, 60], [80, 900], [60, 930], [38, h - 60], [38, h]]).material($Metal));
let e = p.Arm_Length;
let n = max(min(p.Arms, 4), 1);
for i in 0..n { let q = [rod([[0, 0, h - 500], [e * 0.35, 0, h - 120], [e * 0.75, 0, h - 10], [e, 0, h]], 22).material($Metal), rbox(e - 120, -130, h - 25, e + 430, 130, h + 35, 90).material($Metal), rbox(e - 60, -95, h - 34, e + 370, 95, h - 25, 70).material("Opal Glass")]; o.push(rz(q, i * 360.0 / n)); }
""", "5 m: ; 8 m Double: Height=8000, Arms=2, Arm Length=1500", category="lighting")

family(G, "Litter Bin", "Diameter=500, Height=900, @Slats=Oak, @Metal=Black Steel", """
let r = p.Diameter / 2;
let n = 18;
o.push(cyl(0, 0, r - 40, 40, h - 60).material($Metal));
for i in 0..n { let a = i * 360.0 / n; o.push(bx(r - 30, -r * 0.13, 60, r - 8, r * 0.13, h - 90).rotate_z(a).material($Slats)); }
o.push(cyl(0, 0, r - 60, 0, 40).material($Metal));
o.push(lathe([[r, h - 60], [r, h - 30], [r - 90, h], [r - 110, h - 10], [r - 110, h - 60]]).material($Metal));
""", "Oak: ; Grey: Slats=Galvanized Steel")

family(G, "Barbecue", "Width=1300, Depth=600, Height=1150, @Body=Black Steel, @Shelves=Oak", """
for x in [-1, 1] { for y in [-60, -d + 60] { o.push(bx(x * 330 - 18, y - 18, if x == 1 { 0 } else { 90 }, x * 330 + 18, y + 18, 780).material($Body)); } }
for y in [-60, -d + 60] { o.push(cyl(0, 0, 90, -18, 18).rotate_x(90).move(-330, y - if y == -60 { -40 } else { 40 }, 90).material("Rubber")); }
o.push(bx(-350, -d + 30, 160, 350, -30, 185).material($Shelves));
o.push(tub(-360, -d, 760, 360, 0, 920, 60, 15, 30, 110).material($Body));
o.push(stack([rr(-360, -d, 360, 0, 60, 922), rr(-350, -d + 20, 350, -20, 60, 1060), rr(-300, -d + 110, 300, -110, 60, h)]).material($Body));
for s in [-1, 1] { o.push(bx(min(s * 370, s * w / 2), -d + 60, 870, max(s * 370, s * w / 2), -60, 895).material($Shelves)); }
o.push(rod([[-220, -d + 15, 1000], [-220, -d - 35, 1000], [220, -d - 35, 1000], [220, -d + 15, 1000]], 10).material("Brushed Steel"));
for i in 0..4 { o.push(cyl(0, 0, 24, 0, 28).rotate_x(90).move(-210 + i * 140, -d + 8, 830).material("Brushed Steel")); }
""", "Black: ; Red: Body=Signal Red")

family(G, "Pergola", "Width=4000, Depth=3000, Height=2600, Rafter Spacing=450, @Timber=Oak", """
let b = 120;
let nx = max(floor(w / 3500.0 + 0.99).to_int(), 1);
for i in 0..=nx { let x = -w / 2 + b / 2 + i * (w - b * 1.0) / nx; for y in [-d / 2 + b / 2, d / 2 - b / 2] { o.push(bx(x - b / 2, y - b / 2, 0, x + b / 2, y + b / 2, h - 200)); } }
for y in [-d / 2 + b / 2, d / 2 - b / 2] { o.push(bx(-w / 2 - 250, y - 40, h - 200, w / 2 + 250, y + 40, h - 40)); }
let n = max(floor(w / max(p.Rafter_Spacing, 150.0)).to_int(), 1);
for i in 0..=n { let x = -w / 2 + 40 + i * (w - 80.0) / n; o.push(slab(polygon([[-d / 2 - 300, h - 60], [-d / 2 - 180, h - 110], [d / 2 + 180, h - 110], [d / 2 + 300, h - 60], [d / 2 + 300, h], [-d / 2 - 300, h]]), -25, 25).rotate_z(90).move(x, 0, 0)); }
o = mt(o, $Timber);
""", "4000 x 3000: ; 6000 x 3500: Width=6000, Depth=3500; 3000 x 3000 White: Width=3000, Timber=White Lacquer")

family(G, "Swing Set", "Width=3200, Height=2200, #Swings=2, @Frame=Oak, @Seats=Signal Red", """
for x in [-1, 1] { for y in [-1, 1] { o.push(leg([x * w / 2, y * 850, 0], [x * (w / 2 - 180), 0, h], 50, 45).material($Frame)); } o.push(rod([[x * (w / 2 - 60), -500, 900], [x * (w / 2 - 60), 500, 900]], 35).material($Frame)); }
o.push(rod([[-w / 2 + 100, 0, h], [w / 2 - 100, 0, h]], 55).material($Frame));
let n = max(p.Swings, 1);
for i in 0..n { let x = (i - (n - 1) / 2.0) * (w - 900) / n; for s in [-1, 1] { o.push(rod([[x + s * 215, 0, 460], [x + s * 215, 0, h - 40]], 7).material("Galvanized Steel")); } o.push(rbox(x - 240, -90, 430, x + 240, 90, 462, 30).material($Seats)); }
""", "Two Swings: ; One Swing: Width=2400, Swings=1; Three Swings: Width=4600, Swings=3")

family(G, "Slide", "Length=2800, Platform Height=1300, Width=560, @Chute=Signal Red, @Frame=Galvanized Steel", """
let l = p.Length;
let z = p.Platform_Height;
// climbed from the back, slid toward -y
let path = [[0, -520, z], [0, -650, z - 30], [0, -l + 750, 330], [0, -l + 400, 230], [0, -l, 220]];
o.push(sweep(rect(-w / 2 + 20, -10, w / 2 - 20, 10), path).material($Chute));
for x in [-1, 1] { o.push(sweep(rect(-20, -20, 20, 130), path.map(|q| [x * (w / 2 - 20), q[1], q[2]])).material($Chute)); }
o.push(bx(-w / 2, -540, z - 30, w / 2, -40, z).material("Oak"));
for x in [-1, 1] { for y in [-60, -520] { o.push(cyl(x * (w / 2 + 22), y, 22, 0, z + 700).material($Frame)); } o.push(rod([[x * (w / 2 + 22), -60, z + 680], [x * (w / 2 + 22), -520, z + 680]], 20).material($Frame)); }
let n = floor(z / 260.0).to_int();
for i in 1..=n { o.push(bx(-w / 2, -110, i * z / (n + 1.0) - 18, w / 2, -20, i * z / (n + 1.0) + 8).material("Oak")); }
for x in [-1, 1] { o.push(bx(x * 180 - 20, -l + 180, 0, x * 180 + 20, -l + 220, 222).material($Frame)); }
""", "1300: ; 900: Length=2000, Platform Height=900; 1300 Green: Chute=Meadow Green")

family(G, "Sandpit", "Width=1600, Depth=1600, Height=280, @Timber=Oak, @Sand=Sand", """
o.push(extrude(rect(-w / 2, -d / 2, w / 2, d / 2).hole(rect(-w / 2 + 45, -d / 2 + 45, w / 2 - 45, d / 2 - 45)), h - 30).material($Timber));
o.push(bx(-w / 2 + 45, -d / 2 + 45, 0, w / 2 - 45, d / 2 - 45, h - 90).material($Sand));
for a in 0..4 { let long = if a % 2 == 0 { w } else { d }; let off = if a % 2 == 0 { d } else { w }; o.push(extrude(polygon([[-long / 2 - 30, -off / 2 - 30], [long / 2 + 30, -off / 2 - 30], [long / 2 - 140, -off / 2 + 140], [-long / 2 + 140, -off / 2 + 140]]), h - 30, h).rotate_z(a * 90).material($Timber)); }
o.push(lathe([[60, 0], [82, 130], [76, 130], [55, 8]]).move(w * 0.2, d * 0.12, h - 90).material("Signal Red"));
""", "1600: ; 2400 x 1800: Width=2400, Depth=1800")

family(G, "Trampoline", "Diameter=3000, Height=800, Net Height=1700, @Pad=Meadow Green, @Frame=Galvanized Steel", """
let r = p.Diameter / 2;
o.push(cyl(0, 0, r - 280, h - 12, h - 6).material("Rubber"));
o.push(extrude(ngon(r, 32).hole(ngon(r - 290, 32)), h - 20, h).material($Pad));
let n = 8;
for i in 0..n { let a = i * 360.0 / n; let x = (r + 25) * cosd(a); let y = (r + 25) * sind(a); o.push(cyl(x, y, 24, 0, h + p.Net_Height).material($Frame)); let b = a + 360.0 / n; for z in [h + p.Net_Height - 20] { o.push(rod([[x, y, z], [(r + 25) * cosd(b), (r + 25) * sind(b), z]], 8).material($Frame)); }
    o.push(extrude(polygon([[r * cosd(a), r * sind(a)], [r * cosd(b), r * sind(b)], [(r - 4) * cosd(b), (r - 4) * sind(b)], [(r - 4) * cosd(a), (r - 4) * sind(a)]]), h, h + p.Net_Height - 40).material("Clear Glass")); }
""", "3000: ; 4000: Diameter=4000")

family(G, "Hot Tub", "Width=2100, Depth=2100, Height=900, @Cladding=Oak, @Shell=Glazed Ceramic, @Water=Pool Water", """
let a = w / 2;
let b = d / 2;
let n = floor(w / 95.0).to_int();
let m = floor(d / 95.0).to_int();
for i in 0..n { let x = -a + 30 + i * (w - 60.0) / n; for y in [-b + 5, b - 30] { o.push(bx(x + 3, y, 40, x + (w - 60.0) / n - 3, y + 25, h - 60).material($Cladding)); } }
for i in 0..m { let y = -b + 30 + i * (d - 60.0) / m; for x in [-a + 5, a - 30] { o.push(bx(x, y + 3, 40, x + 25, y + (d - 60.0) / m - 3, h - 60).material($Cladding)); } }
o.push(stack([rr(-a + 32, -b + 32, a - 32, b - 32, 5, 0), rr(-a + 32, -b + 32, a - 32, b - 32, 5, h - 61), rr(-a, -b, a, b, 160, h - 60), rr(-a, -b, a, b, 160, h - 10), rr(-a + 20, -b + 20, a - 20, b - 20, 150, h), rr(-a + 190, -b + 190, a - 190, b - 190, 220, h), rr(-a + 230, -b + 230, a - 230, b - 230, 200, 420), rr(-a + 560, -b + 560, a - 560, b - 560, 150, 410), rr(-a + 600, -b + 600, a - 600, b - 600, 140, 120)]).material($Shell));
o.push(stack([rr(-a + 215, -b + 215, a - 215, b - 215, 205, h - 125), rr(-a + 212, -b + 212, a - 212, b - 212, 205, h - 110)]).material($Water));
""", "2100: ; 1800: Width=1800, Depth=1800", symbols=[line(("-Width / 2 + 190", "-Depth / 2 + 190"), ("Width / 2 - 190", "-Depth / 2 + 190"), ("Width / 2 - 190", "Depth / 2 - 190"), ("-Width / 2 + 190", "Depth / 2 - 190"), ("-Width / 2 + 190", "-Depth / 2 + 190"))])

family(G, "Garden Pool", "Length=8000, Width=4000, Depth Below=1500, Coping=300, ?Ladder=yes, @Edge=Pale Stone, @Lining=Glazed Ceramic, @Water=Pool Water", """
let a = p.Length / 2;
let b = w / 2;
let k = p.Depth_Below;
let c = p.Coping;
for s in [-1, 1] {
    o.push(bx(-a - c, min(s * b, s * (b + c)), 0, a + c, max(s * b, s * (b + c)), 40).material($Edge));
    o.push(bx(min(s * a, s * (a + c)), -b, 0, max(s * a, s * (a + c)), b, 40).material($Edge));
    o.push(bx(-a - 150, min(s * b, s * (b + 150)), -k, a + 150, max(s * b, s * (b + 150)), 0).material($Lining));
    o.push(bx(min(s * a, s * (a + 150)), -b, -k, max(s * a, s * (a + 150)), b, 0).material($Lining));
}
o.push(bx(-a - 150, -b - 150, -k - 150, a + 150, b + 150, -k).material($Lining));
o.push(bx(-a, -b, -110, a, b, -100).material($Water));
for i in 1..5 { o.push(bx(-a, -b, -k, -a + 300 * i, b, -k * i / 5.0).material($Lining)); }
if p.Ladder { for y in [-250, 250] { o.push(rod([[a + 350, y, 40], [a + 350, y, 750], [a + 40, y, 850], [a - 70, y, 700], [a - 70, y, -900]], 20).material("Brushed Steel")); } for i in 0..3 { o.push(bx(a - 100, -250, -250 - i * 280, a - 40, 250, -225 - i * 280).material("Brushed Steel")); } }
""", "8000 x 4000: ; 10000 x 5000: Length=10000, Width=5000; Plunge 3500 x 2500: Length=3500, Width=2500, Ladder=no")

family(G, "Tiered Fountain", "Diameter=1800, Height=1700, @Stone=Pale Stone, @Water=Pool Water", """
let r = p.Diameter / 2;
o.push(lathe([[r * 0.92, 0], [r * 0.92, 40], [r, 90], [r, 380], [r * 1.05, 400], [r * 1.05, 450], [r * 0.9, 450], [r * 0.88, 90]]).material($Stone));
o.push(cyl(0, 0, r * 0.885, 360, 372).material($Water));
o.push(lathe([[r * 0.22, 90], [r * 0.14, 300], [r * 0.12, h * 0.42], [r * 0.2, h * 0.5]]).material($Stone));
for q in [[0.55, 0.5], [0.32, 0.78]] { let e = r * q[0]; let z = h * q[1]; o.push(lathe([[e * 0.25, z - 20], [e * 0.8, z + 70], [e, z + 130], [e * 0.94, z + 135], [e * 0.7, z + 85], [e * 0.2, z + 40]]).material($Stone)); o.push(cyl(0, 0, e * 0.88, z + 112, z + 120).material($Water)); }
o.push(lathe([[r * 0.12, h * 0.52], [r * 0.08, h * 0.65], [r * 0.12, h * 0.78]]).material($Stone));
o.push(lathe([[r * 0.09, h * 0.8], [r * 0.05, h * 0.88], [r * 0.1, h * 0.94], [r * 0.03, h]]).material($Stone));
""", "1800: ; 2600: Diameter=2600, Height=2400; 1800 Terracotta: Stone=Terracotta")

family(G, "Louvre Fence Panel", "Width=1800, Height=1800, Slat Height=90, Gap=20, @Slats=Oak, @Posts=Black Steel", """
for x in [-w / 2, w / 2] { o.push(bx(x - 30, -30, 0, x + 30, 30, h).material($Posts)); }
let e = p.Slat_Height + p.Gap;
let n = floor((h - 60) / max(e, 30.0)).to_int();
for i in 0..n { o.push(bx(-w / 2 + 30, -11, 50 + i * e, w / 2 - 30, 11, 50 + i * e + p.Slat_Height).material($Slats)); }
""", "1800 x 1800: ; 1800 x 1200: Height=1200; Close 1800: Gap=5, Slats=Walnut")

# Vehicles
CAR = """
// cross-sections along the car, each as wide, low and high as it is there
fn sect(y, a, z0, z1, r) { let q = []; for c in [[1, 1, 0], [-1, 1, 90], [-1, -1, 180], [1, -1, 270]] { for i in 0..=3 { let t = c[2] + i * 30; q.push([c[0] * (a - r) + r * cosd(t), y, (if c[1] == 1 { z1 - r } else { z0 + r }) + r * sind(t)]); } } q }
fn tyre(r, k) { let q = [[r * 0.6, -k / 2], [r * 0.97, -k / 2], [r, -k / 2 + 20], [r, k / 2 - 20], [r * 0.97, k / 2], [r * 0.6, k / 2]]; lathe(q).rotate_y(90) }
fn hub(r, k) { lathe([[r * 0.58, -k / 2 - 4], [r * 0.5, -k / 2 - 12], [r * 0.5, k / 2 + 12], [r * 0.58, k / 2 + 4]]).rotate_y(90) }
"""
family(V, "City Car", "Length=3700, Width=1650, Height=1500, @Paint=Clay Lacquer, @Glass=Screen", CAR + """
let l = p.Length;
let a = w / 2;
let r = 300;
// nose toward -y
let s = [[0.0, 0.84, 330, 0.50], [0.03, 0.94, 230, 0.56], [0.14, 1.0, 200, 0.60], [0.50, 1.0, 190, 0.60], [0.82, 1.0, 200, 0.62], [0.96, 0.95, 240, 0.60], [1.0, 0.86, 330, 0.55]];
o.push(stack(s.map(|q| sect(-l + q[0] * l, a * q[1], q[2], h * q[3], 90))).material($Paint));
let g = [[0.24, 0.80, 0.60], [0.44, 0.80, 0.955], [0.60, 0.80, 0.975], [0.82, 0.79, 0.96], [0.97, 0.76, 0.62]];
o.push(stack(g.map(|q| sect(-l + q[0] * l, a * q[1], h * 0.55, h * q[2], if q[2] < 0.7 { 20 } else { 90 }))).material($Glass));
let f = [[0.44, 0.76, 0.985], [0.60, 0.77, 1.0], [0.84, 0.75, 0.985]];
o.push(stack(f.map(|q| sect(-l + q[0] * l, a * q[1], h * 0.90, h * q[2], 35))).material($Paint));
for y in [-l * 0.82, -l * 0.19] { for x in [-1, 1] { o.push(tyre(r, 190).move(x * (a - 90), y, r).material("Rubber")); o.push(hub(r, 190).move(x * (a - 90), y, r).material("Brushed Steel")); } }
for x in [-1, 1] { o.push(cyl(0, 0, 85, 0, 25).rotate_x(90).move(x * (a - 270), -l + 12, h * 0.38).material("Opal Glass")); o.push(bx(x * (a - 180) - 60, -25, h * 0.42, x * (a - 180) + 60, 2, h * 0.52).material("Signal Red")); o.push(rod([[x * a * 0.74, -l * 0.66 + 40, h * 0.64], [x * (a + 20), -l * 0.66 + 40, h * 0.64]], 14).material("Black Steel")); o.push(cush(x * (a + 60) - 70, -l * 0.66, h * 0.60, x * (a + 60) + 70, -l * 0.66 + 80, h * 0.68, 20).material($Paint)); }
o.push(bx(-260, -l - 6, 300, 260, -l + 60, 400).material("White Lacquer"));
""", "Clay: ; White: Paint=White Lacquer; Ink: Paint=Ink Blue Lacquer")

family(V, "Estate Car", "Length=4750, Width=1840, Height=1480, @Paint=Ink Blue Lacquer, @Glass=Screen", CAR + """
let l = p.Length;
let a = w / 2;
let r = 335;
let s = [[0.0, 0.80, 330, 0.47], [0.02, 0.93, 230, 0.54], [0.12, 1.0, 190, 0.60], [0.28, 1.0, 180, 0.645], [0.75, 1.0, 180, 0.66], [0.95, 0.96, 230, 0.65], [1.0, 0.88, 340, 0.60]];
o.push(stack(s.map(|q| sect(-l + q[0] * l, a * q[1], q[2], h * q[3], 95))).material($Paint));
let g = [[0.27, 0.80, 0.64], [0.43, 0.77, 0.955], [0.60, 0.78, 0.97], [0.87, 0.76, 0.955], [0.975, 0.74, 0.66]];
o.push(stack(g.map(|q| sect(-l + q[0] * l, a * q[1], h * 0.6, h * q[2], if q[2] < 0.7 { 20 } else { 80 }))).material($Glass));
let f = [[0.43, 0.73, 0.98], [0.60, 0.75, 1.0], [0.89, 0.72, 0.98]];
o.push(stack(f.map(|q| sect(-l + q[0] * l, a * q[1], h * 0.91, h * q[2], 35))).material($Paint));
for y in [-l * 0.815, -l * 0.205] { for x in [-1, 1] { o.push(tyre(r, 225).move(x * (a - 105), y, r).material("Rubber")); o.push(hub(r, 225).move(x * (a - 105), y, r).material("Brushed Steel")); } }
for x in [-1, 1] { o.push(bx(x * (a - 260) - 150, -l - 2, h * 0.41, x * (a - 260) + 150, -l + 70, h * 0.47).material("Opal Glass")); o.push(bx(x * (a - 230) - 120, -30, h * 0.50, x * (a - 230) + 120, 3, h * 0.57).material("Signal Red")); o.push(rod([[x * a * 0.62, -l * 0.55, h - 2], [x * a * 0.62, -l * 0.53, h + 35], [x * a * 0.62, -l * 0.17, h + 30], [x * a * 0.62, -l * 0.14, h - 18]], 13).material("Black Steel")); o.push(rod([[x * a * 0.74, -l * 0.655 + 42, h * 0.67], [x * (a + 20), -l * 0.655 + 42, h * 0.67]], 14).material("Black Steel")); o.push(cush(x * (a + 65) - 75, -l * 0.655, h * 0.63, x * (a + 65) + 75, -l * 0.655 + 85, h * 0.71, 20).material($Paint)); }
o.push(bx(-430, -l - 5, 330, 430, -l + 60, 520).material("Cast Iron"));
""", "Ink: ; White: Paint=White Lacquer; Grey: Paint=Cast Iron")
