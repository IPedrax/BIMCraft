"""The plant room and the yard: what makes heat and cold, and moves water. All stand on the floor, centred on the origin or with
their backs on y = 0, as each says."""
from connections import cold, data, duct, heating, pipe, power, refrigerant, two, waste
from f_hvac import CASING, ROTOR, over, dashed
from kit import arc, family, high, line

PLANT, HEAT = "HVAC/Chillers and Heat Rejection", "HVAC/Boilers and Plant"
# A flange on the end of a pipe, and a vessel's domed end
FIT = """
// a pipe along x or y from a to b with a flange at each end
fn piece(a, b, r) { rod([a, b], r) }
fn flange(at, turn, r, k) { let s = cyl(0, 0, r, -k / 2.0, k / 2.0); let s = if turn == "x" { s.rotate_y(90) } else if turn == "y" { s.rotate_x(90) } else { s }; s.move(at[0], at[1], at[2]) }
// an upright vessel with domed ends
fn vessel(r, z0, z1, dome) { lathe([[r * 0.25, z0], [r * 0.72, z0 + dome * 0.3], [r * 0.95, z0 + dome * 0.72], [r, z0 + dome], [r, z1 - dome], [r * 0.95, z1 - dome * 0.72], [r * 0.72, z1 - dome * 0.3], [r * 0.25, z1]]) }
"""

family(PLANT, "Air-Cooled Chiller", "Length=3600, Width=2200, Height=2300, #Fan Pairs=3, Pipe Size=100, @Casing=White Steel, @Coil=Cast Iron, @Frame=Galvanized Steel", ROTOR + """
// two sloping coils under a deck of fans, the compressors and their panel at the left end
let l = p.Length;
let n = max(p.Fan_Pairs, 1);
let b = 160;
for y in [-w / 2, w / 2 - 120] { o.push(bx(-l / 2, y, 0, l / 2, y + 120, b).material($Frame)); }
for x in [-l / 2, -l / 6, l / 6, l / 2 - 120] { o.push(bx(x, -w / 2 + 120, 20, x + 120, w / 2 - 120, b - 20).material($Frame)); }
let e = -l / 2 + min(l * 0.18, 700);
let t = h - 170;
o.push(bx(-l / 2, -w / 2 + 60, b, e, w / 2 - 60, t).material($Casing));
for i in 0..2 { let y = -w / 2 + 60; let x = -l / 2 + 25 + i * (e + l / 2 - 25) / 2; o.push(bx(-l / 2 - 14, y + 40 + i * (w - 200) / 2, b + 60, -l / 2, y + 20 + (i + 1) * (w - 200) / 2, t - 60).material($Casing)); }
o.push(bx(-l / 2 - 18, -w / 4 - 120, t - 420, -l / 2 - 14, -w / 4 + 120, t - 260).material("Screen"));
o.push(bx(-l / 2 - 24, w / 4 - 40, t - 420, -l / 2 - 14, w / 4 + 40, t - 340).material("Signal Red"));
// the V of coils along each side
for s in [-1, 1] {
    let q = polygon([[s * (w / 2 - 60), t], [s * (w / 2 - 170), t], [s * (w / 2 - 520), b + 90], [s * (w / 2 - 410), b + 90]]);
    o.push(slab(q, 0, l / 2 - e - 40).rotate_z(90).move(l / 2 - 20, 0, 0).material($Coil));
    for i in 0..=n { let x = e + 20 + i * (l / 2 - e - 80) / n; o.push(slab(polygon([[s * (w / 2 - 50), t], [s * (w / 2 - 110), t], [s * (w / 2 - 470), b], [s * (w / 2 - 400), b]]), 0, 40).rotate_z(90).move(x + 40, 0, 0).material($Casing)); }
}
// the evaporator and two compressors between them
o.push(cyl(0, 0, 210, e, l / 2 - 250).rotate_y(90).move(0, 0, b + 280).material("Screen"));
for x in [0.35, 0.65] { o.push(vessel_(e + (l / 2 - e) * x, 250, b + 500, b + 1050).material($Coil)); }
o.push(bx(-l / 2, -w / 2, t, l / 2, w / 2, h - 110).material($Casing));
let r = min((l / n) / 2 - 70, w / 4 - 70);
for i in 0..n { for s in [-1, 1] { o.push(rotor(-l / 2 + (i + 0.5) * l / n, s * w / 4, h - 110, r, 110, $Frame)); } }
""".replace("vessel_(e + (l / 2 - e) * x, 250, b + 500, b + 1050)", "cyl(e + (l / 2 - e) * x, 0, 170, b + 500, b + 1050)"),
       "250 kW: ; 120 kW: Length=2400, Width=1700, Height=2000, Fan Pairs=2, Pipe Size=80, Load=45000; 500 kW: Length=6000, Fan Pairs=5, Pipe Size=150, Load=180000; 50 kW: Length=1500, Width=1300, Height=1800, Fan Pairs=1, Pipe Size=50, Load=20000",
       joins=[heating([("Length / 2 + 80", 0, 440), ("Length / 2 + 80", 0, 750)], "+x", "Pipe Size", "Length * 0.15 + 100", source=True, water="Chilled water"),
              power(("-Length / 2 - 14", "Width * 0.15", 400), "-x", 90000, 400, 3), data(("-Length / 2 - 14", "-Width * 0.15", 400), "-x", "Controls")])

