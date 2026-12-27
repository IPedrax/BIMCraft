"""What the family library's definitions are written with: parameters in a line of text, and a prelude of small Rhai
functions, of which a family's code holds only those it calls, so every file stands on its own."""
import re

import categories
import connections

FAMILIES = []

# The library's own finishes: colour, texture, and how clear. A family's file brings those it names.
MATERIALS = {
    "Oak": ((201, 166, 118), "boards", 0), "Walnut": ((110, 76, 52), "boards", 0), "Birch": ((226, 205, 168), None, 0),
    "Black Ash": ((52, 48, 46), None, 0), "White Lacquer": ((240, 239, 234), None, 0), "Sage Lacquer": ((142, 158, 137), None, 0),
    "Ink Blue Lacquer": ((52, 70, 92), None, 0), "Clay Lacquer": ((190, 122, 92), None, 0), "Sand Lacquer": ((214, 202, 182), None, 0),
    "Black Steel": ((48, 50, 53), None, 0), "Brushed Steel": ((172, 175, 179), "metal", 0), "White Steel": ((232, 233, 232), None, 0),
    "Galvanized Steel": ((150, 156, 160), "metal", 0), "Brass": ((190, 154, 86), None, 0), "Cast Iron": ((62, 63, 66), None, 0),
    "Oat Fabric": ((217, 206, 186), "fabric", 0), "Moss Fabric": ((112, 122, 88), "fabric", 0),
    "Charcoal Fabric": ((84, 86, 90), "fabric", 0), "Rust Fabric": ((176, 96, 62), "fabric", 0),
    "Navy Fabric": ((58, 74, 102), "fabric", 0), "Linen": ((236, 230, 218), "fabric", 0), "Tan Leather": ((168, 112, 72), None, 0),
    "Cane": ((208, 176, 124), "fabric", 0), "Glazed Ceramic": ((246, 246, 243), None, 0), "Mirror": ((206, 218, 224), None, 0),
    "Clear Glass": ((178, 206, 222), None, 70), "Frosted Glass": ((222, 232, 236), None, 35), "Opal Glass": ((250, 244, 226), None, 0),
    "Pale Stone": ((228, 225, 218), None, 0), "Dark Stone": ((74, 76, 80), None, 0), "Terracotta": ((186, 104, 74), None, 0),
    "Cast Concrete": ((178, 176, 170), "concrete", 0), "Screen": ((26, 28, 32), None, 0), "Rubber": ((40, 40, 42), None, 0),
    "Leaves": ((92, 124, 78), None, 0), "Pool Water": ((96, 176, 194), None, 40), "Signal Red": ((186, 44, 40), None, 0),
    "Meadow Green": ((74, 128, 88), None, 0), "Sand": ((222, 200, 156), None, 0), "Firebrick": ((158, 88, 66), "brick", 0),
    "Copper": ((184, 114, 78), None, 0), "Solar Cell": ((26, 36, 66), None, 0), "Absorber": ((34, 38, 58), None, 0),
    "Flame": ((236, 138, 52), None, 0), "Silhouette Black": ((0, 0, 0), None, 0),
    "Silhouette Grey": ((150, 152, 155), None, 0), "Silhouette White": ((250, 250, 250), None, 0),
}

