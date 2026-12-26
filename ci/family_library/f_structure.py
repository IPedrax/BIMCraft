"""Columns and beams, structural and decorative. A column stands on its middle, its Height each placed one's own; a beam runs
along x from its middle, its top at its Top Height, which and its Length are each placed one's own. IFC has them as columns and beams."""
from kit import arc, family, line

SC, CC, DC = "Structural Columns/Steel", "Structural Columns/Concrete", "Decorative Columns"
SB, CB, TB = "Beams/Steel", "Beams/Concrete", "Beams/Timber"


def over(half):
    """A capital or a head, above a plan's cut: a square dashed round the shaft, `half` a formula from its middle."""
    k = f"({half})"
    return [line((f"-{k}", f"-{k}"), (k, f"-{k}"), (k, k), (f"-{k}", k), (f"-{k}", f"-{k}"), style="Overhead Lines")]


# The section's outline in x and y, w wide and d deep about its middle; r, the fillets where a web meets its flanges
I_SECTION = """
fn i_section(b, h, tw, tf, r) {
    let q = [];
    let x = b / 2.0;
    let y = h / 2.0;
    let a = tw / 2.0;
    q += [[-x, -y], [x, -y], [x, -y + tf]];
    for i in 0..=3 { q.push([a + r - r * sind(i * 30), -y + tf + r - r * cosd(i * 30)]); }
    for i in 0..=3 { q.push([a + r - r * cosd(i * 30), y - tf - r + r * sind(i * 30)]); }
    q += [[x, y - tf], [x, y], [-x, y], [-x, y - tf]];
    for i in 0..=3 { q.push([-a - r + r * sind(i * 30), y - tf - r + r * cosd(i * 30)]); }
    for i in 0..=3 { q.push([-a - r + r * cosd(i * 30), -y + tf + r - r * sind(i * 30)]); }
    q.push([-x, -y + tf]);
    polygon(q)
}
"""
FEET = """
let k = 0.0;
if p.Base_Plate {
    // a base plate on its bolts
    k = p.Plate_Thickness;
    let a = w / 2 + 75;
    let b = d / 2 + 75;
    o.push(bx(-a, -b, 0, a, b, k).material($Steel));
    for x in [-1, 1] { for y in [-1, 1] { o.push(cyl(x * (a - 35), y * (b - 35), 12, k, k + 45).material($Steel)); o.push(extrude(ngon(20, 6), k, k + 16).move(x * (a - 35), y * (b - 35), 0).material($Steel)); } }
}
"""
PLATE = "~Height=3000, ?Base Plate=yes, Plate Thickness=25"
family(SC, "Steel H Column", f"Width=200, Depth=200, Web=9, Flange=15, Fillet=18, {PLATE}, @Steel=Galvanized Steel", I_SECTION + FEET + """
o.push(extrude(i_section(w, d, p.Web, p.Flange, p.Fillet), k, h).material($Steel));
""", "HEB 160: Width=160, Depth=160, Web=8, Flange=13, Fillet=15; HEB 200: ; HEB 240: Width=240, Depth=240, Web=10, Flange=17, Fillet=21; HEB 300: Width=300, Depth=300, Web=11, Flange=19, Fillet=27; HEA 200: Depth=190, Web=6, Flange=10")

family(SC, "Steel Box Column", f"Width=200, Depth=200, Wall=10, {PLATE}, @Steel=Galvanized Steel", FEET + """
let e = p.Wall;
o.push(extrude(rounded_rect(w, d, e * 1.5).move(-w / 2, -d / 2).hole(rounded_rect(w - 2 * e, d - 2 * e, e * 0.7).move(-w / 2 + e, -d / 2 + e)), k, h).material($Steel));
""", "SHS 100 x 6: Width=100, Depth=100, Wall=6; SHS 200 x 10: ; RHS 300 x 200 x 10: Width=300")

family(SC, "Steel Tube Column", f"Diameter=219, Wall=10, {PLATE}, @Steel=Galvanized Steel", """
let w = p.Diameter;
let d = p.Diameter;
""" + FEET + """
o.push(extrude(ngon(w / 2, 32).hole(ngon(w / 2 - p.Wall, 32)), k, h).material($Steel));
""", "CHS 114 x 6: Diameter=114, Wall=6; CHS 219 x 10: ; CHS 324 x 12: Diameter=324, Wall=12")