family(PLANT, "Water-Cooled Chiller", "Length=3200, Width=1300, Height=1900, Shell Diameter=520, Pipe Size=150, @Shell=Ink Blue Lacquer, @Heads=Cast Iron, @Panel=White Steel", FIT + """
// evaporator and condenser side by side, the compressor over them
let l = p.Length;
let r = p.Shell_Diameter / 2.0;
let z = 220 + r;
for y in [-1, 1] {
    let c = y * (w / 2 - r - 20);
    o.push(cyl(0, 0, r, -l / 2 + 260, l / 2 - 180).rotate_y(90).move(0, c, z).material($Shell));
    for x in [-l / 2 + 260, l / 2 - 180] { o.push(flange([x, c, z], "x", r + 30, 50).material($Heads)); }
    o.push(cyl(0, 0, r, 0, 160).rotate_y(90).move(l / 2 - 160, c, z).material($Heads));
    o.push(cyl(0, 0, r, 0, 240).rotate_y(90).move(-l / 2, c, z).material($Heads));
}
for x in [-l * 0.28, l * 0.28] { o.push(bx(x - 60, -w / 2 + 20, 0, x + 60, w / 2 - 20, 220 + r * 0.4).material($Heads)); }
// compressor, motor, and its two big pipes
let y = h - 370;
o.push(cyl(0, 0, 250, -l * 0.02, l * 0.24).rotate_y(90).move(0, 0, y).material($Shell));
o.push(lathe([[180, 0], [330, 60], [360, 180], [300, 300], [170, 330]]).rotate_y(90).move(-l * 0.02 - 320, 0, y).material($Heads));
o.push(rod([[-l * 0.02 - 250, 0, y], [-l * 0.3, 0, y], [-l * 0.3, w / 2 - r - 20, y - 100], [-l * 0.3, w / 2 - r - 20, z]], 90).material($Shell));
o.push(rod([[-l * 0.02 - 160, 0, y - 200], [-l * 0.02 - 160, -w / 2 + r + 20, z + r - 40]], 80).material($Shell));
for x in [0, l * 0.2] { o.push(bx(x - 40, -300, z, x + 40, 300, y - 180).material($Heads)); }
// the control panel at the front
o.push(bx(l * 0.05, -w / 2 - 40, z + r + 60, l * 0.05 + 700, -w / 2 + 180, h).material($Panel));
o.push(bx(l * 0.05 + 180, -w / 2 - 46, h - 420, l * 0.05 + 520, -w / 2 - 40, h - 190).material("Screen"));
""", "700 kW: ; 350 kW: Length=2600, Width=1100, Height=1750, Shell Diameter=420, Pipe Size=100, Load=70000; 1400 kW: Length=4200, Width=1700, Height=2250, Shell Diameter=700, Pipe Size=200, Load=260000",
       joins=[heating([("-Length / 2 - 70", "Shell Diameter / 2 + 20 - Width / 2", "220 + Shell Diameter * 0.75"), ("-Length / 2 - 70", "Shell Diameter / 2 + 20 - Width / 2", "220 + Shell Diameter * 0.25")], "-x", "Pipe Size", 75, source=True, water="Chilled water"),
              heating([("-Length / 2 - 70", "Width / 2 - 20 - Shell Diameter / 2", "220 + Shell Diameter * 0.75"), ("-Length / 2 - 70", "Width / 2 - 20 - Shell Diameter / 2", "220 + Shell Diameter * 0.25")], "-x", "Pipe Size", 75, source=True, water="Condenser water"),
              power(("Length * 0.05 + 350", "90 - Width / 2", "Height"), "+z", 130000, 400, 3), data(("Length * 0.05 + 600", "90 - Width / 2", "Height"), "+z", "Controls")])

