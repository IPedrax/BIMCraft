"""Chairs, sofas and benches: backs on the x axis, fronts toward -y."""
from kit import family

C, A, S, B = "Seating/Chairs", "Seating/Armchairs", "Seating/Sofas", "Seating/Stools and Benches"

family(C, "Crest Dining Chair", "Width=480, Depth=520, Height=800, Seat Height=455, @Frame=Oak, @Seat=Oat Fabric", """
let s = p.Seat_Height;
// four turned legs, the back pair rising into the crest
for x in [-1, 1] {
    o.push(leg([x * (w / 2 - 25), -d + 35, 0], [x * (w / 2 - 45), -d + 60, s - 30], 11, 17).material($Frame));
    o.push(rod([[x * (w / 2 - 30), -15, 0], [x * (w / 2 - 42), -65, s], [x * (w / 2 - 50), -25, h - 40]], 14).material($Frame));
}
o.push(rbox(-w / 2 + 30, -d + 40, s - 45, w / 2 - 30, -50, s - 25, 60).material($Frame));
o.push(cush(-w / 2 + 15, -d + 20, s - 27, w / 2 - 15, -45, s + 18, 20).material($Seat));
// the crest: one wide, gently curved board
let q = [];
let r = [];
for i in 0..=8 { let x = (i / 8.0 - 0.5) * (w - 40); let y = 1.0 - (2.0 * x / w) * (2.0 * x / w); q.push([x, -40 + 34 * y]); r.push([x, -62 + 34 * y]); }
q.reverse();
o.push(extrude(polygon(r + q), h - 150, h).material($Frame));
""",
       "Oak and Oat: ; Walnut and Rust: Frame=Walnut, Seat=Rust Fabric; Black and Moss: Frame=Black Ash, Seat=Moss Fabric")

family(C, "Spindle Chair", "Width=500, Depth=520, Height=860, Seat Height=450, #Spindles=7, @Wood=Black Ash", """
let s = p.Seat_Height;
o.push(stack([rr(-w / 2 + 25, -d + 30, w / 2 - 25, -40, 120, s - 32), rr(-w / 2 + 5, -d + 5, w / 2 - 5, -20, 130, s - 12), rr(-w / 2 + 12, -d + 12, w / 2 - 12, -26, 125, s)]));
for l in legs(w - 60, d - 40, s - 25, 70, 55, 10, 16) { o.push(l.move(0, -20, 0)); }
o.push(rod([[-w / 2 + 75, -d / 2, 190], [w / 2 - 75, -d / 2, 190]], 8));
// spindles fanning up into a steam-bent rail
let n = max(p.Spindles, 3);
for i in 0..n {
    let k = i / (n - 1.0) - 0.5;
    let y = -75 + 45 * (1 - 4 * k * k);
    o.push(rod([[k * (w - 150), y - 12, s - 5], [k * (w - 40), y + 25, h - 20]], 6));
}
let path = [];
for i in 0..=10 { let k = i / 10.0 - 0.5; path.push([k * (w - 10), -50 + 45 * (1 - 4 * k * k), h - 18]); }
o.push(sweep(rounded_rect(24, 36, 8).move(-12, -18), path));
o = mt(o, $Wood);
""", "Black: ; Oak: Wood=Oak; Sage: Wood=Sage Lacquer")