family(SC, "Steel Cruciform Column", f"Width=300, Depth=300, Web=11, Flange=11, {PLATE}, @Steel=Galvanized Steel", """
// two I sections crossed, one of them split either side of the other's web
""" + FEET + """
let a = w / 2;
let b = d / 2;
let f = p.Flange;
let t = p.Web / 2;
let q = 75;
o.push(extrude(polygon([[-t, -b + f], [t, -b + f], [t, -t], [a - f, -t], [a - f, t], [t, t], [t, b - f], [-t, b - f], [-t, t], [-a + f, t], [-a + f, -t], [-t, -t]]), k, h).material($Steel));
for s in [-1, 1] {
    o.push(bx(-q, min(s * b, s * (b - f)), k, q, max(s * b, s * (b - f)), h).material($Steel));
    o.push(bx(min(s * a, s * (a - f)), -q, k, max(s * a, s * (a - f)), q, h).material($Steel));
}
""", "300: ; 400: Width=400, Depth=400, Web=14, Flange=14")

family(SC, "Steel Laced Column", f"Width=400, Depth=200, Web=9, Flange=11, {PLATE}, @Steel=Galvanized Steel", """
// two channels, back to back apart, laced together
""" + FEET + """
let c = 75;
for s in [-1, 1] {
    let a = s * w / 2;
    let u = polygon([[0, -d / 2], [c, -d / 2], [c, -d / 2 + p.Flange], [p.Web, -d / 2 + p.Flange], [p.Web, d / 2 - p.Flange], [c, d / 2 - p.Flange], [c, d / 2], [0, d / 2]]);
    let u = extrude(u, k, h);
    o.push((if s == 1 { u.mirror_x() } else { u }).move(a, 0, 0).material($Steel));
}
let n = max(floor((h - 200) / (w - 60)).to_int(), 1);
let e = (h - 200 - k) / n;
for y in [-d / 2 - 5, d / 2 + 5] { for i in 0..n { let s = if i % 2 == 0 { 1 } else { -1 };
    o.push(sweep(rect(-25, -5, 25, 5), [[-s * (w / 2 - 38), y, k + 100 + e * i], [s * (w / 2 - 38), y, k + 100 + e * (i + 1)]]).material($Steel)); } }
""", "400: ; 600: Width=600, Depth=260")

family(SC, "Y-Branch Steel Column", "Diameter=273, Branch Spread=1600, Fork Height=2200, ~Height=4000, #Branches=4, @Steel=White Steel", """
let r = p.Diameter / 2;
let f = min(p.Fork_Height, h - 300);
o.push(cyl(0, 0, r + 110, 0, 30).material($Steel));
o.push(leg([0, 0, 30], [0, 0, f], r, r * 0.92).material($Steel));
o.push(lathe([[r * 0.9, f - 40], [r * 1.15, f], [r * 0.95, f + 70], [r * 0.4, f + 110]]).material($Steel));
let n = max(p.Branches, 2);
for i in 0..n {
    let a = 45 + i * 360.0 / n;
    let x = p.Branch_Spread / 2 * cosd(a);
    let y = p.Branch_Spread / 2 * sind(a);
    o.push(leg([x * 0.05, y * 0.05, f + 20], [x, y, h - 20], r * 0.55, r * 0.34).material($Steel));
    o.push(cyl(x, y, 110, h - 20, h).material($Steel));
}
""", "Four Branches: ; Three Branches: Branches=3; Two Branches: Branches=2")

family(CC, "Rectangular Concrete Column", "Width=400, Depth=400, Chamfer=15, ~Height=3000, @Concrete=Cast Concrete", """
let c = max(p.Chamfer, 0.5);
let a = w / 2;
let b = d / 2;
o.push(extrude(polygon([[-a + c, -b], [a - c, -b], [a, -b + c], [a, b - c], [a - c, b], [-a + c, b], [-a, b - c], [-a, -b + c]]), h).material($Concrete));
""", "300 x 300: Width=300, Depth=300; 400 x 400: ; 600 x 300: Width=600, Depth=300; 600 x 600: Width=600, Depth=600")

family(CC, "Round Concrete Column", "Diameter=450, ~Height=3000, @Concrete=Cast Concrete", """
o.push(extrude(ngon(p.Diameter / 2, 40), h).material($Concrete));
""", "300: Diameter=300; 450: ; 600: Diameter=600; 800: Diameter=800")

family(CC, "Flared Head Column", "Diameter=450, Head Diameter=1500, Head Height=600, Drop Thickness=150, ~Height=3200, @Concrete=Cast Concrete", """
let r = p.Diameter / 2;
let q = p.Head_Diameter / 2;
let t = h - p.Drop_Thickness;
o.push(cyl(0, 0, r, 0, t - p.Head_Height).material($Concrete));
""", "450: ; 600: Diameter=600, Head Diameter=1900, Head Height=750",
       symbols=over("Head Diameter / 2 + 200") + [arc(0, 0, "Head Diameter / 2", 0, 360, style="Overhead Lines")], hidden="""
let r = p.Diameter / 2;
let q = p.Head_Diameter / 2;
let t = h - p.Drop_Thickness;
o.push(lathe([[r, t - p.Head_Height], [r + (q - r) * 0.12, t - p.Head_Height * 0.6], [r + (q - r) * 0.42, t - p.Head_Height * 0.25], [q, t]]).material($Concrete));
o.push(bx(-q - 200, -q - 200, t, q + 200, q + 200, h).material($Concrete));
""")