family(PLANT, "Cooling Tower", "Length=2400, Width=2400, Height=3200, Pipe Size=150, @Casing=White Steel, @Louvre=Cast Iron, @Frame=Galvanized Steel", ROTOR + """
let l = p.Length;
for x in [-l / 2, l / 2 - 100] { for y in [-w / 2, w / 2 - 100] { o.push(bx(x, y, 0, x + 100, y + 100, 260).material($Frame)); } }
// basin, louvres on two sides, the fill's casing over them, and the fan on top
o.push(bx(-l / 2, -w / 2, 260, l / 2, w / 2, 560).material($Casing));
let t = h - 350;
let m = 560 + (t - 560) * 0.55;
o.push(bx(-l / 2 + 60, -w / 2 + 90, 560, l / 2 - 60, w / 2 - 90, m).material("Screen"));
for x in [-l / 2, l / 2 - 80] { for y in [-w / 2, w / 2 - 80] { o.push(bx(x, y, 560, x + 80, y + 80, m).material($Frame)); } }
for x in [-l / 2, l / 2 - 40] { o.push(bx(x, -w / 2 + 80, 560, x + 40, w / 2 - 80, m).material($Casing)); }
let n = floor((m - 560) / 110.0).to_int();
for i in 0..n { let z = 570 + i * (m - 560.0) / n; for s in [0, 180] { o.push(bx(-l / 2 + 80, -4, 0, l / 2 - 80, 4, 120).rotate_x(35).move(0, -w / 2 + 85, z).rotate_z(s).material($Louvre)); } }
o.push(bx(-l / 2, -w / 2, m, l / 2, w / 2, t).material($Casing));
o.push(rotor(0, 0, t, min(l, w) / 2 - 170, 350, $Casing));
// the ladder up its side
for y in [-200, 200] { o.push(bx(l / 2 + 120, y - 15, 260, l / 2 + 150, y + 15, h + 700).material($Frame)); for z in [600, t - 100] { o.push(bx(l / 2, y - 12, z, l / 2 + 125, y + 12, z + 25).material($Frame)); } }
for i in 0..floor((t - 300) / 300.0).to_int() { o.push(cyl(0, 0, 12, -200, 200).rotate_x(90).move(l / 2 + 135, 0, 450 + i * 300).material($Frame)); }
""", "500 kW: ; 250 kW: Length=1800, Width=1800, Height=2700, Pipe Size=100, Load=5500; 1000 kW: Length=3600, Width=3000, Height=3900, Pipe Size=200, Load=22000",
       joins=[pipe("Condenser water return", "hydronic_return", "in", ("-Length / 2 - 90", "Width * 0.2", "Height - 600"), "-x", "Pipe Size", 95),
              pipe("Condenser water supply", "hydronic_supply", "out", ("-Length / 2 - 90", "-Width * 0.2", 410), "-x", "Pipe Size", 95),
              cold(("-Length / 2 - 60", "Width * 0.35", 480), "-x", 32, 65, name="Make-up water"), waste(("-Length / 2 - 60", "Width * 0.35", 320), "-x", 50, 65, name="Drain and overflow"),
              power(("Length / 2", "Width * 0.35", "Height - 500"), "+x", 11000, 400, 3)])

family(PLANT, "Dry Cooler", "Length=3400, Width=1200, Height=1300, #Fans=3, Pipe Size=65, @Casing=White Steel, @Coil=Cast Iron, @Frame=Galvanized Steel", ROTOR + """
let l = p.Length;
let n = max(p.Fans, 1);
let z = h - 550;
for x in [-l / 2, l / 2 - 80] { for y in [-w / 2, w / 2 - 80] { o.push(bx(x, y, 0, x + 80, y + 80, z).material($Frame)); o.push(bx(x - 40, y - 40, 0, x + 120, y + 120, 12).material($Frame)); } }
o.push(bx(-l / 2, -w / 2, z, l / 2, w / 2, z + 170).material($Coil));
o.push(bx(-l / 2 - 8, -w / 2 - 8, z + 170, l / 2 + 8, w / 2 + 8, h - 120).material($Casing));
let r = min(l / n, w) / 2 - 80;
for i in 0..n { o.push(rotor(-l / 2 + (i + 0.5) * l / n, 0, h - 120, r, 120, $Frame)); }
o.push(bx(l / 2 + 8, -180, z + 40, l / 2 + 140, 180, h - 160).material($Casing));
""", "150 kW: ; 50 kW: Length=1300, Fans=1, Pipe Size=40, Load=700; 100 kW: Length=2300, Fans=2, Pipe Size=50, Load=1400",
       joins=[heating([("-Length / 2 - 80", "Width * 0.3", "Height - 420"), ("-Length / 2 - 80", "-Width * 0.3", "Height - 500")], "-x", "Pipe Size", 85, water="Fluid"), power(("Length / 2 + 140", 0, "Height - 350"), "+x", 2100, 400, 3)])