PRELUDE = r"""
// A box from one corner to the other
fn bx(x0, y0, z0, x1, y1, z1) { box(x1 - x0, y1 - y0, z1 - z0).move(x0, y0, z0) }
// A regular outline of n sides: few, so the family stays light
fn ngon(r, n) { let q = []; for i in 0..n { q.push([r * cosd(i * 360.0 / n), r * sind(i * 360.0 / n)]); } polygon(q) }
// A round post of radius r from z0 to z1, its middle on (x, y)
fn cyl(x, y, r, z0, z1) { extrude(ngon(r, 24), z0, z1).move(x, y, 0) }
// A leg of radius r0 at the floor and r1 at the top, leaning from a to b
fn leg(a, b, r0, r1) { let s = loft(ngon(r0, 20), ngon(r1, 20).move(b[0] - a[0], b[1] - a[1]), b[2] - a[2]); s.move(a[0], a[1], a[2]) }
// A round bar along a path
fn rod(path, r) { sweep(ngon(r, 20), path) }
// Solids of a list, or one: moved, turned, mirrored, of a material
fn mv(s, x, y, z) { if type_of(s) == "array" { s.map(|q| mv(q, x, y, z)) } else { s.move(x, y, z) } }
fn rz(s, a) { if type_of(s) == "array" { s.map(|q| rz(q, a)) } else { s.rotate_z(a) } }
fn rx(s, a) { if type_of(s) == "array" { s.map(|q| rx(q, a)) } else { s.rotate_x(a) } }
fn mir(s) { if type_of(s) == "array" { s.map(|q| mir(q)) } else { s.mirror_x() } }
fn my(s) { if type_of(s) == "array" { s.map(|q| my(q)) } else { s.mirror_y() } }
fn mt(s, m) { if type_of(s) == "array" { s.map(|q| mt(q, m)) } else { s.material(m) } }
// A vessel of nested bowls, as a plan draws each solid's outline: `outs`, the rings of its outside from the floor up, and
// `inns`, those of its hollow from the rim's inner edge down. Its outside, its rim from ring `m` up, and its lining; with m 0
// the outside goes on over the rim
fn vessel(outs, inns, m, outside, inside) {
    // rings moved `e` mm out and `drop` down, no higher than `top`
    let push = |rings, e, drop, top| {
        let q = [];
        for r in rings {
            let c = [0.0, 0.0]; for a in r { c[0] += a[0] * 1.0 / r.len(); c[1] += a[1] * 1.0 / r.len(); }
            let g = []; for i in 0..r.len() { let x = r[i][0] - c[0]; let y = r[i][1] - c[1]; let k = 1 + e / max(sqrt(x * x + y * y), 1.0); g.push([c[0] + x * k, c[1] + y * k, min(r[i][2] * 1.0 - drop, top[i][2] * 1.0)]); }
            q.push(g);
        }
        q
    };
    let shell = |low, e, drop| { let top = low[low.len() - 1]; let q = low; q.push(push.call([inns[0]], 2.0, -100000, top)[0]); for r in push.call(inns.extract(1), e, drop, top) { q.push(r); } q };
    let under = |e, drop, top| { let q = push.call(inns.extract(1), e, drop, top); q.reverse(); q };
    let q = [];
    if m == 0 { q.push(stack(shell.call(outs, 5.5, 10)).material(outside)); } else {
        q.push(stack(shell.call(outs.extract(0, m + 1), 11.0, 18)).material(outside));
        let rim = under.call(8.0, 14, outs[m]); for r in outs.extract(m) { rim.push(r); }
        q.push(stack(shell.call(rim, 5.5, 10)).material(inside));
    }
    let lip = inns[0].map(|a| [a[0], a[1], a[2] + 0.5]);
    let bowl = under.call(3.0, 6, lip); bowl.push(push.call([inns[0]], 1.5, 0, inns[0])[0]); bowl.push(push.call([lip], 1.5, 0, lip)[0]); bowl.push(lip);
    for r in inns.extract(1) { bowl.push(r); }
    q.push(stack(bowl).material(inside));
    q
}
// `tub` as a vessel, so its hollow's edge shows in a plan
fn sink(x0, y0, z0, x1, y1, z1, r, wall, taper, deep, m) {
    vessel([rr(x0 + taper, y0 + taper, x1 - taper, y1 - taper, r - taper / 2, z0), rr(x0, y0, x1, y1, r, z1)],
        [rr(x0 + wall, y0 + wall, x1 - wall, y1 - wall, r - wall, z1), rr(x0 + wall + taper, y0 + wall + taper, x1 - wall - taper, y1 - wall - taper, r - wall, z1 - deep)], 0, m, m)
}
// An outline (its points anticlockwise) moved in by i and its corners rounded, as a ring for `stack`: a radius for them all or
// one each, 0 leaving a corner as it is. The same outline with other radii, none of them 0 where it wasn't, has as many points
fn edge(pts, rad, i, z) {
    let n = pts.len();
    let v = [];
    let dir = |a, b| { let l = max(sqrt((b[0] - a[0]) * (b[0] - a[0]) * 1.0 + (b[1] - a[1]) * (b[1] - a[1]) * 1.0), 0.001); [(b[0] - a[0]) / l, (b[1] - a[1]) / l, l] };
    for k in 0..n {
        let u = dir.call(pts[(k + n - 1) % n], pts[k]);
        let t = dir.call(pts[k], pts[(k + 1) % n]);
        let m = max(1.0 + u[0] * t[0] + u[1] * t[1], 0.2);
        v.push([pts[k][0] - i * (u[1] + t[1]) / m, pts[k][1] + i * (u[0] + t[0]) / m]);
    }
    let q = [];
    for k in 0..n {
        let r = if type_of(rad) == "array" { rad[k] * 1.0 } else { rad * 1.0 };
        let b = v[k];
        if r <= 0.0 { q.push([b[0], b[1], z]); } else {
            let u = dir.call(v[(k + n - 1) % n], b);
            let t = dir.call(b, v[(k + 1) % n]);
            let c = min(r, min(u[2], t[2]) * 0.48);
            for j in 0..5 { let s = j / 4.0; let e = (1 - s) * (1 - s) * c; let f = s * s * c; q.push([b[0] - u[0] * e + t[0] * f, b[1] - u[1] * e + t[1] * f, z]); }
        }
    }
    q
}
// A closed skin over rings of as many points each, listed from the bottom up
fn stack(rings) {
    let n = rings[0].len();
    let pts = [];
    let faces = [];
    let mid = |r| { let c = [0.0, 0.0, 0.0]; for q in r { for k in 0..3 { c[k] += q[k] * 1.0 / r.len(); } } c };
    pts.push(mid.call(rings[0]));
    for r in rings { for q in r { pts.push(q); } }
    pts.push(mid.call(rings[rings.len() - 1]));
    let end = pts.len() - 1;
    for i in 0..n {
        let k = (i + 1) % n;
        faces.push([0, 1 + k, 1 + i]);
        for m in 0..(rings.len() - 1) {
            let q = 1 + m * n;
            faces.push([q + i, q + k, q + n + k]);
            faces.push([q + i, q + n + k, q + n + i]);
        }
        faces.push([end, end - n + i, end - n + k]);
    }
    mesh(pts, faces)
}
// Rings for it: a rounded rectangle, and an ellipse
fn rr(x0, y0, x1, y1, r, z) {
    r = max(1.0, min(r * 1.0, min(x1 - x0, y1 - y0) / 2.0 - 0.5));
    let q = [];
    for c in [[x1 - r, y1 - r, 0], [x0 + r, y1 - r, 90], [x0 + r, y0 + r, 180], [x1 - r, y0 + r, 270]] {
        for i in 0..=3 { let a = c[2] + i * 30; q.push([c[0] + r * cosd(a), c[1] + r * sind(a), z]); }
    }
    q
}
fn el(cx, cy, a, b, z) { let q = []; for i in 0..24 { q.push([cx + a * cosd(i * 15), cy + b * sind(i * 15), z]); } q }
// A profile of [radius, height] turned round z, from its foot up and, where it is hollow, down inside
fn lathe(prof) { stack(prof.map(|q| el(0, 0, max(q[0], 0.5), max(q[0], 0.5), q[1]))) }
// An upright slab with rounded corners in plan
fn rbox(x0, y0, z0, x1, y1, z1, r) { stack([rr(x0, y0, x1, y1, r, z0), rr(x0, y0, x1, y1, r, z1)]) }
// A cushion: every edge soft
fn cush(x0, y0, z0, x1, y1, z1, r) {
    let rings = [];
    let c = r * 1.6;
    for q in [[r * 0.8, 0], [r * 0.25, r * 0.3], [0, r], [0, z1 - z0 - r], [r * 0.25, z1 - z0 - r * 0.3], [r * 0.8, z1 - z0]] {
        let i = q[0];
        rings.push(rr(x0 + i, y0 + i, x1 - i, y1 - i, c - i, z0 + q[1]));
    }
    stack(rings)
}
// A tub: rounded, flaring from the floor to the rim, hollow down to its bottom
fn tub(x0, y0, z0, x1, y1, z1, r, wall, taper, deep) {
    stack([rr(x0 + taper, y0 + taper, x1 - taper, y1 - taper, r - taper / 2, z0), rr(x0, y0, x1, y1, r, z1),
        rr(x0 + wall, y0 + wall, x1 - wall, y1 - wall, r - wall, z1),
        rr(x0 + wall + taper, y0 + wall + taper, x1 - wall - taper, y1 - wall - taper, r - wall, z1 - deep)])
}
// A wall k thick that follows an ellipse from one angle to another, in n upright channels: each its own solid, as a plan
// outlines a solid by its hull
fn wrap(cx, cy, a, b, k, from, to, n, z0, z1) {
    let q = [];
    let at = |i, e| [cx + (a - e) * cosd(from + (to - from) * i / (n * 1.0)), cy + (b - e) * sind(from + (to - from) * i / (n * 1.0))];
    for i in 0..n { q.push(extrude(polygon([at.call(i, 0), at.call(i + 0.5, 0), at.call(i + 1, 0), at.call(i + 1, k), at.call(i, k)]), z0, z1)); }
    q
}
// Four leaning legs under a w by d top, its back on y 0
fn legs(w, d, h, inset, splay, r0, r1) {
    let q = [];
    for s in [-1, 1] { for y in [-inset, -d + inset] {
        let sy = if y == -inset { 1 } else { -1 };
        q.push(leg([s * (w / 2 - inset + splay), y + sy * splay, 0], [s * (w / 2 - inset), y, h], r0, r1));
    } }
    q
}
// A cabinet's front from (x0, z0) to (x1, z1), standing before y, with a shadow gap round it
fn front(x0, z0, x1, z1, y) { bx(x0 + 2, y - 19, z0 + 2, x1 - 2, y, z1 - 2) }
// Its pull: a slim bar on two posts, lying or upright, its middle on (x, z)
fn pull(x, z, len, up, y) {
    let l = len / 2.0;
    if up { [bx(x - 5, y - 34, z - l, x + 5, y - 26, z + l), bx(x - 4, y - 27, z - l + 12, x + 4, y, z - l + 20), bx(x - 4, y - 27, z + l - 20, x + 4, y, z + l - 12)] }
    else { [bx(x - l, y - 34, z - 5, x + l, y - 26, z + 5), bx(x - l + 12, y - 27, z - 4, x - l + 20, y, z + 4), bx(x + l - 20, y - 27, z - 4, x + l - 12, y, z + 4)] }
}
// A tap: a stem that bends forward, and its lever
fn tap(x, y, z, high, reach) {
    [cyl(x, y, 22, z, z + 12), rod([[x, y, z], [x, y, z + high], [x, y - reach, z + high], [x, y - reach, z + high - 35]], 10),
        bx(x + 10, y - 7, z + high * 0.45, x + 55, y + 7, z + high * 0.45 + 9)]
}
// What a pipe or a duct joins: a short end of it that stops at `at`, facing `to`, `len` of it back into the body, with a
// collar at its mouth
fn port(at, to, len, outline, collar) {
    let s = [extrude(outline, -len, 0), extrude(collar, -min(len, 12), 0)];
    if to[2] < 0 { s = s.map(|q| q.rotate_x(180)); }
    if to[2] == 0 { let a = if to[0] > 0 { 90 } else if to[0] < 0 { -90 } else if to[1] > 0 { 180 } else { 0 }; s = s.map(|q| q.rotate_x(90).rotate_z(a)); }
    s.map(|q| q.move(at[0], at[1], at[2]))
}
// A flat outline drawn upright (x and z), as thick as from y0 to y1
fn slab(profile, y0, y1) { extrude(profile, y1 - y0).rotate_x(90).move(0, y1, 0) }
// Jambs and head round an opening w wide and h tall: open at the floor
fn jambs(w, h, f, y0, y1) {
    slab(polygon([[-w / 2, 0], [-w / 2 + f, 0], [-w / 2 + f, h - f], [w / 2 - f, h - f], [w / 2 - f, 0], [w / 2, 0], [w / 2, h], [-w / 2, h]]), y0, y1)
}
// The casings on the wall's two faces, c wide and k thick, lapping the frame
fn casings(w, h, c, k, t) {
    let a = w / 2 - 8;
    let u = polygon([[-a - c, 0], [-a, 0], [-a, h - 8], [a, h - 8], [a, 0], [a + c, 0], [a + c, h - 8 + c], [-a - c, h - 8 + c]]);
    [slab(u, t / 2, t / 2 + k), slab(u, -t / 2 - k, -t / 2)]
}
// Its strike's stop, behind a leaf as thick as lt that is flush with the outer face
fn stops(w, h, f, lt, t) { jambs(w - 2 * f, h - f, 12, t / 2 - lt - 30, t / 2 - lt - 3) }
// A leaf from x 0 to w, z 0 to h and y -t to 0. Each cell is [x0, z0, x1, z1, thickness, glass?], set in the leaf's middle
fn leaf(w, h, t, cells, wood, glass) {
    let o = rect(w, h);
    for c in cells { o = o.hole(rect(c[0], c[1], c[2], c[3])); }
    let q = [slab(o, -t, 0).material(wood)];
    for c in cells {
        let m = if c[5] { glass } else { wood };
        q.push(bx(c[0], -t / 2 - c[4] / 2.0, c[1], c[2], -t / 2 + c[4] / 2.0, c[3]).material(m));
        if !c[5] && c[4] > 14 && c[2] - c[0] > 120 {
            q.push(bx(c[0] + 35, -t / 2 - c[4] / 2.0 - 5, c[1] + 35, c[2] - 35, -t / 2 + c[4] / 2.0 + 5, c[3] - 35).material(wood));
        }
    }
    q
}
// Lever handles on both faces of a leaf t thick, their roses on (x, z), the levers toward -x
fn levers(x, z, t) {
    let q = [];
    for s in [1, -1] {
        let y = if s == 1 { 0 } else { -t };
        q.push(bx(x - 22, min(y, y + s * 7), z - 22, x + 22, max(y, y + s * 7), z + 22));
        q.push(rod([[x, y, z], [x, y + s * 48, z], [x - 118, y + s * 48, z]], 9));
    }
    q
}
// An upright bar handle on both faces
fn bars(x, z0, z1, t) {
    let q = [];
    for s in [1, -1] {
        let y = if s == 1 { 0 } else { -t };
        q.push(cyl(x, y + s * 55, 14, z0, z1));
        for z in [z0 + 120, z1 - 120] { q.push(rod([[x, y, z], [x, y + s * 55, z]], 8)); }
    }
    q
}
// A window's ring from (x0, z0) to (x1, z1), f wide, between y0 and y1
fn ring(x0, z0, x1, z1, f, y0, y1) { slab(rect(x0, z0, x1, z1).hole(rect(x0 + f, z0 + f, x1 - f, z1 - f)), y0, y1) }
// A sash: its ring, a sealed unit of two panes and their spacer
fn sash(x0, z0, x1, z1, f, y0, y1, frame, glass) {
    let m = (y0 + y1) / 2.0;
    let u = f - 8;
    [ring(x0, z0, x1, z1, f, y0, y1).material(frame), bx(x0 + u, m - 12, z0 + u, x1 - u, m - 8, z1 - u).material(glass),
        bx(x0 + u, m + 8, z0 + u, x1 - u, m + 12, z1 - u).material(glass), ring(x0 + u, z0 + u, x1 - u, z1 - u, 10, m - 8, m + 8).material(frame)]
}
// The sills: outside sloping past the wall's face, and a board inside
fn sills(w, t, y0, y1, out, inside) {
    let q = [];
    q.push(extrude(polygon([[y1, 0], [t / 2 + 40, -8], [t / 2 + 40, -32], [t / 2 + 34, -32], [t / 2 + 34, -13], [y1, -5]]), w).rotate_x(90).rotate_z(90).move(-w / 2, 0, 5).material(out));
    if t / 2 + y0 > 5 { q.push(bx(-w / 2 - 30, -t / 2 - 45, -25, w / 2 + 30, -t / 2, 0).material(inside)); q.push(bx(-w / 2, -t / 2, -25, w / 2, y0, 0).material(inside)); }
    q
}
// A tuft of leaves: pointed blades leaning out round a stem
fn tuft(n, long, wide, lean, z) {
    let q = [];
    for i in 0..n {
        let a = i * 137.5;
        let l = long * (0.7 + 0.3 * ((i * 7) % 5) / 4.0);
        let k = lean * (0.45 + 0.55 * ((i * 3) % 7) / 6.0);
        let b = mesh([[-4, 0, 0], [4, 0, 0], [0, 6, 0], [-wide / 2, l * 0.55, 0], [wide / 2, l * 0.55, 0], [0, l * 0.55, 9], [0, l, 3]],
            [[0, 2, 1], [0, 1, 4, 5], [0, 5, 3], [3, 5, 6], [5, 4, 6], [0, 3, 2], [1, 2, 4], [2, 3, 6], [2, 6, 4]]);
        q.push(b.rotate_x(90 - k).rotate_z(a).move(0, 0, z));
    }
    q
}
"""