family(C, "Shell Chair", "Width=520, Depth=540, Height=800, Seat Height=440, @Shell=Clay Lacquer, @Legs=Oak", """
let s = p.Seat_Height;
// a moulded shell in one sweep, seat to back
let side = [[-d + 5, -12], [-d + 25, 6], [-d + 140, -4], [-190, -14], [-105, 10], [-60, 80], [-30, 200], [0, h - s]];
let rings = [];
for i in 0..side.len() {
    let q = side[i];
    let k = i / 7.0;
    let half = (w / 2) * (0.90 + 0.10 * sind(180 * k)) - 60 * max(0.0, k - 0.75) * 4;
    let up = if i < 4 { [0, 1] } else { [-0.92, 0.35] };
    let r = [];
    for j in 0..=8 { let a = j / 4.0 - 1; let lift = 38 * a * a * sind(180 * min(k + 0.12, 1.0)); r.push([half * a, q[0] + up[0] * lift, s + q[1] + up[1] * lift]); }
    for j in 0..=8 { let a = 1 - j / 4.0; let lift = 38 * a * a * sind(180 * min(k + 0.12, 1.0)) - 11; r.push([half * a, q[0] + up[0] * lift, s + q[1] + up[1] * lift]); }
    r.reverse();
    rings.push(r);
}
o.push(stack(rings).material($Shell));
for x in [-1, 1] { for y in [-1, 1] {
    o.push(leg([x * 215, -d / 2 + y * 200, 0], [x * 90, -d / 2 + y * 80, s - 20], 9, 15).material($Legs));
} }
o.push(bx(-110, -d / 2 - 100, s - 34, 110, -d / 2 + 100, s - 14).material($Legs));
""", "Clay: ; White: Shell=White Lacquer; Ink Blue: Shell=Ink Blue Lacquer, Legs=Black Ash")

family(C, "Cantilever Chair", "Width=500, Depth=560, Height=820, Seat Height=460, @Tube=Brushed Steel, @Seat=Cane", """
let s = p.Seat_Height;
let a = w / 2 - 15;
for x in [-1, 1] {
    o.push(rod([[x * a, -40, 13], [x * a, -d + 20, 13], [x * a, -d + 45, s - 15], [x * a, -75, s - 15], [x * a, -15, h]], 12).material($Tube));
}
o.push(rod([[-a, -40, 13], [a, -40, 13]], 12).material($Tube));
o.push(rbox(-a - 5, -d + 40, s - 6, a + 5, -100, s + 16, 25).material($Seat));
o.push(rbox(-a, -9, 0, a, 9, 230, 6).rotate_x(-9.5).move(0, -48, h - 240).material($Seat));
""", "Cane: ; Tan Leather: Seat=Tan Leather, Tube=Black Steel")

family(C, "Stacking Chair", "Width=490, Depth=510, Height=790, Seat Height=450, ?Arms=no, @Frame=Black Steel, @Seat=Sage Lacquer", """
let s = p.Seat_Height;
let a = w / 2 - 12;
for x in [-1, 1] {
    o.push(rod([[x * a, -d + 15, 0], [x * (a - 25), -d + 60, s - 12], [x * (a - 25), -80, s - 12], [x * (a - 12), -10, h - 60]], 9).material($Frame));
    o.push(rod([[x * a, -5, 0], [x * (a - 25), -95, s - 12]], 9).material($Frame));
    if p.Arms { o.push(rod([[x * (a - 25), -d + 90, s - 12], [x * (a + 15), -d + 90, s + 200], [x * (a + 15), -30, s + 200]], 9).material($Frame)); }
}
o.push(stack([rr(-a + 10, -d + 45, a - 10, -70, 70, s - 4), rr(-a, -d + 30, a, -60, 80, s + 6), rr(-a + 6, -d + 36, a - 6, -66, 76, s + 12)]).material($Seat));
o.push(rbox(-a + 5, -7, 0, a - 5, 7, 190, 5).rotate_x(-11).move(0, -40, h - 200).material($Seat));
""", "Side Chair: ; With Arms: Arms=yes, Width=540")