family(CC, "L Concrete Column", "Width=700, Depth=700, Thickness=250, ~Height=3000, @Concrete=Cast Concrete", """
let k = p.Thickness;
let a = w / 2;
let b = d / 2;
o.push(extrude(polygon([[-a, -b], [a, -b], [a, -b + k], [-a + k, -b + k], [-a + k, b], [-a, b]]), h).material($Concrete));
""", "700 x 250: ; 900 x 300: Width=900, Depth=900, Thickness=300")

family(CC, "Corbel Precast Column", "Width=400, Depth=400, Corbel Reach=300, Corbel Depth=400, Corbel Top=3000, ?Both Sides=yes, ~Height=6000, @Concrete=Cast Concrete", """
o.push(extrude(rect(-w / 2, -d / 2, w / 2, d / 2), h).material($Concrete));
let z = min(p.Corbel_Top, h);
let c = slab(polygon([[w / 2, z - p.Corbel_Depth], [w / 2 + p.Corbel_Reach, z - p.Corbel_Depth * 0.5], [w / 2 + p.Corbel_Reach, z], [w / 2, z]]), -d / 2, d / 2);
o.push(c.material($Concrete));
if p.Both_Sides { o.push(c.mirror_x().material($Concrete)); }
""", "Both Sides: ; One Side: Both Sides=no")

family(CC, "Leaning V Column", "Width=1800, Diameter=350, ~Height=3500, @Concrete=Cast Concrete", """
let r = p.Diameter / 2;
for s in [-1, 1] { o.push(leg([s * r * 0.9, 0, 100], [s * (w / 2 - r), 0, h], r, r * 0.8).material($Concrete)); }
o.push(rbox(-r * 2.4, -r * 1.4, 0, r * 2.4, r * 1.4, 110, r).material($Concrete));
""", "350: ; 500: Diameter=500, Width=2600")

# Decorative
FLUTED = """
// A shaft with flutes, narrowing and swelling a little as it rises
fn shaft(r, z0, z1, flutes, deep) {
    let rings = [];
    for i in 0..=8 {
        let k = i / 8.0;
        let e = r * (1 - 0.15 * k * k);
        let q = [];
        for j in 0..(flutes * 8) { let a = j * 45.0 / flutes; let c = (1 - cosd(j * 45)) / 2; q.push([(e - deep * c) * cosd(a), (e - deep * c) * sind(a), z0 + (z1 - z0) * k]); }
        rings.push(q);
    }
    stack(rings)
}
"""
family(DC, "Doric Column", "Diameter=450, ~Height=3600, #Flutes=20, @Stone=Pale Stone", FLUTED + """
let r = p.Diameter / 2;
let top = h - r * 0.95;
o.push(shaft(r, 0, top, max(p.Flutes, 6), r * 0.05));
o = mt(o, $Stone);
""", "450: ; 600: Diameter=600; Terracotta 350: Diameter=350, Stone=Terracotta", symbols=over("0.635 * Diameter"), hidden="""
let r = p.Diameter / 2;
let top = h - r * 0.95;
// necking, a cushion swelling out, and the square slab
o.push(lathe([[r * 0.86, top], [r * 0.90, top + r * 0.08], [r * 0.87, top + r * 0.16], [r * 1.0, top + r * 0.32], [r * 1.18, top + r * 0.46], [r * 1.24, top + r * 0.54]]));
o.push(bx(-r * 1.27, -r * 1.27, top + r * 0.54, r * 1.27, r * 1.27, h));
o = mt(o, $Stone);
""")

family(DC, "Ionic Column", "Diameter=400, ~Height=3600, #Flutes=20, @Stone=Pale Stone", FLUTED + """
let r = p.Diameter / 2;
let b = r * 1.0;
let top = h - r * 0.85;
o.push(bx(-r * 1.38, -r * 1.38, 0, r * 1.38, r * 1.38, b * 0.34));
o.push(lathe([[r * 1.30, b * 0.34], [r * 1.38, b * 0.46], [r * 1.30, b * 0.58], [r * 1.14, b * 0.62], [r * 1.11, b * 0.74], [r * 1.18, b * 0.78], [r * 1.24, b * 0.86], [r * 1.16, b * 0.94], [r * 1.02, b]]));
o.push(shaft(r, b, top, max(p.Flutes, 6), r * 0.05));
o = mt(o, $Stone);
""", "400: ; 550: Diameter=550", symbols=over("0.58 * Diameter"), hidden="""
let r = p.Diameter / 2;
let top = h - r * 0.85;
o.push(lathe([[r * 0.86, top], [r * 1.0, top + r * 0.12], [r * 0.95, top + r * 0.28]]));
// the volutes: a spiral on each corner, front and back joined by its roll
for s in [-1, 1] {
    o.push(cyl(0, 0, r * 0.42, -r * 0.92, r * 0.92).rotate_x(90).move(s * r * 1.02, 0, top + r * 0.20));
    for y in [-1, 1] {
        let path = [];
        for i in 0..=22 { let a = 90 + s * -1 * i * 36; let e = r * 0.36 * (1 - i / 26.0); path.push([s * r * 1.02 + e * cosd(a), y * r * 0.94, top + r * 0.20 + e * sind(a)]); }
        o.push(sweep(ngon(r * 0.045, 6), path));
    }
}
o.push(bx(-r * 1.1, -r * 0.92, top + r * 0.28, r * 1.1, r * 0.92, top + r * 0.6));
o.push(bx(-r * 1.16, -r * 1.05, top + r * 0.6, r * 1.16, r * 1.05, h));
o = mt(o, $Stone);
""")