family(PLANT, "Refrigerant Outdoor Unit", "Width=930, Depth=765, Height=1690, #Fans=1, @Casing=White Steel, @Coil=Cast Iron, @Frame=Galvanized Steel", ROTOR + """
// blows up; its coil at the back and the sides
o.push(bx(-w / 2 + 30, -d / 2 + 20, 0, w / 2 - 30, -d / 2 + 90, 100).material($Frame));
o.push(bx(-w / 2 + 30, d / 2 - 90, 0, w / 2 - 30, d / 2 - 20, 100).material($Frame));
o.push(bx(-w / 2 + 14, -d / 2 + 14, 100, w / 2 - 14, d / 2 - 14, h - 160).material($Coil));
o.push(bx(-w / 2, -d / 2, 100, w / 2, -d / 2 + 90, h - 160).material($Casing));
for x in [-w / 2, w / 2 - 50] { o.push(bx(x, d / 2 - 50, 100, x + 50, d / 2, h - 160).material($Casing)); }
o.push(bx(-w / 2, -d / 2, h - 160, w / 2, d / 2, h - 60).material($Casing));
for i in 0..5 { let z = 150 + (i + 0.5) * (h - 360) / 5; o.push(bx(-w / 2, -d / 2 + 90, z, w / 2, d / 2, z + 12).material($Casing)); }
o.push(bx(-1.5, -d / 2 - 1, 130, 1.5, -d / 2, h - 190).material("Screen"));
o.push(bx(w / 2 - 260, -d / 2 - 2, h - 330, w / 2 - 90, -d / 2, h - 250).material("Screen"));
let n = max(p.Fans, 1);
for i in 0..n { o.push(rotor(-w / 2 + (i + 0.5) * w / n, 0, h - 60, min(w / n, d) / 2 - 40, 60, $Frame)); }
""", "28 kW: ; 45 kW: Width=1240, Fans=2, Load=14000; 56 kW: Width=1500, Fans=2, Load=18000",
       joins=[refrigerant(("-Width / 4 - 40", "-Depth / 2 - 50", 200), ("-Width / 4 + 40", "-Depth / 2 - 50", 200), "-y", (16, 28), 55), power(("Width / 4", "-Depth / 2", 200), "-y", 9000, 400, 3), data(("Width / 4 + 80", "-Depth / 2", 200), "-y", "Controls")])

family(HEAT, "Floor-Standing Boiler", "Width=800, Depth=1000, Height=1500, Pipe Size=50, Flue Size=150, @Casing=White Steel, @Panel=Ink Blue Lacquer", """
o.push(bx(-w / 2 + 40, -d + 40, 0, w / 2 - 40, -40, 80).material("Cast Iron"));
o.push(rbox(-w / 2, -d, 80, w / 2, 0, h, 12).material($Casing));
o.push(rbox(-w / 2 + 12, -d - 18, 95, w / 2 - 12, -d, h - 320, 8).material($Casing));
o.push(rbox(-w / 2 + 12, -d - 18, h - 305, w / 2 - 12, -d, h - 14, 8).material($Panel));
o.push(bx(-130, -d - 21, h - 230, 130, -d - 18, h - 100).material("Screen"));
o.push(bx(w / 2 - 60, -d - 34, 600, w / 2 - 45, -d - 18, 800).material("Cast Iron"));
""", "100 kW: ; 50 kW: Width=600, Depth=750, Height=1200, Pipe Size=32, Flue Size=100, Load=200; 250 kW: Width=950, Depth=1500, Height=1700, Pipe Size=80, Flue Size=250, Load=700",
       joins=[heating([("-Width / 4", 80, "Height * 0.8"), ("-Width / 4", 80, "Height * 0.25")], "+y", "Pipe Size", 85, source=True), pipe("Gas", "gas", "in", ("Width / 4", 70, "Height * 0.6"), "+y", 32, 75),
              waste(("Width / 4", 60, 140), "+y", 32, 65, name="Condensate"), duct("Flue", "exhaust_air", "out", (0, "-Depth * 0.3", "Height + 120"), "+z", "Flue Size", back=125),
              duct("Combustion air", "outside_air", "in", (0, "-Depth * 0.7", "Height + 120"), "+z", "Flue Size", back=125), power(("Width / 2 - 100", 0, "Height - 150"), load=350)])

family(HEAT, "Electric Water Heater", "Diameter=450, Height=800, Bottom Height=1300, @Body=White Lacquer, @Trim=Cast Iron", """
// hung on the wall
let r = p.Diameter / 2.0;
let b = p.Bottom_Height;
let q = lathe([[r * 0.45, b], [r * 0.85, b + 18], [r, b + 70], [r, b + h - 70], [r * 0.85, b + h - 18], [r * 0.45, b + h]]);
o.push(q.move(0, -r - 25, 0).material($Body));
for z in [b + h * 0.25, b + h * 0.75] { o.push(bx(-r * 0.5, -r * 0.5, z - 25, r * 0.5, 0, z + 25).material("Galvanized Steel")); }
o.push(cyl(0, -r - 25, r * 0.5, b - 25, b + 5).material($Trim));
o.push(cyl(0, 0, 40, 0, 10).rotate_x(90).move(0, -2 * r - 22, b + h * 0.35).material($Trim));
""", "80 L: ; 50 L: Height=560; 120 L: Height=1130; 15 L: Diameter=330, Height=380, Load=1500", symbols=[arc(0, "-Diameter / 2 - 25", "Diameter / 2", 0, 360, style="Overhead Lines")],
       joins=[cold(("Diameter * 0.32", "-Diameter / 2 - 25", "Bottom Height - 50"), "-z", back=75), pipe("Hot water", "hot", "out", ("-Diameter * 0.32", "-Diameter / 2 - 25", "Bottom Height - 50"), "-z", 15, 75), power((0, "-Diameter / 2 - 25", "Bottom Height - 25"), "-z", 2000)])