family(C, "Task Chair", "Width=660, Depth=640, Height=1000, Seat Height=470, @Upholstery=Charcoal Fabric, @Base=Black Steel", """
let s = p.Seat_Height;
let c = -d / 2;
for i in 0..5 {
    let a = 90 + i * 72;
    o.push(loft(rect(-16, -12, 16, 12), rect(-12, -9, 12, 9), 260).rotate_y(90).move(20, 0, 78).rotate_z(a).move(0, c, 0).material($Base));
    o.push(rbox(-14, -28, 0, 14, 28, 58, 12).move(278, 0, 0).rotate_z(a).move(0, c, 0).material("Rubber"));
}
o.push(cyl(0, c, 28, 60, 240).material($Base));
o.push(cyl(0, c, 16, 240, s - 60).material($Base));
o.push(bx(-110, c - 120, s - 62, 110, c + 120, s - 40).material($Base));
o.push(cush(-w / 2 + 75, c - 250, s - 42, w / 2 - 75, c + 210, s + 28, 28).material($Upholstery));
// a tall narrow back on one curved spine
o.push(sweep(rect(-22, -7, 22, 7), [[0, c + 80, s - 50], [0, c + 265, s - 50], [0, c + 290, s + 120], [0, c + 270, h - 120]]).material($Base));
o.push(cush(-w / 2 + 95, -28, 0, w / 2 - 95, 28, h - s - 90, 22).rotate_x(-5).move(0, c + 235, s + 90).material($Upholstery));
for x in [-1, 1] {
    o.push(rod([[x * 110, c, s - 52], [x * (w / 2 - 35), c, s - 52], [x * (w / 2 - 35), c, s + 200]], 12).material($Base));
    o.push(rbox(-38, -120, 0, 38, 120, 24, 20).move(x * (w / 2 - 38), c - 10, s + 200).material("Rubber"));
}
""", "Charcoal: ; Moss: Upholstery=Moss Fabric; Rust: Upholstery=Rust Fabric")

family(C, "Conference Chair", "Width=600, Depth=600, Height=840, Seat Height=450, @Upholstery=Tan Leather, @Base=Brushed Steel", """
let s = p.Seat_Height;
let c = -d / 2;
for i in 0..4 { o.push(rod([[0, 0, 70], [250, 0, 30], [290, 0, 0]], 13).rotate_z(45 + 90 * i).move(0, c, 0).material($Base)); }
o.push(cyl(0, c, 24, 55, s - 60).material($Base));
o.push(cush(-w / 2 + 60, -d + 30, s - 62, w / 2 - 60, -70, s + 20, 32).material($Upholstery));
// a low wrap-round back
o.push(mt(wrap(0, c + 20, w / 2, d / 2 - 20, 55, -20, 200, 10, s - 40, h), $Upholstery));
""", "Tan Leather: ; Navy: Upholstery=Navy Fabric")

family(A, "Barrel Armchair", "Width=780, Depth=760, Height=740, Seat Height=420, @Upholstery=Oat Fabric, @Base=Walnut", """
let s = p.Seat_Height;
let c = -d / 2;
o.push(cyl(0, c, min(w, d) / 2 - 70, 0, 60).material($Base));
// channel-stitched back and arms in one
o.push(mt(wrap(0, c, w / 2, d / 2, 110, -35, 215, 14, 60, h), $Upholstery));
o.push(stack([el(0, c, w / 2 - 60, d / 2 - 60, 60), el(0, c, w / 2 - 60, d / 2 - 60, s - 150)]).material($Upholstery));
o.push(stack([el(0, c - 20, w / 2 - 125, d / 2 - 80, s - 150), el(0, c - 20, w / 2 - 112, d / 2 - 66, s - 110), el(0, c - 20, w / 2 - 112, d / 2 - 66, s - 40), el(0, c - 20, w / 2 - 150, d / 2 - 105, s)]).material($Upholstery));
""", "Oat: ; Moss: Upholstery=Moss Fabric; Rust: Upholstery=Rust Fabric, Base=Black Ash")