family(DC, "Leaf Capital Column", "Diameter=400, ~Height=3800, #Flutes=20, @Stone=Pale Stone", FLUTED + """
let r = p.Diameter / 2;
let b = r * 0.9;
let top = h - r * 2.3;
o.push(bx(-r * 1.38, -r * 1.38, 0, r * 1.38, r * 1.38, b * 0.36));
o.push(lathe([[r * 1.32, b * 0.36], [r * 1.38, b * 0.5], [r * 1.28, b * 0.64], [r * 1.12, b * 0.7], [r * 1.2, b * 0.85], [r * 1.02, b]]));
o.push(shaft(r, b, top, max(p.Flutes, 6), r * 0.05));
o = mt(o, $Stone);
""", "400: ; 550: Diameter=550", hidden="""
let r = p.Diameter / 2;
let top = h - r * 2.3;
o.push(lathe([[r * 0.86, top - 5], [r * 0.95, top + r * 0.07], [r * 0.84, top + r * 0.14], [r * 0.86, top + r * 1.2], [r * 1.15, top + r * 2.0]]));
// two rows of plain leaves, their tips curling out
fn blade(r, z, up, wide, tip) {
    stack([[[r, -wide, z], [r + 14, -wide, z], [r + 14, wide, z], [r, wide, z]], [[r + 10, -wide * 1.1, z + up * 0.6], [r + 28, -wide * 0.9, z + up * 0.6], [r + 28, wide * 0.9, z + up * 0.6], [r + 10, wide * 1.1, z + up * 0.6]],
        [[r + tip * 0.6, -wide * 0.6, z + up], [r + tip * 0.8, -wide * 0.5, z + up * 0.96], [r + tip * 0.8, wide * 0.5, z + up * 0.96], [r + tip * 0.6, wide * 0.6, z + up]]].map(|q| { let k = q; k }))
}
for i in 0..8 { o.push(blade(r * 0.84, top + r * 0.14, r * 0.85, r * 0.27, r * 0.42).rotate_z(i * 45)); o.push(blade(r * 0.84, top + r * 0.14, r * 1.55, r * 0.27, r * 0.55).rotate_z(i * 45 + 22.5)); }
for i in 0..4 { o.push(rod([[r * 0.8 * cosd(45 + i * 90), r * 0.8 * sind(45 + i * 90), top + r * 1.3], [r * 1.45 * cosd(45 + i * 90), r * 1.45 * sind(45 + i * 90), top + r * 1.95]], r * 0.12)); }
o.push(extrude(polygon([[-r * 1.3, -r * 1.3], [0, -r * 1.1], [r * 1.3, -r * 1.3], [r * 1.1, 0], [r * 1.3, r * 1.3], [0, r * 1.1], [-r * 1.3, r * 1.3], [-r * 1.1, 0]]), h - r * 0.3, h));
o = mt(o, $Stone);
""")

family(DC, "Tuscan Column", "Diameter=350, ~Height=2700, @Stone=White Lacquer", """
let r = p.Diameter / 2;
o.push(bx(-r * 1.35, -r * 1.35, 0, r * 1.35, r * 1.35, r * 0.4));
o.push(lathe([[r * 1.28, r * 0.4], [r * 1.35, r * 0.55], [r * 1.28, r * 0.7], [r * 1.05, r * 0.78], [r, r * 0.95], [r, h * 0.33], [r * 0.97, h * 0.55], [r * 0.84, h - r * 1.2], [r * 0.95, h - r * 1.12], [r * 0.84, h - r * 1.04], [r * 0.86, h - r * 0.7], [r * 1.18, h - r * 0.36]]));
o = mt(o, $Stone);
""", "350: ; 250 Porch: Diameter=250; 450 Stone: Diameter=450, Stone=Pale Stone", hidden="""
let r = p.Diameter / 2;
o.push(bx(-r * 1.25, -r * 1.25, h - r * 0.36, r * 1.25, r * 1.25, h).material($Stone));
""")