def _split():
    found = {}
    parts = re.split(r"\n(?=// |fn )", PRELUDE.strip("\n"))
    note = ""
    for p in parts:
        if p.startswith("//") and "\nfn " not in p:
            note = p + "\n"
            continue
        name = re.search(r"(?:^|\n)fn (\w+)", p)[1]
        found[name] = note + p
        note = ""
    return found


FUNCTIONS = _split()


def script(code):
    """A form's whole script: the functions it calls, its sizes under short names, and the solids it pushes to `o`."""
    code = re.sub(r"\$(\w+)", r"p.\1_Material", code.strip("\n"))
    own = "".join(m[0] for m in re.finditer(r"^(?://[^\n]*\n)*fn (?:[^\n]*\}\n|.*?^\}\n)", code, re.M | re.S))
    code = re.sub(r"^(?://[^\n]*\n)*fn (?:[^\n]*\}\n|.*?^\}\n)", "", code, flags=re.M | re.S).strip("\n")
    used, todo = [], [own + code]
    while todo:
        text = re.sub(r"//.*", "", todo.pop())
        for n in FUNCTIONS:
            if n not in used and re.search(rf"(?<![\w.]){n}\(", text):
                used.append(n)
                todo.append(FUNCTIONS[n])
    head = "".join(f"let {v} = p.{n};\n" for v, n in (("w", "Width"), ("d", "Depth"), ("h", "Height"), ("t", "Wall_Thickness"))
                   if re.search(rf"(?<![\w.]){v}(?![\w(])", re.sub(r"//.*|\|[^|]*\|", "", code)) and f"let {v} =" not in code)
    body = f"{head}let o = [];\n{code}\no\n"
    lib = "\n".join([FUNCTIONS[n] for n in FUNCTIONS if n in used] + ([own.strip("\n")] if own else []))
    return (lib + "\n\n// ---- the family ----\n" if lib else "") + body