family(A, "Fireside Wing Chair", "Width=760, Depth=820, Height=1080, Seat Height=440, @Upholstery=Navy Fabric, @Legs=Oak", """
let s = p.Seat_Height;
for l in legs(w - 80, d - 120, 170, 60, 30, 13, 20) { o.push(l.move(0, -60, 0).material($Legs)); }
o.push(cush(-w / 2 + 20, -d + 30, 150, w / 2 - 20, -80, s - 110, 30).material($Upholstery));
o.push(cush(-w / 2 + 115, -d + 10, s - 115, w / 2 - 115, -170, s, 40).material($Upholstery));
o.push(cush(-w / 2 + 70, -65, 0, w / 2 - 70, 65, h - 230, 45).rotate_x(-9).move(0, -205, 235).material($Upholstery));
for x in [-1, 1] {
    let q = cush(-50, -d + 60, 230, 50, -110, s + 170, 38);
    o.push(q.move(x * (w / 2 - 55), 0, 0).material($Upholstery));
    // the wing, curving out of the arm
    let g = polygon([[-330, s + 120], [-290, s + 330], [-330, h - 170], [-300, h - 70], [-90, h - 60], [-120, s + 120]]);
    let g = extrude(g, 55).rotate_x(90).rotate_z(90);
    o.push(g.move(x * (w / 2 - 70) - 27, 0, 0).material($Upholstery));
}
""", "Navy: ; Moss: Upholstery=Moss Fabric; Tan Leather: Upholstery=Tan Leather, Legs=Walnut")

family(A, "Sling Lounge Chair", "Width=720, Depth=800, Height=760, Seat Height=380, @Frame=Walnut, @Sling=Tan Leather", """
let s = p.Seat_Height;
for x in [-1, 1] {
    let a = x * (w / 2 - 20);
    o.push(sweep(rect(-18, -14, 18, 14), [[a, -d + 60, 0], [a, -d + 40, s + 170]]).material($Frame));
    o.push(sweep(rect(-18, -14, 18, 14), [[a, -110, 0], [a, -170, s + 170]]).material($Frame));
    o.push(rbox(-32, -d, s + 165, 32, -90, s + 187, 25).move(a, 0, 0).material($Frame));
    o.push(sweep(rect(-10, -16, 10, 16), [[a, -d + 50, s - 90], [a, -140, s - 150]]).material($Frame));
}
for q in [[-d + 60, s - 40], [-150, s - 130], [-25, h - 20]] { o.push(rod([[-w / 2 + 25, q[0], q[1]], [w / 2 - 25, q[0], q[1]]], 13).material($Frame)); }
for x in [-1, 1] { o.push(rod([[x * (w / 2 - 60), -190, s - 150], [x * (w / 2 - 60), -25, h]], 13).material($Frame)); }
// one hanging sling
o.push(sweep(rect(-w / 2 + 65, -5, w / 2 - 65, 5), [[0, -d + 45, s - 25], [0, -d + 200, s - 60], [0, -d / 2 + 40, s - 105], [0, -235, s - 95], [0, -160, s + 30], [0, -45, h - 12]]).material($Sling));
""", "Tan Leather: ; Oat and Oak: Frame=Oak, Sling=Oat Fabric")

family(A, "Rocking Chair", "Width=620, Depth=860, Height=1020, Seat Height=430, @Wood=Oak, @Cushion=Moss Fabric", """
let s = p.Seat_Height;
let path = |x| { let q = []; for i in 0..=12 { let y = -d + i * d / 12.0; let k = (y + d / 2) / (d / 2.0); q.push([x, y, 16 + 85 * k * k]); } q };
for x in [-1, 1] {
    let a = x * (w / 2 - 35);
    o.push(sweep(rect(-13, -16, 13, 16), path.call(a)).material($Wood));
    o.push(leg([a, -d + 190, 40], [x * (w / 2 - 60), -d + 220, s + 200], 13, 13).material($Wood));
    o.push(leg([a, -230, 25], [x * (w / 2 - 60), -250, s + 20], 13, 13).material($Wood));
    o.push(rod([[x * (w / 2 - 70), -260, s - 20], [x * (w / 2 - 90), -90, h]], 14).material($Wood));
    o.push(rbox(-30, -d + 170, s + 195, 30, -190, s + 217, 24).move(x * (w / 2 - 50), 0, 0).material($Wood));
}
o.push(rbox(-w / 2 + 50, -d + 200, s - 40, w / 2 - 50, -240, s - 15, 40).material($Wood));
o.push(cush(-w / 2 + 65, -d + 205, s - 15, w / 2 - 65, -265, s + 35, 22).material($Cushion));
for i in 0..5 { let z = s + 130 + i * (h - s - 170) / 4.0; let y = -260 + 170 * (z - s + 20) / (h - s + 20); o.push(bx(-w / 2 + 85, y - 9, z - 28, w / 2 - 85, y + 9, z + 28).material($Wood)); }
""", "Oak: ; Black: Wood=Black Ash, Cushion=Rust Fabric")