family(DC, "Barley Twist Column", "Diameter=300, ~Height=2700, #Turns=4, @Stone=Terracotta", """
let r = p.Diameter / 2;
o.push(lathe([[r * 1.3, 0], [r * 1.3, r * 0.5], [r * 1.05, r * 0.65], [r * 1.15, r * 0.85], [r * 0.9, r]]));
let n = max(p.Turns, 1) * 16;
let rings = [];
for i in 0..=n {
    let k = i / (n * 1.0);
    let a = k * 360 * max(p.Turns, 1);
    let q = [];
    for j in 0..20 { let b = j * 18; let e = r * 0.72 + r * 0.24 * cosd(2 * (b - a)); q.push([e * cosd(b), e * sind(b), r + (h - 2 * r) * k]); }
    rings.push(q);
}
o.push(stack(rings));
o = mt(o, $Stone);
""", "300 Terracotta: ; 220 Oak: Diameter=220, Turns=5, Stone=Oak", hidden="""
let r = p.Diameter / 2;
o.push(lathe([[r * 0.9, h - r], [r * 1.12, h - r * 0.85], [r * 0.95, h - r * 0.7], [r * 1.25, h - r * 0.35]]));
o.push(bx(-r * 1.3, -r * 1.3, h - r * 0.35, r * 1.3, r * 1.3, h));
o = mt(o, $Stone);
""")

family(DC, "Panelled Pilaster", "Width=450, Depth=120, ~Height=3000, @Body=White Lacquer", """
o.push(bx(-w / 2, -d, 0, w / 2, 0, 160));
o.push(bx(-w / 2 + 12, -d + 12, 160, w / 2 - 12, 0, 190));
let a = w / 2 - 30;
let y = -d + 30;
o.push(slab(rect(-a, 190, a, h - 220).hole(rect(-a + 60, 270, a - 60, h - 300)), y, 0));
o.push(bx(-a + 60, y + 18, 270, a - 60, 0, h - 300));
o.push(ring(-a + 75, 285, a - 75, h - 315, 14, y + 6, y + 18));
o.push(bx(-w / 2 + 18, -d + 18, h - 220, w / 2 - 18, 0, h - 190));
o.push(bx(-w / 2 + 28, -d + 28, h - 190, w / 2 - 28, 0, h - 110));
o.push(slab(polygon([[-w / 2 + 28, h - 110], [w / 2 - 28, h - 110], [w / 2 + 10, h - 50], [-w / 2 - 10, h - 50]]), -d - 10, 0));
o.push(bx(-w / 2 - 20, -d - 20, h - 50, w / 2 + 20, 0, h));
o = mt(o, $Body);
""", "450: ; 600 Stone: Width=600, Depth=160, Body=Pale Stone")

family(DC, "Faceted Column", "Diameter=450, ~Height=3000, #Sides=8, @Body=Cast Concrete", """
// facets that turn half a side at each storey of the shaft
let r = p.Diameter / 2;
let n = max(min(p.Sides, 24), 3);
let m = max(floor(h / (r * 3.2)).to_int(), 2);
let pts = [[0, 0, 0]];
for j in 0..=m { for i in 0..n { let a = (i + (j % 2) * 0.5) * 360.0 / n; let e = if j % 2 == 0 { r } else { r * 0.84 }; pts.push([e * cosd(a), e * sind(a), h * j / m]); } }
pts.push([0, 0, h]);
let faces = [];
let last = pts.len() - 1;
for i in 0..n { let k = (i + 1) % n;
    faces.push([0, 1 + k, 1 + i]);
    for j in 0..m { let a = 1 + j * n; let b = a + n;
        if j % 2 == 0 { faces.push([a + i, a + k, b + i]); faces.push([a + k, b + k, b + i]); }
        else { faces.push([a + i, a + k, b + k]); faces.push([a + i, b + k, b + i]); } }
    faces.push([last, last - n + i, last - n + k]); }
o.push(mesh(pts, faces).material($Body));
""", "Eight Sides: ; Six Sides Brass: Diameter=300, Sides=6, Body=Brass; Twelve Sides: Diameter=700, Sides=12")

family(DC, "Batten-Clad Column", "Width=400, Depth=400, ~Height=2800, @Battens=Oak, @Core=Black Ash", """
o.push(bx(-w / 2 + 25, -d / 2 + 25, 0, w / 2 - 25, d / 2 - 25, h).material($Core));
let run = |long| { let n = max(floor(long / 88.0).to_int(), 2); let q = []; for i in 0..n { q.push(-long / 2 + (i + 0.5) * long / n); } q };
for x in run.call(w - 50) { for y in [-d / 2, d / 2 - 25] { o.push(bx(x - 27, y, 20, x + 27, y + 25, h - 20).material($Battens)); } }
for y in run.call(d - 50) { for x in [-w / 2, w / 2 - 25] { o.push(bx(x, y - 27, 20, x + 25, y + 27, h - 20).material($Battens)); } }
""", "400: ; 600 Walnut: Width=600, Depth=600, Battens=Walnut")