family(HEAT, "Inline Pump", "Pipe Size=50, Length=340, Height=400, Axis Height=300, @Body=Signal Red, @Motor=Cast Iron", FIT + """
let r = p.Pipe_Size / 2.0;
let l = p.Length / 2.0;
let z = p.Axis_Height;
let k = max(l * 0.55, r * 2.2);
o.push(rod([[-l, 0, z], [l, 0, z]], r * 1.2).material($Body));
for x in [-l + 9, l - 9] { o.push(flange([x, 0, z], "x", r + 45, 18).material($Body)); }
o.push(lathe([[k * 0.7, z - r * 1.6], [k, z - r * 1.2], [k, z + r * 1.3], [k * 0.75, z + r * 1.7]]).material($Body));
o.push(cyl(0, 0, k * 0.85, z + r * 1.7, z + r * 1.7 + 25).material($Body));
o.push(cyl(0, 0, k * 0.72, z + r * 1.7 + 25, z + h - 60).material($Motor));
o.push(cyl(0, 0, k * 0.78, z + h - 60, z + h - 20).material($Motor));
for i in 0..12 { o.push(bx(k * 0.7, -3, z + r * 1.7 + 60, k * 0.8, 3, z + h - 70).rotate_z(i * 30).material($Motor)); }
o.push(bx(-45, -k * 0.72 - 55, z + h * 0.55, 45, -k * 0.5, z + h * 0.55 + 110).material("Screen"));
o.push(bx(-80, -80, 0, 80, 80, 12).material("Galvanized Steel"));
o.push(cyl(0, 0, 30, 12, z - r * 1.6).material("Galvanized Steel"));
""", "DN 50: ; DN 32: Pipe Size=32, Length=260, Height=310, Load=370; DN 80: Pipe Size=80, Length=440, Height=520, Load=4000; DN 100: Pipe Size=100, Length=550, Height=620, Load=7500",
       joins=[pipe("Suction", "other", "in", ("-Length / 2", 0, "Axis Height"), "-x", "Pipe Size", 0), pipe("Discharge", "other", "out", ("Length / 2", 0, "Axis Height"), "+x", "Pipe Size", 0),
              power((0, "-max(Length * 0.275, Pipe Size * 1.1) * 0.72 - 55", "Axis Height + Height * 0.55 + 55"), "-y", 1500, 400, 3)])

family(HEAT, "End-Suction Pump", "Pipe Size=80, Length=1100, Width=420, Axis Height=360, @Body=Ink Blue Lacquer, @Motor=Cast Iron, @Base=Black Steel", FIT + """
let r = p.Pipe_Size / 2.0;
let l = p.Length;
let z = p.Axis_Height;
let v = min(z - 130, w * 0.46);
o.push(bx(-l / 2 + 60, -w / 2, 0, l / 2, w / 2, 90).material($Base));
// the volute, with the suction on its axis and the discharge up
let x = -l / 2 + 150;
o.push(cyl(0, 0, v, -55, 55).rotate_y(90).move(x, 0, z).material($Body));
o.push(rod([[-l / 2, 0, z], [x, 0, z]], r * 1.2).material($Body));
o.push(flange([-l / 2 + 10, 0, z], "x", r + 45, 20).material($Body));
o.push(rod([[x, 0, z], [x, 0, z + v + 90]], r * 1.15).material($Body));
o.push(flange([x, 0, z + v + 80], "z", r + 45, 20).material($Body));
o.push(bx(x - 40, -90, 90, x + 40, 90, z - v * 0.6).material($Body));
o.push(lathe([[v * 0.75, 0], [v * 0.4, 60], [v * 0.36, l * 0.2]]).rotate_y(90).move(x + 55, 0, z).material($Body));
// coupling guard, motor
o.push(cyl(0, 0, 65, 0, l * 0.12).rotate_y(90).move(x + 55 + l * 0.2, 0, z).material("Flame"));
let m = x + 55 + l * 0.32;
o.push(cyl(0, 0, v * 0.78, m, l / 2 - 40).rotate_y(90).move(0, 0, z).material($Motor));
o.push(cyl(0, 0, v * 0.7, l / 2 - 40, l / 2).rotate_y(90).move(0, 0, z).material($Motor));
o.push(bx(m + 40, -w * 0.32, 90, l / 2 - 80, w * 0.32, z - v * 0.55).material($Motor));
o.push(bx(m + 60, -80, z + v * 0.7, m + 220, 80, z + v * 0.78 + 90).material($Motor));
""", "DN 80: ; DN 50: Pipe Size=50, Length=850, Width=350, Axis Height=300, Load=4000; DN 150: Pipe Size=150, Length=1500, Width=600, Axis Height=480, Load=30000",
       joins=[pipe("Suction", "other", "in", ("-Length / 2", 0, "Axis Height"), "-x", "Pipe Size", 0),
              pipe("Discharge", "other", "out", ("150 - Length / 2", 0, "Axis Height + min(Axis Height - 130, Width * 0.46) + 90"), "+z", "Pipe Size", 0),
              power(("345 - Length * 0.18", 0, "Axis Height + min(Axis Height - 130, Width * 0.46) * 0.78 + 90"), "+z", 11000, 400, 3)])