SOFA = """
let s = p.Seat_Height;
let n = max(p.Seats, 1);
let a = p.Arm_Width;
for x in [-1, 1] { for y in [-90, -d + 80] { o.push(leg([x * (w / 2 - 60), y, 0], [x * (w / 2 - 75), y, 130], 13, 19).material($Legs)); } }
if w > 1900 { for y in [-90, -d + 80] { o.push(leg([0, y, 0], [0, y, 130], 13, 19).material($Legs)); } }
o.push(rbox(-w / 2 + 25, -d + 35, 120, w / 2 - 25, -30, s - 165, 25).material($Upholstery));
for x in [-1, 1] { o.push(cush(-a / 2, -d + 15, 175, a / 2, -10, s + 150, min(a / 2.3, 55)).move(x * (w / 2 - a / 2), 0, 0).material($Upholstery)); }
o.push(cush(-w / 2 + a - 25, -170, 175, w / 2 - a + 25, 0, h - 70, 45).material($Upholstery));
let e = (w - 2 * a) / n;
for i in 0..n {
    let x = -w / 2 + a + e * i;
    o.push(cush(x + 3, -d, s - 170, x + e - 3, -200, s, 38).material($Upholstery));
    o.push(cush(x + 12, -80, 0, x + e - 12, 80, h - s + 30, 60).rotate_x(-10).move(0, -235, s - 15).material($Upholstery));
}
"""
family(S, "Harbour Sofa", "Width=2200, Depth=950, Height=820, Seat Height=430, Arm Width=170, #Seats=3, @Upholstery=Oat Fabric, @Legs=Oak",
       SOFA, "Two Seat: Width=1700, Seats=2; Three Seat: ; Three Seat Moss: Upholstery=Moss Fabric, Legs=Walnut; Four Seat: Width=2800, Seats=4")

family(S, "Harbour Corner Sofa", "Width=2700, Length=2200, Depth=950, Height=820, Seat Height=430, Arm Width=170, @Upholstery=Charcoal Fabric, @Legs=Black Steel", """
let s = p.Seat_Height;
let a = p.Arm_Width;
let l = max(p.Length, d + 400);
let x0 = -w / 2;
let x1 = w / 2;
for q in [[x0 + 80, -80], [x1 - 80, -80], [x0 + 80, -d + 80], [x1 - 80, -l + 80], [x1 - d + 80, -l + 80], [x1 - d + 80, -d + 80]] { o.push(cyl(q[0], q[1], 16, 0, 125).material($Legs)); }
o.push(bx(x0 + 25, -d + 35, 120, x1 - 25, -25, s - 165).material($Upholstery));
o.push(bx(x1 - d + 35, -l + 35, 120, x1 - 25, -d + 35, s - 165).material($Upholstery));
o.push(cush(x0, -d + 15, 175, x0 + a, -10, s + 150, 55).material($Upholstery));
o.push(cush(x1 - d + 15, -l, 175, x1 - 10, -l + a, s + 150, 55).material($Upholstery));
o.push(cush(x0 + a - 25, -170, 175, x1, 0, h - 70, 45).material($Upholstery));
o.push(cush(x1 - 170, -l + a - 25, 175, x1, -150, h - 71, 45).material($Upholstery));
let run = x1 - d - x0 - a;
let n = max(floor(run / 650.0).to_int(), 1);
let e = run / n;
for i in 0..n {
    let x = x0 + a + e * i;
    o.push(cush(x + 3, -d, s - 170, x + e - 3, -200, s, 38).material($Upholstery));
    o.push(cush(x + 12, -80, 0, x + e - 12, 80, h - s + 30, 60).rotate_x(-10).move(0, -235, s - 15).material($Upholstery));
}
o.push(cush(x1 - d + 3, -d, s - 170, x1 - 200, -200, s, 38).material($Upholstery));
let run = l - d - a;
let n = max(floor(run / 650.0).to_int(), 1);
let e = run / n;
for i in 0..n {
    let y = -d - e * (i + 1);
    o.push(cush(x1 - d + 3, y + 3, s - 170, x1 - 200, y + e - 3, s, 38).material($Upholstery));
    o.push(cush(-e / 2 + 12, -80, 0, e / 2 - 12, 80, h - s + 30, 60).rotate_x(-10).rotate_z(-90).move(x1 - 235, y + e / 2, s - 15).material($Upholstery));
}
""", "2700 x 2200: ; 3000 x 2600: Width=3000, Length=2600; Rust 2700 x 2200: Upholstery=Rust Fabric, Legs=Oak")