family(DC, "Arcade Column", "Diameter=300, Arch Span=2400, ~Height=3600, Beam Depth=300, @Stone=Pale Stone", """
// a column and the springing of the arches either side: placed a span apart they make an arcade
let r = p.Diameter / 2;
let s = p.Arch_Span / 2;
let z = h - p.Beam_Depth - (s - r);
o.push(lathe([[r * 1.3, 0], [r * 1.3, r * 0.5], [r, r * 0.9], [r * 0.92, z - r * 0.9], [r * 1.25, z - r * 0.35], [r * 1.25, z]]));
o.push(bx(-r, -r, z, r, r, h));
o = mt(o, $Stone);
""", "2400: ; 3000 Plaster: Arch Span=3000, Stone=White Lacquer",
       symbols=[line((f"-({a} / 2)", f"{y}Diameter / 2"), (f"{a} / 2", f"{y}Diameter / 2"), style="Overhead Lines") for a in ("Arch Span",) for y in ("", "-")],
       hidden="""
let r = p.Diameter / 2;
let s = p.Arch_Span / 2;
let e = s - r;
let z = h - p.Beam_Depth - e;
for k in [-1, 1] {
    let u = [[k * s, h], [k * r, h]];
    for i in 0..=18 { let a = i * 5; u.push([k * (s - e * cosd(a)), z + e * sind(a)]); }
    if k == -1 { u.reverse(); }
    o.push(slab(polygon(u), -r, r));
}
o = mt(o, $Stone);
""")

def beam(folder, name, ps, code, ty):
    """A beam drawn with its top at 0, raised to where it stands. A plan cuts under it, so its symbol is its edges, overhead
    (a plan shows a generic model over its cut, so the solid itself is left out of plans)."""
    x, y = "Length / 2", "Width / 2"
    ring = [(f"-{x}", f"-{y}"), (x, f"-{y}"), (x, y), (f"-{x}", y), (f"-{x}", f"-{y}")]
    family(folder, name, ps.replace("~Length", "~Top Height=3000, ~Length"), "", ty, hidden=code + "\no = mv(o, 0, 0, p.Top_Height);",
           symbols=[line(*ring, style="Overhead Lines")])


# Beams: the section stands in y and z, and runs along x
RUN = """
// A section drawn in y (across) and z (up, its top at 0), run along x from -l / 2 to l / 2
fn run(profile, l) { extrude(profile, l).rotate_x(90).rotate_z(90).move(-l / 2, 0, 0) }
"""
beam(SB, "I Beam", "Width=150, Depth=300, Web=7, Flange=11, Fillet=15, ~Length=5000, @Steel=Galvanized Steel", I_SECTION + RUN + """
o.push(run(i_section(w, d, p.Web, p.Flange, p.Fillet).move(0, -d / 2), p.Length).material($Steel));
""", "IPE 200: Width=100, Depth=200, Web=6, Flange=9, Fillet=12; IPE 300: ; IPE 400: Width=180, Depth=400, Web=9, Flange=14, Fillet=21; HEA 240: Width=240, Depth=230, Web=8, Flange=12, Fillet=21; HEB 300: Width=300, Web=11, Flange=19, Fillet=27")

beam(SB, "Channel Beam", "Width=75, Depth=200, Web=9, Flange=11, ~Length=4000, @Steel=Galvanized Steel", RUN + """
let f = p.Flange;
let t = p.Web;
let a = w / 2;
o.push(run(polygon([[-a, -d], [a, -d], [a, -d + f], [-a + t, -d + f], [-a + t, -f], [a, -f], [a, 0], [-a, 0]]), p.Length).material($Steel));
""", "UPN 200: ; UPN 300: Width=100, Depth=300, Web=10, Flange=16; UPN 120: Width=55, Depth=120, Web=7, Flange=9")

beam(SB, "Angle Beam", "Width=100, Depth=100, Thickness=10, ~Length=3000, @Steel=Galvanized Steel", RUN + """
let t = p.Thickness;
let a = w / 2;
o.push(run(polygon([[-a, -d], [a, -d], [a, -d + t], [-a + t, -d + t], [-a + t, 0], [-a, 0]]), p.Length).material($Steel));
""", "L 100 x 10: ; L 150 x 100 x 12: Width=100, Depth=150, Thickness=12; L 60 x 6: Width=60, Depth=60, Thickness=6")

