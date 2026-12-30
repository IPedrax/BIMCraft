"""What makes power or heat from the sun and the wind, for a house. An array faces -y (south on a plan north up) and rises toward +y.
One for a pitched roof has the roof's surface through the origin, at the middle of its lower edge, rising by `Roof Pitch`."""
from connections import cold, conduit, data, earth, pipe, power
from kit import arc, family, high

SUN, WIND = "Renewables/Solar", "Renewables/Wind"
MODULE = "Panel Width=1134, Panel Length=1762"
# A panel lying at z = 0, its lower left corner at (x, y): frame, glass, cells. Six solids of cells a panel, for a light array
PV = """
fn pv(x, y, w, l, frame, cells) {
    let q = [extrude(rect(0, 0, w, l).hole(rect(12, 12, w - 12, l - 12)), -30, 3).material(frame)];
    let c = (w - 36.0) / 3; let k = (l - 44.0) / 2;
    // its back in halves too: a plan covers a solid with another whose top is higher, wherever that top is
    for j in 0..2 { q.push(bx(12, if j == 0 { 12 } else { l / 2.0 }, -14, w - 12, if j == 0 { l / 2.0 } else { l - 12 }, -10).material("White Lacquer")); }
    for i in 0..3 { for j in 0..2 { q.push(bx(18 + i * c + 2, 18 + j * (k + 8), -10, 18 + (i + 1) * c - 2, 18 + j * (k + 8) + k, 0).material(cells)); } }
    q.map(|s| s.move(x, y, 0))
}
fn tilt(s, a, y, z) { s.map(|q| if type_of(q) == "array" { tilt(q, a, y, z) } else { q.rotate_x(a).move(0, y, z) }) }
"""
OUTPUT = "DC output"
W = "(Columns * (Panel Width + 20) - 20)"
FRAME = "@Frame=Black Steel, @Cells=Solar Cell, @Rail=Galvanized Steel"

family(SUN, "Pitched Roof Solar Array", f"{MODULE}, #Rows=2, #Columns=4, #Roof Pitch=30, Roof Gap=110, {FRAME}", PV + """
let a = p.Panel_Width;
let l = p.Panel_Length;
let n = max(p.Columns, 1);
let m = max(p.Rows, 1);
let all = n * (a + 20) - 20.0;
let q = [];
for i in 0..n { for k in 0..m { q.push(pv(-all / 2 + i * (a + 20), k * (l + 20), a, l, $Frame, $Cells)); } }
// two rails under each row, on hooks from the roof
for k in 0..m { for e in [0.22, 0.78] { let y = k * (l + 20) + e * l; q.push(bx(-all / 2 - 60, y - 20, -70, all / 2 + 60, y + 20, -30).material($Rail));
    let c = max((all / 1200.0).round().to_int(), 1) + 1; for i in 0..c { let x = -all / 2 + 80 + i * (all - 160) / max(c - 1, 1); q.push(bx(x - 15, y - 60, -p.Roof_Gap, x + 15, y + 20, -70).material($Rail)); } } }
q.push(bx(-all / 2 + 40, 60, -75, -all / 2 + 200, 180, -31).material($Frame));
o.push(tilt(q, p.Roof_Pitch, -p.Roof_Gap * sind(p.Roof_Pitch), p.Roof_Gap * cosd(p.Roof_Pitch)));
""", "2 x 4: ; 1 x 4: Rows=1; 2 x 6: Columns=6; 3 x 6: Rows=3, Columns=6; Single Panel: Rows=1, Columns=1; 2 x 4 at 45 Degrees: Roof Pitch=45",
       joins=[conduit(OUTPUT, (f"-{W} / 2 + 40", "120 * cos(Roof Pitch) - (Roof Gap - 53) * sin(Roof Pitch)", "120 * sin(Roof Pitch) + (Roof Gap - 53) * cos(Roof Pitch)"), "-x", 25, 0, flow="out"),
              earth((f"-{W} / 2 - 60", "Panel Length * 0.22 * cos(Roof Pitch) - (Roof Gap - 50) * sin(Roof Pitch)", "Panel Length * 0.22 * sin(Roof Pitch) + (Roof Gap - 50) * cos(Roof Pitch)"), "-x")])