family(HEAT, "Booster Pump Set", "Width=1100, Depth=900, Height=1350, #Pumps=3, Pipe Size=80, @Pump=Brushed Steel, @Base=Galvanized Steel, @Panel=White Steel", FIT + """
let n = max(p.Pumps, 1);
let r = p.Pipe_Size / 2.0;
o.push(bx(-w / 2, -d / 2, 0, w / 2, d / 2, 60).material($Base));
for y in [-d * 0.34, d * 0.34] {
    o.push(rod([[-w / 2 - 60, y, 260], [w / 2 + 60, y, 260]], r * 1.1).material($Pump));
    for x in [-w / 2 - 51, w / 2 + 51] { o.push(flange([x, y, 260], "x", r + 45, 18).material($Pump)); }
    for x in [-w / 2 + 60, w / 2 - 60] { o.push(bx(x - 20, y - 30, 60, x + 20, y + 30, 260 - r).material($Base)); }
}
for i in 0..n {
    let x = -w / 2 + (i + 0.5) * w / n;
    o.push(rod([[x, -d * 0.34, 260], [x, -d * 0.34, 150], [x, d * 0.34, 150], [x, d * 0.34, 260]], 25).material($Pump));
    o.push(cyl(x, 0, 100, 60, 200).material("Cast Iron"));
    o.push(cyl(x, 0, 75, 200, h * 0.6).material($Pump));
    o.push(cyl(x, 0, 95, h * 0.6, h * 0.86).material("Cast Iron"));
}
// its panel on a post
o.push(bx(w / 2 - 330, d / 2 - 60, 60, w / 2 - 290, d / 2 - 20, h).material($Base));
o.push(bx(w / 2 - 510, d / 2 - 90, h - 450, w / 2 - 110, d / 2 + 60, h).material($Panel));
o.push(bx(w / 2 - 400, d / 2 - 94, h - 250, w / 2 - 220, d / 2 - 90, h - 130).material("Screen"));
""", "Three Pumps: ; Two Pumps: Width=800, Pumps=2, Pipe Size=65, Load=4400; Four Pumps: Width=1450, Pumps=4, Pipe Size=100, Load=16000",
       joins=[pipe("Suction", "cold", "in", ("-Width / 2 - 60", "-Depth * 0.34", 260), "-x", "Pipe Size", 0), pipe("Discharge", "cold", "out", ("Width / 2 + 60", "Depth * 0.34", 260), "+x", "Pipe Size", 0),
              power(("Width / 2 - 310", "Depth / 2 - 15", "Height"), "+z", 9000, 400, 3)])

family(HEAT, "Expansion Vessel", "Diameter=600, Height=1100, Pipe Size=25, @Body=Signal Red", FIT + """
let r = p.Diameter / 2.0;
let b = min(h * 0.16, 180);
o.push(vessel(r, b, h, r * 0.45).material($Body));
o.push(cyl(0, 0, r + 6, b + (h - b) / 2 - 8, b + (h - b) / 2 + 8).material($Body));
for a in 0..3 { o.push(bx(r * 0.62, -20, 0, r * 0.7, 20, b + r * 0.3).rotate_z(a * 120 + 90).material("Cast Iron")); o.push(bx(r * 0.55, -45, 0, r * 0.85, 45, 8).rotate_z(a * 120 + 90).material("Cast Iron")); }
o.push(cyl(0, 0, 25, h - 5, h + 25).material("Brass"));
""", "200 L: ; 50 L: Diameter=400, Height=520, Pipe Size=20; 500 L: Diameter=750, Height=1500, Pipe Size=32",
       joins=[pipe("Heating", "hydronic_return", "both", (0, 0, "min(Height * 0.16, 180) - 40"), "-z", "Pipe Size", 60)])