beam(SB, "Tee Beam", "Width=150, Depth=150, Web=9, Flange=12, ~Length=3000, @Steel=Galvanized Steel", RUN + """
let a = w / 2;
let t = p.Web / 2;
o.push(run(polygon([[-t, -d], [t, -d], [t, -p.Flange], [a, -p.Flange], [a, 0], [-a, 0], [-a, -p.Flange], [-t, -p.Flange]]), p.Length).material($Steel));
""", "T 150: ; T 100: Width=100, Depth=100, Web=8, Flange=9")

beam(SB, "Hollow Section Beam", "Width=150, Depth=250, Wall=10, ~Length=5000, @Steel=Galvanized Steel", RUN + """
let e = p.Wall;
o.push(run(rounded_rect(w, d, e * 1.5).hole(rounded_rect(w - 2 * e, d - 2 * e, e * 0.7).move(e, e)).move(-w / 2, -d), p.Length).material($Steel));
""", "RHS 250 x 150: ; SHS 150: Depth=150, Wall=8; RHS 400 x 200: Width=200, Depth=400, Wall=12")

beam(SB, "Cellular Beam", "Width=180, Depth=600, Web=10, Flange=14, Opening Diameter=400, Opening Spacing=600, ~Length=9000, @Steel=Galvanized Steel", """
let l = p.Length;
let t = p.Web / 2;
let r = min(p.Opening_Diameter, d - 2 * p.Flange - 80) / 2;
let e = max(p.Opening_Spacing, 2 * r + 60);
let n = floor((l - 200) / e).to_int();
let web = rect(-l / 2, -d + p.Flange, l / 2, -p.Flange);
for i in 0..n { web = web.hole(ngon(r, 20).move((i - (n - 1) / 2.0) * e, -d / 2)); }
o.push(slab(web, -t, t));
for z in [-d, -p.Flange] { o.push(bx(-l / 2, -w / 2, z, l / 2, w / 2, z + p.Flange)); }
o = mt(o, $Steel);
""", "600: ; 450: Depth=450, Width=150, Opening Diameter=300, Opening Spacing=450, Web=9, Flange=12")

beam(SB, "Steel Truss", "Depth=900, Width=120, Diagonal=70, Panel=900, ~Length=9000, @Steel=White Steel", """
let l = p.Length;
let c = w / 2;
let g = p.Diagonal / 2;
for z in [-2 * c, -d] { o.push(bx(-l / 2, -c, z, l / 2, c, z + 2 * c)); }
// a Warren truss with posts, of an even number of panels
let n = max(floor(l / max(p.Panel, 300.0) / 2 + 0.5).to_int(), 1) * 2;
let e = l / n;
for i in 0..n { let up = i % 2 == 0;
    let a = [-l / 2 + e * i, 0, if up { -d + c } else { -c }];
    let b = [-l / 2 + e * (i + 1), 0, if up { -c } else { -d + c }];
    o.push(sweep(rect(-g, -g, g, g), [a, b])); }
for i in 0..=n { let x = min(max(-l / 2 + e * i, -l / 2 + g), l / 2 - g); o.push(bx(x - g * 0.8, -g * 0.8, -d + 2 * c, x + g * 0.8, g * 0.8, -2 * c)); }
o = mt(o, $Steel);
""", "900: ; 1500: Depth=1500, Panel=1500, Width=160, Diagonal=90")

beam(CB, "Rectangular Concrete Beam", "Width=300, Depth=500, Chamfer=15, ~Length=5000, @Concrete=Cast Concrete", RUN + """
let c = max(p.Chamfer, 0.5);
let a = w / 2;
o.push(run(polygon([[-a + c, -d], [a - c, -d], [a, -d + c], [a, 0], [-a, 0], [-a, -d + c]]), p.Length).material($Concrete));
""", "200 x 400: Width=200, Depth=400; 300 x 500: ; 400 x 800: Width=400, Depth=800")

beam(CB, "Precast T Beam", "Width=1200, Depth=700, Web=250, Slab=150, ~Length=9000, @Concrete=Cast Concrete", RUN + """
let a = w / 2;
let t = p.Web / 2;
let s = p.Slab;
o.push(run(polygon([[-t, -d], [t, -d], [t + 20, -s - 40], [t + 60, -s], [a, -s + 20], [a, 0], [-a, 0], [-a, -s + 20], [-t - 60, -s], [-t - 20, -s - 40]]), p.Length).material($Concrete));
""", "1200 x 700: ; 900 x 500: Width=900, Depth=500, Web=200, Slab=120")