family(SUN, "Flat Roof Solar Array", f"{MODULE}, #Rows=3, #Columns=4, #Tilt=12, Row Pitch=1700, {FRAME}, @Ballast=Cast Concrete", PV + """
// panels on their long sides, low, held down by blocks: nothing goes through the roof
let a = p.Panel_Length;
let l = p.Panel_Width;
let n = max(p.Columns, 1);
let m = max(p.Rows, 1);
let all = n * (a + 20) - 20.0;
let e = l * cosd(p.Tilt);
let up = l * sind(p.Tilt);
for k in 0..m {
    let y = (k - (m - 1) / 2.0) * p.Row_Pitch - e / 2;
    let q = []; for i in 0..n { q.push(pv(-all / 2 + i * (a + 20), 0, a, l, $Frame, $Cells)); }
    o.push(tilt(q, p.Tilt, y, 100));
    for i in 0..=n { let x = -all / 2 + i * (all - 40) / n; o.push(bx(x, y - 60, 0, x + 40, y + e + 140, 30).material($Rail)); o.push(bx(x, y + 30, 30, x + 40, y + 60, 75 + 30 * tand(p.Tilt)).material($Rail)); o.push(bx(x, y + e - 60, 30, x + 40, y + e - 30, 60 + up).material($Rail)); }
    for i in 0..n { let x = -all / 2 + (i + 0.5) * all / n; for s in [-1, 1] { o.push(bx(x + s * a * 0.33 - 200, y + e * 0.4, 30, x + s * a * 0.33 + 200, y + e * 0.4 + 200, 90).material($Ballast)); } }
    for i in 0..n { let x = -all / 2 + i * (a + 20); o.push(slab(rect(0, 34, a, 60 + up), 0, 3).move(x, y + e + 20, 0).material($Rail)); }
}
let y = -(m - 1) / 2.0 * p.Row_Pitch - e / 2;
o.push(bx(-all / 2 - 60, y, 0, -all / 2 - 20, y + (m - 1) * p.Row_Pitch + e, 40).material($Rail));
""", "3 x 4: ; 2 x 3: Rows=2, Columns=3; 5 x 8: Rows=5, Columns=8; Single Panel: Rows=1, Columns=1",
       joins=[conduit(OUTPUT, ("-(Columns * (Panel Length + 20) - 20) / 2 - 60", "-(Rows - 1) / 2 * Row Pitch", 20), "-x", 25, 0, flow="out"), earth(("-(Columns * (Panel Length + 20) - 20) / 2 - 40", "-(Rows - 1) / 2 * Row Pitch", 0))])