family(S, "Pebble Sofa", "Width=2300, Depth=1050, Height=760, Seat Height=410, @Upholstery=Rust Fabric, @Plinth=Walnut", """
let s = p.Seat_Height;
let c = -d / 2;
o.push(stack([el(0, c, w / 2 - 160, d / 2 - 150, 0), el(0, c, w / 2 - 160, d / 2 - 150, 70)]).material($Plinth));
o.push(stack([el(0, c, w / 2 - 90, d / 2 - 80, 70), el(0, c, w / 2 - 20, d / 2 - 15, 150), el(0, c, w / 2, d / 2, 260), el(0, c, w / 2 - 20, d / 2 - 15, s - 40), el(0, c, w / 2 - 110, d / 2 - 95, s)]).material($Upholstery));
// a back of plump channels that follows the curve and falls away at one end
let n = 11;
for i in 0..n {
    let a = 190 - i * 150.0 / (n - 1);
    let up = (h - s + 90) * (1.0 - 0.55 * (i / (n - 1.0)) * (i / (n - 1.0)));
    let x = (w / 2 - 95) * cosd(a);
    let y = c + (d / 2 - 95) * sind(a);
    let turn = atan(((d / 2) * cosd(a)) / (-(w / 2) * sind(a) - 0.001)) * 180 / PI();
    o.push(cush(-150, -85, s - 90, 150, 85, s - 90 + up, 55).rotate_z(turn).move(x, y, 0).material($Upholstery));
}
""", "Rust: ; Oat: Upholstery=Oat Fabric, Plinth=Oak")

family(S, "Chaise Longue", "Width=760, Depth=1650, Height=780, Seat Height=400, @Upholstery=Moss Fabric, @Legs=Brass", """
let s = p.Seat_Height;
for l in legs(w, d, 150, 70, 25, 9, 14) { o.push(l.material($Legs)); }
o.push(cush(-w / 2, -d, 140, w / 2, 0, s - 130, 30).material($Upholstery));
o.push(cush(-w / 2 + 8, -d + 6, s - 140, w / 2 - 8, -30, s, 45).material($Upholstery));
o.push(cush(-w / 2 + 8, -75, 0, w / 2 - 8, 75, h - s + 110, 60).rotate_x(-24).move(0, -270, s - 60).material($Upholstery));
o.push(rod([[-w / 2 + 40, -330, s + 90], [w / 2 - 40, -330, s + 90]], 75).material($Upholstery));
""", "Moss: ; Navy: Upholstery=Navy Fabric")

family(S, "Daybed", "Width=2000, Depth=900, Height=700, Seat Height=400, @Frame=Oak, @Mattress=Linen, @Cushions=Rust Fabric", """
let s = p.Seat_Height;
for x in [-1, 1] { for y in [-35, -d + 35] { o.push(bx(x * (w / 2 - 25) - 25, y - 25, 0, x * (w / 2 - 25) + 25, y + 25, if y == -35 { h } else { s + 100 }).material($Frame)); } }
o.push(bx(-w / 2 + 50, -d + 20, s - 190, w / 2 - 50, -20, s - 130).material($Frame));
for z in [s + 40, h - 80] { o.push(bx(-w / 2 + 50, -45, z, w / 2 - 50, -25, z + 60).material($Frame)); }
for x in [-1, 1] { o.push(bx(x * (w / 2 - 25) - 12, -d + 60, s + 30, x * (w / 2 - 25) + 12, -60, s + 90).material($Frame)); }
o.push(cush(-w / 2 + 55, -d + 15, s - 130, w / 2 - 55, -50, s, 35).material($Mattress));
let n = 3;
let e = (w - 200) / n;
for i in 0..n { o.push(cush(-e / 2 + 15, -75, 0, e / 2 - 15, 75, h - s + 40, 60).rotate_x(-12).move(-w / 2 + 100 + e * (i + 0.5), -140, s - 5).material($Cushions)); }
""", "Oak: ; Black and Navy: Frame=Black Ash, Cushions=Navy Fabric")