beam(CB, "Ledger Beam", "Width=300, Depth=600, Ledge=150, Ledge Depth=250, ?Both Sides=yes, ~Length=6000, @Concrete=Cast Concrete", RUN + """
let a = w / 2;
let e = p.Ledge;
let k = p.Ledge_Depth;
let b = if p.Both_Sides { [[-a, 0], [-a, -d + k], [-a - e, -d + k], [-a - e, -d]] } else { [[-a, 0], [-a, -d]] };
o.push(run(polygon([[a + e, -d], [a + e, -d + k], [a, -d + k], [a, 0]] + b), p.Length).material($Concrete));
""", "Inverted T 600: ; L 600: Both Sides=no; Inverted T 800: Depth=800, Width=400, Ledge Depth=350")

beam(CB, "Precast I Girder", "Width=600, Depth=1200, Web=180, Top Flange=700, ~Length=15000, @Concrete=Cast Concrete", RUN + """
let a = w / 2;
let b = p.Top_Flange / 2;
let t = p.Web / 2;
o.push(run(polygon([[-a, -d], [a, -d], [a, -d + 150], [t, -d + 320], [t, -280], [b, -130], [b, 0], [-b, 0], [-b, -130], [-t, -280], [-t, -d + 320], [-a, -d + 150]]), p.Length).material($Concrete));
""", "1200: ; 900: Depth=900, Width=500, Top Flange=500")

beam(CB, "Haunched Concrete Beam", "Width=350, Depth=500, Haunch Depth=350, Haunch Length=1200, ~Length=8000, @Concrete=Cast Concrete", """
let l = p.Length / 2;
let e = min(p.Haunch_Length, l - 100);
let k = d + p.Haunch_Depth;
o.push(slab(polygon([[-l, -k], [-l + e * 0.25, -k], [-l + e, -d], [l - e, -d], [l - e * 0.25, -k], [l, -k], [l, 0], [-l, 0]]), -w / 2, w / 2).material($Concrete));
""", "500: ; 700: Width=400, Depth=700, Haunch Depth=500")

beam(TB, "Solid Timber Beam", "Width=100, Depth=240, ~Length=4000, @Timber=Oak", RUN + """
let a = w / 2;
o.push(run(polygon([[-a + 5, -d], [a - 5, -d], [a, -d + 5], [a, 0], [-a, 0], [-a, -d + 5]]), p.Length).material($Timber));
""", "50 x 200: Width=50, Depth=200; 100 x 240: ; 200 x 300: Width=200, Depth=300")

beam(TB, "Glulam Beam", "Width=160, Depth=480, ~Length=8000, @Timber=Birch", """
o.push(bx(-p.Length / 2, -w / 2, -d, p.Length / 2, w / 2, 0).material($Timber));
""", "160 x 480: ; 200 x 800: Width=200, Depth=800; 120 x 320: Width=120, Depth=320")

beam(TB, "Curved Glulam Beam", "Width=180, Depth=600, Rise=1200, ~Length=10000, @Timber=Birch", """
// an arch, its feet level with 0
let l = p.Length / 2;
let v = min(max(p.Rise, 50.0), l * 0.95);
let r = (l * l + v * v) / (2 * v);
let a = atan(l / (r - v)) * 180 / PI();
let q = [];
for i in 0..=30 { let b = 90 + a - a * i / 15.0; q.push([r * cosd(b), r * sind(b) - (r - v)]); }
for i in 0..=30 { let b = 90 - a + a * i / 15.0; q.push([(r - d) * cosd(b), (r - d) * sind(b) - (r - v)]); }
q.reverse();
o.push(slab(polygon(q), -w / 2, w / 2).material($Timber));
""", "180 x 600: ; 220 x 900: Rise=2400, Depth=900, Width=220")

beam(TB, "Timber I-Joist", "Width=60, Depth=300, Flange=40, Web=10, ~Length=5000, @Flanges=Birch, @Web Board=Oak", """
let l = p.Length / 2;
let f = p.Flange;
for z in [-d, -f] { o.push(bx(-l, -w / 2, z, l, w / 2, z + f).material($Flanges)); }
o.push(bx(-l, -p.Web / 2, -d + f, l, p.Web / 2, -f).material(p.Web_Board_Material));
""", "240: Depth=240; 300: ; 400: Depth=400, Width=90")

beam(TB, "Decorative Ceiling Beam", "Width=180, Depth=200, ~Length=4000, @Timber=Walnut", RUN + """
// hewn: its edges chopped, a chamfer stopped short of its ends
let a = w / 2;
o.push(run(polygon([[-a + 22, -d], [a - 22, -d], [a, -d + 22], [a, 0], [-a, 0], [-a, -d + 22]]), max(p.Length - 500, 200)).material($Timber));
for s in [-1, 1] { let x0 = s * max(p.Length - 500, 200) / 2; let x1 = s * p.Length / 2; if abs(x1 - x0) > 1 { o.push(bx(min(x0, x1), -a, -d, max(x0, x1), a, 0).material($Timber)); } }
""", "180 x 200: ; 140 x 140 Oak: Width=140, Depth=140, Timber=Oak")