family(HEAT, "Buffer Tank", "Diameter=790, Height=1750, Pipe Size=40, @Jacket=White Steel, @Trim=Cast Iron", FIT + """
let r = p.Diameter / 2.0;
o.push(cyl(0, 0, r - 40, 0, 60).material($Trim));
o.push(lathe([[r, 60], [r, h - 40], [r - 25, h - 8], [r * 0.4, h]]).material($Jacket));
o.push(bx(-60, -r - 6, h * 0.45, 60, -r + 20, h * 0.75).material($Trim));
for z in [h * 0.5, h * 0.62, h * 0.7] { o.push(cyl(0, 0, 26, 0, 8).rotate_x(90).move(0, -r - 6, z).material($Jacket)); }
""", "500 L: ; 300 L: Diameter=650, Height=1500, Pipe Size=32; 1000 L: Diameter=990, Height=2100, Pipe Size=50",
       joins=[pipe("Source supply", "hydronic_supply", "in", ("-Diameter / 2 - 60", 0, "Height * 0.82"), "-x", "Pipe Size", 80), pipe("Source return", "hydronic_return", "out", ("-Diameter / 2 - 60", 0, "Height * 0.15"), "-x", "Pipe Size", 80),
              pipe("Heating supply", "hydronic_supply", "out", ("Diameter / 2 + 60", 0, "Height * 0.82"), "+x", "Pipe Size", 80), pipe("Heating return", "hydronic_return", "in", ("Diameter / 2 + 60", 0, "Height * 0.15"), "+x", "Pipe Size", 80),
              pipe("Air vent", "other", "out", (0, 0, "Height + 40"), "+z", 15, 50)])

family(HEAT, "Plate Heat Exchanger", "Width=480, Length=900, Height=1250, Pipe Size=65, @Frame=Ink Blue Lacquer, @Plates=Brushed Steel", FIT + """
// its fixed plate at the front, on y = -Length / 2
let l = p.Length;
let r = p.Pipe_Size / 2.0;
o.push(bx(-w / 2, -l / 2, 0, w / 2, -l / 2 + 40, h).material($Frame));
let e = -l / 2 + l * 0.55;
o.push(bx(-w / 2, e, 60, w / 2, e + 40, h - 40).material($Frame));
let n = 14;
for i in 0..n { let y = -l / 2 + 40 + i * (e + l / 2 - 40) / n; let k = if i % 2 == 0 { 0 } else { 8 }; o.push(bx(-w / 2 + 40 + k, y, 110 + k, w / 2 - 40 - k, y + (e + l / 2 - 40.0) / n, h - 110 - k).material($Plates)); }
o.push(bx(-30, l / 2 - 40, 0, 30, l / 2, h - 60).material($Frame));
for z in [70, h - 100] { o.push(bx(-22, -l / 2 + 40, z, 22, l / 2 - 20, z + 34).material($Plates)); }
for x in [-1, 1] { for i in 0..4 { o.push(cyl(0, 0, 11, -l / 2 - 40, e + 120).rotate_x(-90).move(x * (w / 2 - 18), 0, 200 + i * (h - 400) / 3).material("Galvanized Steel")); } }
for x in [-1, 1] { for z in [220, h - 220] { o.push(flange([x * w * 0.25, -l / 2 - 70, z], "y", r + 40, 16).material($Plates)); } }
""", "200 kW: ; 80 kW: Width=320, Length=600, Height=850, Pipe Size=40; 600 kW: Width=620, Length=1500, Height=1700, Pipe Size=100",
       joins=[pipe("Primary supply", "hydronic_supply", "in", ("-Width / 4", "-Length / 2 - 80", "Height - 220"), "-y", "Pipe Size", 85), pipe("Primary return", "hydronic_return", "out", ("-Width / 4", "-Length / 2 - 80", 220), "-y", "Pipe Size", 85),
              pipe("Secondary supply", "hydronic_supply", "out", ("Width / 4", "-Length / 2 - 80", "Height - 220"), "-y", "Pipe Size", 85), pipe("Secondary return", "hydronic_return", "in", ("Width / 4", "-Length / 2 - 80", 220), "-y", "Pipe Size", 85)])