family(B, "Three-Legged Stool", "Diameter=360, Height=450, @Wood=Oak", """
let r = p.Diameter / 2;
o.push(lathe([[r - 18, h - 34], [r, h - 20], [r, h - 8], [r - 10, h], [r * 0.5, h - 6]]));
for i in 0..3 { let a = 90 + i * 120; o.push(leg([(r + 15) * cosd(a), (r + 15) * sind(a), 0], [(r - 70) * cosd(a), (r - 70) * sind(a), h - 25], 11, 17)); }
o = mt(o, $Wood);
""", "Oak: ; Walnut: Wood=Walnut; Low: Height=350, Diameter=320")

family(B, "Counter Stool", "Width=430, Depth=430, Height=900, Seat Height=650, @Frame=Black Steel, @Seat=Tan Leather", """
let s = p.Seat_Height;
let c = -d / 2;
for l in legs(w - 80, d - 80, s - 25, 60, 55, 10, 10) { o.push(l.move(0, -40, 0).material($Frame)); }
let a = w / 2 - 64;
let y0 = -d + 64;
let y1 = -64;
o.push(rod([[-a, y0, 220], [a, y0, 220], [a, y1, 220], [-a, y1, 220], [-a, y0, 220]], 8).material($Frame));
o.push(stack([el(0, c, w / 2 - 45, d / 2 - 45, s - 35), el(0, c, w / 2 - 15, d / 2 - 15, s - 20), el(0, c, w / 2 - 15, d / 2 - 15, s + 10), el(0, c, w / 2 - 50, d / 2 - 50, s + 28)]).material($Seat));
let q = [];
for i in 0..=8 { let b = 20 + i * 17.5; q.push([(w / 2 - 12) * cosd(b), c + (d / 2 - 12) * sind(b), h - 40]); }
o.push(sweep(rounded_rect(22, 80, 8).move(-11, -40), q).material($Seat));
for b in [40, 140] { o.push(rod([[(w / 2 - 70) * cosd(b), c + (d / 2 - 70) * sind(b), s - 15], [(w / 2 - 12) * cosd(b), c + (d / 2 - 12) * sind(b), s + 40], [(w / 2 - 12) * cosd(b), c + (d / 2 - 12) * sind(b), h - 45]], 8).material($Frame)); }
""", "Counter 650: ; Bar 750: Height=1000, Seat Height=750; Bar 750 Moss: Height=1000, Seat Height=750, Seat=Moss Fabric, Frame=Brass")

family(B, "Slatted Bench", "Width=1400, Depth=380, Height=450, @Wood=Oak, @Legs=Black Steel", """
let n = 5;
let e = d / n;
for i in 0..n { o.push(bx(-w / 2, -d + e * i + 4, h - 32, w / 2, -d + e * (i + 1) - 4, h).material($Wood)); }
for x in [-1, 1] {
    let a = x * (w / 2 - 170);
    o.push(rod([[a - 60, -d + 25, 0], [a, -d + 45, h - 40], [a, -45, h - 40], [a - 60, -25, 0]], 9).material($Legs));
    o.push(rod([[a + 60, -d + 25, 0], [a, -d + 60, h - 42], [a, -60, h - 42], [a + 60, -25, 0]], 9).material($Legs));
}
""", "1400: ; 1800: Width=1800")