family(SUN, "Ground-Mounted Solar Array", f"{MODULE}, #Rows=2, #Columns=6, #Tilt=30, Lower Edge=700, {FRAME}", PV + """
let a = p.Panel_Width;
let l = p.Panel_Length;
let n = max(p.Columns, 1);
let m = max(p.Rows, 1);
let all = n * (a + 20) - 20.0;
let deep = m * (l + 20) - 20.0;
let t = p.Tilt;
let q = [];
for i in 0..n { for k in 0..m { q.push(pv(-all / 2 + i * (a + 20), k * (l + 20), a, l, $Frame, $Cells)); } }
for k in 0..m { for e in [0.22, 0.78] { let y = k * (l + 20) + e * l; q.push(bx(-all / 2 - 40, y - 25, -90, all / 2 + 40, y + 25, -30).material($Rail)); } }
let c = max((all / 2600.0).round().to_int(), 1) + 1;
let y0 = -deep * cosd(t) / 2;
// rafters in a length for each half panel, so the panels over them cover them in a plan
for i in 0..c { let x = -all / 2 + 300 + i * (all - 600) / (c - 1); for k in 0..(2 * m) { q.push(bx(x - 40, max(k * (l + 20) / 2.0, deep * 0.08), -190, x + 40, min((k + 1) * (l + 20) / 2.0, deep * 0.92), -90).material($Rail)); } }
o.push(tilt(q, t, y0, p.Lower_Edge));
// front and back posts, and a brace between
for i in 0..c { let x = -all / 2 + 300 + i * (all - 600) / (c - 1);
    let f = [0.2, 0.8].map(|k| [y0 + deep * k * cosd(t) + 140 * sind(t), p.Lower_Edge + deep * k * sind(t) - 140 * cosd(t)]);
    for q in f { o.push(bx(x - 40, q[0] - 40, -600, x + 40, q[0] + 40, q[1]).material($Rail)); }
    o.push(rod([[x, f[1][0], 150], [x, f[0][0], f[0][1] * 0.85]], 24).material($Rail)); }
let x = -all / 2 + 300;
let y = y0 + deep * 0.8 * cosd(t) + 140 * sind(t);
o.push(bx(x - 160, y + 40, 700, x + 160, y + 220, 1200).material("White Steel"));
""", "2 x 6: ; 2 x 10: Columns=10; 1 x 4: Rows=1, Columns=4; 2 x 6 at 45 Degrees: Tilt=45",
       joins=[conduit(OUTPUT, (f"-{W} / 2 + 300", "(Rows * (Panel Length + 20) - 20) * cos(Tilt) * 0.3 + 140 * sin(Tilt) + 130", 640), "-z", 40, 65, flow="out"), earth((f"-{W} / 2 + 380", "(Rows * (Panel Length + 20) - 20) * cos(Tilt) * 0.3 + 140 * sin(Tilt) + 130", 700))])


def tilted(y, z, t="Roof Pitch", off="Roof Gap"):
    """Where a point y up the slope and z over the collector's back stands, its back `off` over the roof."""
    return f"({y}) * cos({t}) - ({off} + {z}) * sin({t})", f"({y}) * sin({t}) + ({off} + {z}) * cos({t})"


COL = "(Collectors * (Collector Width + 60) - 60)"
family(SUN, "Flat-Plate Solar Collector", "Collector Width=1150, Collector Length=2050, #Collectors=2, #Roof Pitch=35, Roof Gap=80, Pipe Size=22, @Frame=Black Steel, @Absorber=Absorber, @Glass=Clear Glass, @Rail=Galvanized Steel", PV + """
let a = p.Collector_Width;
let l = p.Collector_Length;
let n = max(p.Collectors, 1);
let all = n * (a + 60) - 60.0;
let q = [];
for i in 0..n { let x = -all / 2 + i * (a + 60);
    q.push(extrude(rect(x, 0, x + a, l).hole(rect(x + 28, 28, x + a - 28, l - 28)), 0, 90).material($Frame));
    q.push(bx(x + 28, 28, 0, x + a - 28, l - 28, 62).material($Absorber));
    q.push(bx(x + 28, 28, 80, x + a - 28, l - 28, 84).material($Glass));
    for y in [70, l - 70] { q.push(cyl(0, 0, p.Pipe_Size / 2, -40, a + 40).rotate_y(90).move(x, y, 40).material("Copper")); } }
for y in [l * 0.2, l * 0.8] { q.push(bx(-all / 2 - 40, y - 20, -40, all / 2 + 40, y + 20, 0).material($Rail)); for i in 0..=n { let x = -all / 2 + 60 + i * (all - 120) / n; q.push(bx(x - 15, y - 60, -p.Roof_Gap, x + 15, y + 20, -40).material($Rail)); } }
o.push(tilt(q, p.Roof_Pitch, -p.Roof_Gap * sind(p.Roof_Pitch), p.Roof_Gap * cosd(p.Roof_Pitch)));
""", "Two Collectors: ; One Collector: Collectors=1; Three Collectors: Collectors=3; Two at 45 Degrees: Roof Pitch=45",
       joins=[pipe("Solar return, cool", "hydronic_return", "in", (f"-{COL} / 2 - 50", *tilted("70", "40")), "-x", "Pipe Size", 20),
              pipe("Solar flow, hot", "hydronic_supply", "out", (f"{COL} / 2 + 50", *tilted("Collector Length - 70", "40")), "+x", "Pipe Size", 20), data((f"{COL} / 2", *tilted("Collector Length - 200", "45")), "+x", "Temperature sensor")])