def params(text):
    """`Width=900, #Shelves=4, ?Arms=yes, @Frame=Oak, +Load=60`: lengths, whole numbers, yes or no, materials, and volts or VA;
    `~` before one makes it each placed one's own."""
    out = []
    for item in filter(None, (x.strip() for x in text.split(","))):
        name, value = (x.strip() for x in item.split("="))
        own = name[0] == "~"
        name = name.lstrip("~")
        kind = {"#": "integer", "?": "yesno", "@": "material", "+": "number"}.get(name[0], "length")
        if kind != "length":
            name = name[1:]
        if kind == "material":
            assert value in MATERIALS, value
            out.append({"name": name + " Material", "kind": kind, "value": value, "group": "materials-and-finishes"})
        elif kind == "number":
            out.append({"name": name, "kind": kind, "value": int(value), "group": "electrical"})
        elif kind == "yesno":
            out.append({"name": name, "kind": kind, "value": value == "yes", "group": "visibility"})
        else:
            out.append({"name": name, "kind": kind, "value": int(value), "group": "dimensions"})
        if own:
            out[-1]["instance"] = True
    return out


def types(text, ps):
    """`Single: Width=900, Bed=Oak; Double: Width=1600`: each type and what it changes; none, one named Standard."""
    kinds = {p["name"]: p["kind"] for p in ps}
    out = {}
    for t in filter(None, (x.strip() for x in text.split(";"))):
        name, _, rest = t.partition(":")
        values = {}
        for item in filter(None, (x.strip() for x in rest.split(","))):
            k, v = (x.strip() for x in item.split("="))
            if k + " Material" in kinds and k not in kinds:
                k += " Material"
                assert v in MATERIALS, v
            values[k] = v if kinds[k] == "material" else v == "yes" if kinds[k] == "yesno" else int(v)
        out[name.strip()] = values
    return out or {"Standard": {}}