family(HEAT, "Heating Manifold", "#Circuits=6, Spacing=50, Height=360, Bottom Height=400, Cabinet Depth=120, Pipe Size=25, @Cabinet=White Steel, @Bars=Brass", """
// in its open cabinet: the flow's bar over the return's, a pipe down from each to every circuit
let n = max(p.Circuits, 1);
let b = p.Bottom_Height;
let l = n * p.Spacing;
let k = p.Cabinet_Depth;
let a = l / 2.0 + 110;
let t = b + h + 160;
o.push(bx(-a, -6, b - 40, a, 0, t).material($Cabinet));
for x in [-a, a - 4] { o.push(bx(x, -k, b - 40, x + 4, -6, t).material($Cabinet)); }
o.push(bx(-a, -k, t - 4, a, -6, t).material($Cabinet));
for q in [[-45, b + h * 0.85], [-80, b + h * 0.35]] {
    o.push(cyl(0, 0, 18, -l / 2.0 - 60, l / 2.0 + 20).rotate_y(90).move(0, q[0], q[1]).material($Bars));
    for i in 0..n { let x = -l / 2.0 + (i + 0.5) * p.Spacing + if q[0] == -45 { -10 } else { 10 }; o.push(cyl(x, q[0], 8, b, q[1]).material("White Lacquer")); o.push(cyl(x, q[0], 15, q[1] + 10, q[1] + 60).material(if q[0] == -45 { "Signal Red" } else { "White Lacquer" })); }
}
""", "6 Circuits: ; 4 Circuits: Circuits=4; 10 Circuits: Circuits=10; 12 Circuits: Circuits=12",
       joins=[heating([("-Circuits * Spacing / 2 - 110", -45, "Bottom Height + Height * 0.85"), ("-Circuits * Spacing / 2 - 110", -80, "Bottom Height + Height * 0.35")], "-x", "Pipe Size", 55)])

family(HEAT, "Unit Heater", "Width=600, Depth=420, Height=560, Bottom Height=2600, Pipe Size=20, @Casing=White Steel, @Louvre=Cast Iron", ROTOR + """
let b = p.Bottom_Height;
o.push(rbox(-w / 2, -d / 2, b, w / 2, d / 2 - 90, b + h, 14).material($Casing));
let n = 8;
for i in 0..n { o.push(bx(-w / 2 + 30, -26, -2, w / 2 - 30, 26, 2).rotate_x(35).move(0, -d / 2 - 14, b + 50 + (i + 0.5) * (h - 100) / n).material($Louvre)); }
o.push(rotor(0, 0, 0, min(w, h) / 2 - 50, 90, $Casing).map(|s| s.rotate_x(-90).move(0, d / 2 - 90, b + h / 2)));
for x in [-w / 2 + 60, w / 2 - 60] { o.push(cyl(x, 0, 6, b + h, b + h + 250).material("Black Steel")); }
""", "30 kW: ; 15 kW: Width=460, Depth=360, Height=430, Load=90; 60 kW: Width=800, Depth=500, Height=760, Pipe Size=32, Load=450",
       symbols=over("Width / 2", "Depth / 2", dashed((0, "-Depth / 2"), (0, "-Depth / 2 - 200")), dashed((-50, "-Depth / 2 - 140"), (0, "-Depth / 2 - 200"), (50, "-Depth / 2 - 140"))),
       joins=[heating([("Width / 2 + 50", "-Depth / 4", "Bottom Height + Height * 0.8"), ("Width / 2 + 50", "-Depth / 4", "Bottom Height + Height * 0.2")], "+x", "Pipe Size", 55), power(("Width / 2", 0, "Bottom Height + Height / 2"), "+x", 180)])

family(HEAT, "Air Curtain", "Width=1500, Depth=380, Height=260, Bottom Height=2300, Pipe Size=20, @Casing=White Steel, @Grille=Cast Iron", """
let b = p.Bottom_Height;
o.push(stack([rr(-w / 2, -d, w / 2, 0, 14, b), rr(-w / 2, -d, w / 2, 0, 14, b + h - 60), rr(-w / 2, -d + 60, w / 2, 0, 14, b + h)]).material($Casing));
o.push(bx(-w / 2 + 40, -d + 40, b - 4, w / 2 - 40, -d + 110, b).material("Screen"));
o.push(bx(-w / 2 + 40, -d + 72, b - 10, w / 2 - 40, -d + 77, b - 2).material($Casing));
let n = floor((w - 120) / 45.0).to_int();
for i in 0..n { o.push(bx(-w / 2 + 60 + i * 45, -d - 3, b + 50, -w / 2 + 84 + i * 45, -d, b + h - 90).material($Grille)); }
""", "1500: ; 1000: Width=1000, Load=200; 2000: Width=2000, Load=400", symbols=[high("-Width / 2", "-Depth", "Width / 2", 0), dashed(("-Width / 2 + 40", "-Depth + 75"), ("Width / 2 - 40", "-Depth + 75"))],
       joins=[heating([("Width / 2 - 120", "-Depth / 2", "Bottom Height + Height + 50"), ("Width / 2 - 200", "-Depth / 2", "Bottom Height + Height + 50")], "+z", "Pipe Size", 55), power(("-Width / 2 + 120", "-Depth / 2", "Bottom Height + Height"), "+z", 300)])