family(SUN, "Evacuated Tube Solar Collector", "#Tubes=20, Tube Spacing=80, Tube Length=1750, #Roof Pitch=35, Roof Gap=90, Pipe Size=22, @Glass=Absorber, @Manifold=Brushed Steel, @Rail=Galvanized Steel", PV + """
let n = max(p.Tubes, 2);
let l = p.Tube_Length;
let all = n * p.Tube_Spacing + 40.0;
let q = [];
for i in 0..n { let x = -all / 2 + 20 + (i + 0.5) * p.Tube_Spacing; q.push(extrude(ngon(29, 12), 0, l - 60).rotate_x(-90).move(x, 60, 45).material($Glass)); q.push(extrude(ngon(33, 12), 0, 45).rotate_x(-90).move(x, 30, 45).material("Black Steel")); }
q.push(rbox(-all / 2, 0, 0, all / 2, 150, 140, 30).rotate_x(0).move(0, l - 10, -25).material($Manifold));
q.push(bx(-all / 2, 20, 0, all / 2, 80, 20).material($Rail));
for x in [-all / 2 + 60, all / 2 - 100] { q.push(bx(x, 20, -30, x + 40, l + 130, 0).material($Rail)); for y in [200, l - 100] { q.push(bx(x, y, -p.Roof_Gap, x + 40, y + 60, -30).material($Rail)); } }
o.push(tilt(q, p.Roof_Pitch, -p.Roof_Gap * sind(p.Roof_Pitch), p.Roof_Gap * cosd(p.Roof_Pitch)));
""", "20 Tubes: ; 10 Tubes: Tubes=10; 30 Tubes: Tubes=30",
       joins=[pipe("Solar return, cool", "hydronic_return", "in", ("-(Tubes * Tube Spacing + 40) / 2 - 45", *tilted("Tube Length + 65", "45")), "-x", "Pipe Size", 50),
              pipe("Solar flow, hot", "hydronic_supply", "out", ("(Tubes * Tube Spacing + 40) / 2 + 45", *tilted("Tube Length + 65", "45")), "+x", "Pipe Size", 50)])