def family(folder, name, ps, code, ty="", category="furniture", symbols=(), hidden="", **more):
    """One family. `code` is a form in every view; `hidden` one that a plan leaves out, its symbols drawn for it."""
    category, said = categories.of(folder, name, category)
    more = {**more, **said}
    joins = connections.of(name, more.pop("joins", ()))
    ps = params(ps)
    for n, v in connections.electrical(joins).items():
        if n not in [p["name"] for p in ps]:
            ps.append({"name": n, "kind": "number", "value": v, "group": "electrical"})
    forms = [(code, {})] if code else []
    if hidden:
        forms.append((hidden, {"visibility": {"plan": False}}))
    forms += more.pop("forms", [])
    stubs = connections.stubs(joins, [p["name"] for p in ps])
    if stubs:
        forms.append((stubs, {} if code else {"visibility": {"plan": False}}))
    if joins:
        more["connectors"] = [c for c, _ in joins]
    FAMILIES.append({"folder": folder, "name": name, "category": category, "parameters": ps, "types": types(ty, ps),
                     "symbols": list(symbols), "forms": [(script(c), o) for c, o in forms], **more})


ALL_LEVELS = {}


def line(*pts, sub=None, **more):
    s = {"line": [[str(a), str(b)] for a, b in pts], "visibility": ALL_LEVELS, **more}
    return {**s, "subcategory": sub} if sub else s


def arc(x, y, r, a, b, sub=None, **more):
    s = {"arc": {"centre": [str(x), str(y)], "radius": str(r), "from": a, "to": b}, "visibility": ALL_LEVELS, **more}
    return {**s, "subcategory": sub} if sub else s


def high(x0, y0, x1, y1):
    """What hangs over a plan's cut: its outline from above, dashed."""
    return line((x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0), style="Overhead Lines")


FACE = "Wall Thickness / 2"


def swing(x, run, left=True, y=FACE, out=1, thick="Leaf Thickness"):
    """A leaf standing open square to the wall, hinged on `x`, and the quarter circle it swings."""
    s, sy = (1 if left else -1), out
    e = f"{y} + {sy} * ({run})"
    x1 = f"{x} + {s} * {thick}"
    a = (0, 90) if left else (90, 180)
    if out < 0:
        a = (270, 360) if left else (180, 270)
    return [line((x, y), (x, e), (x1, e), (x1, y), (x, y), sub="Opening"), arc(x, y, run, *a, sub="Opening")]