family(B, "Round Pouf", "Diameter=600, Height=400, @Upholstery=Rust Fabric, @Piping=Tan Leather", """
let r = p.Diameter / 2;
o.push(lathe([[r - 45, 0], [r - 12, 40], [r, h * 0.35], [r, h * 0.65], [r - 12, h - 45], [r - 50, h - 8], [r * 0.4, h]]).material($Upholstery));
let q = [];
for i in 0..=24 { q.push([(r + 1) * cosd(i * 15), (r + 1) * sind(i * 15), h / 2]); }
o.push(sweep(ngon(8, 8), q).material($Piping));
""", "Rust 600: ; Oat 800: Diameter=800, Height=380, Upholstery=Oat Fabric")

family(B, "Upholstered Bench", "Width=1300, Depth=420, Height=460, @Upholstery=Navy Fabric, @Legs=Brass", """
for l in legs(w, d, h - 110, 60, 20, 9, 14) { o.push(l.material($Legs)); }
o.push(rbox(-w / 2 + 15, -d + 15, h - 120, w / 2 - 15, -15, h - 95, 30).material($Legs));
o.push(cush(-w / 2, -d, h - 95, w / 2, 0, h, 32).material($Upholstery));
""", "Navy: ; Oat: Upholstery=Oat Fabric, Legs=Oak")

family(B, "Beam Seating", "Width=2200, Depth=620, Height=800, Seat Height=440, #Seats=4, @Seat=Ink Blue Lacquer, @Frame=Brushed Steel", """
let s = p.Seat_Height;
let n = max(p.Seats, 1);
let e = w / n;
o.push(bx(-w / 2 + 60, -350, s - 110, w / 2 - 60, -290, s - 60).material($Frame));
for x in [-1, 1] {
    let a = x * (w / 2 - e / 2);
    o.push(bx(a - 25, -345, 30, a + 25, -295, s - 110).material($Frame));
    o.push(rbox(a - 30, -d + 20, 0, a + 30, -30, 30, 20).material($Frame));
}
for i in 0..n {
    let x = -w / 2 + e * (i + 0.5);
    o.push(bx(x - 60, -420, s - 62, x + 60, -230, s - 32).material($Frame));
    o.push(rbox(x - e / 2 + 25, -d + 40, s - 34, x + e / 2 - 25, -130, s, 60).material($Seat));
    o.push(rbox(-e / 2 + 25, -13, 0, e / 2 - 25, 13, h - s - 40, 12).rotate_x(-12).move(x, -115, s + 40).material($Seat));
    o.push(bx(x - 20, -170, s - 30, x + 20, -110, s + 70).material($Frame));
}
""", "Three Seats: Width=1650, Seats=3; Four Seats: ")

family(B, "Auditorium Seats", "Width=2800, Depth=700, Height=950, Seat Height=450, #Seats=5, @Upholstery=Navy Fabric, @Panel=Walnut", """
let s = p.Seat_Height;
let n = max(p.Seats, 1);
let e = (w - 60) / n;
for i in 0..=n {
    let x = -w / 2 + 30 + e * i;
    o.push(bx(x - 30, -d + 160, 0, x + 30, -150, s + 130).material($Panel));
    o.push(rbox(x - 34, -d + 130, s + 130, x + 34, -140, s + 165, 20).material($Panel));
}
for i in 0..n {
    let x = -w / 2 + 30 + e * (i + 0.5);
    o.push(cush(x - e / 2 + 36, -d, s - 90, x + e / 2 - 36, -190, s, 35).material($Upholstery));
    o.push(cush(-e / 2 + 36, -45, 0, e / 2 - 36, 45, h - s + 40, 35).rotate_x(-12).move(x, -195, s - 50).material($Upholstery));
    o.push(bx(-e / 2 + 40, 45, -40, e / 2 - 40, 60, h - s).rotate_x(-12).move(x, -195, s - 50).material($Panel));
}
""", "Five Seats: ; Eight Seats: Width=4440, Seats=8; Five Seats Rust: Upholstery=Rust Fabric, Panel=Black Ash")