family(SUN, "Thermosiphon Solar Water Heater", "Tank Length=1300, Tank Diameter=520, Collector Length=1950, Collector Width=1000, #Collectors=1, #Tilt=35, @Tank=White Steel, @Frame=Galvanized Steel, @Absorber=Absorber, @Glass=Clear Glass", PV + """
// on a flat roof: the water rises from the collector into the tank behind its top by itself
let a = p.Collector_Width;
let l = p.Collector_Length;
let n = max(p.Collectors, 1);
let all = n * (a + 50) - 50.0;
let t = p.Tilt;
let y0 = -(l * cosd(t) + p.Tank_Diameter) / 2;
let q = [];
for i in 0..n { let x = -all / 2 + i * (a + 50); q.push(extrude(rect(x, 0, x + a, l).hole(rect(x + 28, 28, x + a - 28, l - 28)), 0, 85).material("Black Steel")); q.push(bx(x + 28, 28, 0, x + a - 28, l - 28, 58).material($Absorber)); q.push(bx(x + 28, 28, 76, x + a - 28, l - 28, 80).material($Glass)); }
let s = min(all / 2 - 100, p.Tank_Length / 2.0 - 140);
for x in [-s, s] { q.push(bx(x - 20, -20, -40, x + 20, l + 30, 0).material($Frame)); }
o.push(tilt(q, t, y0, 150));
let r = p.Tank_Diameter / 2.0;
let y = y0 + l * cosd(t) + r + 40;
let z = 150 + l * sind(t) + r * 0.55;
let g = p.Tank_Length / 2.0;
o.push(lathe([[r * 0.5, -g], [r * 0.94, -g + 25], [r, -g + 60], [r, g - 60], [r * 0.94, g - 25], [r * 0.5, g]]).rotate_y(90).move(0, y, z).material($Tank));
let s = min(all / 2 - 100, g - 140);
for x in [-s, s] {
    o.push(bx(x - 20, y0 + 20, 0, x + 20, y + r + 20, 30).material($Frame));
    for k in [y - r * 0.7, y + r * 0.7] { o.push(bx(x - 20, k - 20, 30, x + 20, k + 20, z - r * 0.6).material($Frame)); }
    o.push(bx(x - 20, y0 + 40, 30, x + 20, y0 + 80, 150 + 40 * tand(t)).material($Frame));
    o.push(rod([[x, y0 + 80, 40], [x, y - r * 0.7, z * 0.75]], 14).material($Frame)); }
// flow and return between them, at the two sides
let e = all / 2 + 45;
let c = y0 + l * cosd(t);
let run = |q| { let r = []; for i in 1..q.len() { r.push(rod([q[i - 1], q[i]], 13)); } r };
o.push(mt([run.call([[e - 60, c - 60 * cosd(t) - 40 * sind(t), 150 + (l - 60) * sind(t) + 40 * cosd(t)], [e, c - 60 * cosd(t) - 40 * sind(t), 150 + (l - 60) * sind(t) + 40 * cosd(t)], [e, y, z + r * 0.4], [min(e, g) - 40, y, z + r * 0.4]]),
    run.call([[-e + 60, y0 + 60 * cosd(t) - 40 * sind(t), 150 + 60 * sind(t) + 40 * cosd(t)], [-e, y0 + 60 * cosd(t) - 40 * sind(t), 150 + 60 * sind(t) + 40 * cosd(t)], [-e, y, z - r * 0.4], [-min(e, g) + 40, y, z - r * 0.4]])].reduce(|a, q| a + q, []), "Copper"));
""", "150 L: ; 200 L: Tank Length=1400, Tank Diameter=580, Collectors=2; 300 L: Tank Length=2000, Tank Diameter=580, Collectors=2",
       joins=[cold(("-Tank Length / 2 - 40", "(Collector Length * cos(Tilt) - Tank Diameter) / 2 + Tank Diameter / 2 + 40", "150 + Collector Length * sin(Tilt) + Tank Diameter * 0.275 - Tank Diameter * 0.12"), "-x", 20, 60),
              pipe("Hot water", "hot", "out", ("Tank Length / 2 + 40", "(Collector Length * cos(Tilt) - Tank Diameter) / 2 + Tank Diameter / 2 + 40", "150 + Collector Length * sin(Tilt) + Tank Diameter * 0.275 + Tank Diameter * 0.12"), "+x", 20, 60),
              power(("Tank Length / 2", "(Collector Length * cos(Tilt) - Tank Diameter) / 2 + Tank Diameter / 2 + 40", "150 + Collector Length * sin(Tilt) + Tank Diameter * 0.275 - Tank Diameter * 0.1"), "+x", 1500)])

family("Renewables/Power Equipment", "Solar Inverter", "Width=480, Depth=190, Height=590, Bottom Height=1100, @Case=White Steel, @Trim=Cast Iron", """
let b = p.Bottom_Height;
for i in 0..11 { let x = -w / 2 + 50 + i * (w - 100) / 10.0; o.push(bx(x - 3, -70, b + 30, x + 3, -12, b + h - 30).material($Trim)); }
o.push(bx(-w / 2 + 60, -12, b + 90, w / 2 - 60, 0, b + h - 90).material("Galvanized Steel"));
o.push(rbox(-w / 2, -d, b, w / 2, -70, b + h, 24).material($Case));
o.push(bx(-w / 2 + 24, -d - 3, b, w / 2 - 24, -d, b + 95).material($Trim));
o.push(bx(-70, -d - 3, b + h - 210, 70, -d, b + h - 130).material("Screen"));
o.push(cyl(0, 0, 22, 0, 30).rotate_y(90).move(w / 2, -d / 2 - 20, b + 60).material("Signal Red"));
""", "8 kW: ; 5 kW: Width=400, Height=480; 15 kW: Width=550, Depth=230, Height=720", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0)],
       joins=[conduit("DC from the array", ("-Width / 4", "-Depth / 2 - 20", "Bottom Height - 30"), "-z", 25, 35, flow="in"), conduit("AC output", ("Width / 4", "-Depth / 2 - 20", "Bottom Height - 30"), "-z", 25, 35, flow="out"),
              data((0, "-Depth / 2 - 20", "Bottom Height"), "-z"), earth(("Width * 0.38", "-Depth / 2 - 20", "Bottom Height"))])
family("Renewables/Power Equipment", "Home Battery", "Width=650, Depth=230, Height=1150, Base Height=60, @Case=White Lacquer, @Trim=Cast Iron", """
let b = p.Base_Height;
o.push(bx(-w / 2 + 25, -d + 25, 0, w / 2 - 25, -15, b).material($Trim));
o.push(rbox(-w / 2, -d, b, w / 2, 0, b + h, 32).material($Case));
for z in [b + h * 0.33, b + h * 0.66] { o.push(extrude(rect(-w / 2 - 0.6, -d + 20, w / 2 + 0.6, -20), z - 2, z + 2).material($Trim)); }
o.push(bx(-w / 2 + 40, -d - 2, b + h - 60, -w / 2 + 180, -d, b + h - 52).material("Moss Fabric"));
""", "10 kWh: ; 5 kWh: Height=650; 15 kWh: Height=1650", joins=[conduit("Battery supply", ("Width / 2 + 40", "-Depth / 2", "Base Height + Height - 120"), "+x", 25, 45), data(("Width / 2", "-Depth / 2", "Base Height + Height - 200"), "+x"), earth(("Width / 2", "-Depth / 2", "Base Height + Height - 260"), "+x")])

BASE = """
// the mast on its footing, or on a roof's plate
fn mast(h, r, plate, metal) {
    let q = [lathe([[r * 1.5, 0], [r * 1.25, h * 0.35], [r, h]]).material(metal), bx(-r * 2.6, -r * 2.6, 0, r * 2.6, r * 2.6, 20).material(metal)];
    for x in [-1, 1] { for y in [-1, 1] { q.push(cyl(x * r * 2.1, y * r * 2.1, 14, 20, 45).material("Cast Iron")); } }
    if plate > 0 { q.push(bx(-plate, -plate, -plate * 1.4, plate, plate, -1).material("Cast Concrete")); }
    q.push(bx(-90, -r * 1.5 - 90, 800, 90, -r * 1.2, 1150).material("White Steel"));
    q
}
"""
MAST = [conduit("Generator output", (0, "-Mast Radius * 1.5 - 55", 740), "-z", 32, 65, flow="out"), earth(("Mast Radius * 2.6", 0, 10), "+x")]
SWEEP = [arc(0, 0, "Rotor Diameter / 2", 0, 360, style="Overhead Lines")]
family(WIND, "Small Wind Turbine", "Rotor Diameter=3200, Mast Height=9000, Mast Radius=90, Footing=700, @Mast=Galvanized Steel, @Body=White Steel, @Blades=White Lacquer", BASE + """
// three blades that face the wind at -x, a tail that keeps them so
let g = p.Rotor_Diameter / 2.0;
let z = p.Mast_Height;
o.push(mast(z - 60, p.Mast_Radius, p.Footing, $Mast));
let k = g * 0.085;
o.push(cyl(0, 0, k * 0.8, z - 60, z).material($Body));
o.push(lathe([[k * 0.55, -k * 2.2], [k * 0.95, -k * 1.9], [k, k * 1.2], [k * 0.7, k * 2.6], [k * 0.25, k * 3.4]]).rotate_y(90).move(0, 0, z + k * 0.7).material($Body));
o.push(lathe([[k * 0.08, -k * 3.6], [k * 0.45, -k * 3.2], [k * 0.62, -k * 2.2]]).rotate_y(90).move(0, 0, z + k * 0.7).material($Blades));
// each blade tapers and twists from its root to its tip
let root = polygon([[-k * 0.10, -k * 0.75], [k * 0.12, -k * 0.35], [k * 0.05, k * 0.65], [-k * 0.05, k * 0.65]]);
let tip = polygon([[-k * 0.02, -k * 0.22], [k * 0.04, -k * 0.1], [k * 0.02, k * 0.2], [-k * 0.02, k * 0.2]]);
for i in 0..3 { o.push(loft(root, tip, g - k * 0.4).move(0, 0, k * 0.4).rotate_x(i * 120).move(-k * 2.75, 0, z + k * 0.7).material($Blades)); }
o.push(rod([[k * 3, 0, z + k * 0.7], [g * 0.95, 0, z + k * 0.9]], k * 0.16).material($Mast));
o.push(slab(polygon([[g * 0.8, -k * 1.2], [g * 1.05, -k * 1.7], [g * 1.18, -k * 0.2], [g * 1.18, k * 2.6], [g * 1.0, k * 2.6]]), -5, 5).move(0, 0, z + k * 0.5).material($Blades));
""", "3 kW: ; 1 kW: Rotor Diameter=2000, Mast Height=6500, Mast Radius=65, Footing=500; 5 kW: Rotor Diameter=5000, Mast Height=12000, Mast Radius=130, Footing=950; 1 kW on a Roof: Rotor Diameter=2000, Mast Height=2600, Mast Radius=50, Footing=0",
       symbols=SWEEP, joins=MAST)
family(WIND, "Vertical-Axis Wind Turbine", "Rotor Diameter=1800, Rotor Height=2400, Mast Height=5500, Mast Radius=80, Footing=600, #Blades=3, @Mast=Galvanized Steel, @Blade=White Lacquer", BASE + """
// upright blades turning round the mast's top, whatever way the wind blows; each leans round as it rises
let g = p.Rotor_Diameter / 2.0;
let v = p.Rotor_Height;
let z = p.Mast_Height;
let r = p.Mast_Radius;
let n = max(p.Blades, 2);
o.push(mast(z - 200, r, p.Footing, $Mast));
o.push(cyl(0, 0, r * 1.9, z - 200, z).material($Mast));
o.push(cyl(0, 0, r * 0.55, z, z + v + 80).material($Mast));
for i in 0..n {
    let q = []; let skin = [];
    for j in 0..=8 { let t = i * 360.0 / n + j * 7.5; let e = g * 0.14; let y = z + 80 + j * v / 8.0; q.push([g * cosd(t), g * sind(t), y]);
        skin.push([[-e * 0.12, -e], [e * 0.10, -e * 0.4], [e * 0.06, e], [-e * 0.04, e]].map(|a| [(g + a[0]) * cosd(t) - a[1] * sind(t), (g + a[0]) * sind(t) + a[1] * cosd(t), y])); }
    // in four lengths, each its own outline in a plan
    for j in [0, 2, 4, 6] { o.push(stack(skin.extract(j, 3)).material($Blade)); }
    for j in [2, 6] { o.push(rod([[0, 0, q[j][2]], q[j]], g * 0.028).material($Mast)); }
}
""", "2 kW: ; 1 kW: Rotor Diameter=1300, Rotor Height=1700, Mast Height=4500, Mast Radius=65, Footing=500; 5 kW: Rotor Diameter=3000, Rotor Height=3600, Mast Height=8000, Mast Radius=120, Footing=900; 1 kW on a Roof: Rotor Diameter=1300, Rotor Height=1700, Mast Height=1800, Mast Radius=55, Footing=0",
       symbols=SWEEP, joins=MAST)
