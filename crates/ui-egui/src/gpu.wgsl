// The 3D view on the graphics card: the passes that make the picture the processor's rasterizer makes (core `view3d.rs`).
//   1. vs_scene / fs_scene: the opaque surfaces into a colour target (shaded and textured) and an id target (the plane a pixel
//      shows and its element), with their depth; then vs_instanced / fs_scene, each shape's copies, placed. Under a section box,
//      fs_scene_cut, which keeps only what lies in it. Then vs_dot / fs_dot, a scan's points, in the same targets and depth.
//   2. vs_scene and vs_instanced_clear / fs_clear: the surfaces seen through, the nearest of them where it is nearer than anything opaque, into a
//      colour, plane, element and depth targets of their own (only when the view sees through something).
//   3. vs_full / fs_post: an edge in each layer wherever its plane changes between a pixel and the one to its right or below it, and
//      across a surface only two pixels across (`sliver`) (where
//      the view shows its edges) and a silhouette as wide as the view says, else the shaded colour (in ambient shadow where the
//      view shows them, read off the opaque depth round the pixel; tinted halfway where selected), else the ground; and over it
//      what is seen through, including its strokes, blended.
//   4. vs_line / fs_line: each level's plane and name as lines, where nothing opaque nearer hides them.
//   5. vs_full / fs_marks: the work plane and its patch (core `PlaneMark`), each pixel's ray met with the plane, blended over
//      the picture where nothing opaque is nearer, as the processor's `Image::draw_marks` lays them.
//   A scan's index's nodes are drawn in pass 1 too, by vs_node / fs_dot: each node's points as 16-bit places in its box.
//   On a card with 64-bit atomics, both kinds of points are drawn instead by a compute pass after pass 1 (gpu/points.wgsl, compiled
//   after this file), into the same targets.
//   Eye-dome lighting darkens a point's pixel in pass 3 by how far it lies behind its neighbours (`dome`); in a parallel view
//   cs_near first finds the nearest depth in the picture, which the distances are taken from.
//   In wireframe, passes 1 and 2 have nothing to draw and pass 3 only paper, and vs_wire / fs_wire draw every edge over it; then
//   vs_wire_tinted / fs_wire, those tinted, over the rest.
// Lengths are mm. A colour is 0 to 255 in each channel, as the processor keeps it, and is divided down only on its way out.

struct Globals {
    // xyz: the picture's right, up and toward the camera (unit). w: how far a mm goes in clip space across and up (at a mm in
    // front of the eye, in perspective), and how far in depth (0.5 over the depth the mesh reaches, which is half the clip
    // volume, so depths are 0 to 1).
    right: vec4<f32>,
    up: vec4<f32>,
    back: vec4<f32>,
    // xyz: the model point in the middle of the picture, from the mesh's origin. w: pixels a mm.
    aim: vec4<f32>,
    // xyz: the mesh's origin in the model, which a texture is laid by. w: 1 where paper and ink swap, on a dark canvas.
    origin: vec4<f32>,
    // rgb: the ground the surfaces stand on. w: 1 in hidden line, where surfaces and ground are paper.
    ground: vec4<f32>,
    // xy: the picture's size, px. z: how much nearer a surface may be than a line and still leave it showing, in depth (in
    // perspective, that over the depth a line is past the far end, 1.5 px over the focal length). w: 1 where the view sees
    // through something.
    size: vec4<f32>,
    // In perspective (x above 0), as the core's `Camera` projects: x the lens's focal length, px; y how far the eye is from
    // the aim, mm; and the depth (larger nearer, 1 at the near plane and 0 at the far one) z + w / ahead, for a point ahead mm
    // in front of the eye.
    lens: vec4<f32>,
    // The view's Graphic Display Options: x 1 where it shows its edges, y a silhouette's width (px, 0 for none), z 1 where it
    // shows ambient shadows, w 1 where it has a background of its own (which shows where nothing is drawn, left clear), 2
    // where it lights the scans' points by eye-dome lighting, 3 both.
    display: vec4<f32>,
    // The section box from the mesh's origin: its least corner (w: 1 where there is one) and its greatest (w: the nearest
    // opaque depth in the picture, which cs_near finds for eye-dome lighting in a parallel view).
    cut_lo: vec4<f32>,
    cut_hi: vec4<f32>,
    // The work plane and its patch, drawn over the picture (pass 5).
    marks: array<Mark, 2>,
    // Where the view's light comes from, when not from the viewer: xyz toward it in the model, w what a face loses as it
    // turns its back on it (0: the viewer's light, worked out from the camera).
    light: vec4<f32>,
    // The cast shadows' map (the core's `shadow::ShadowMap`, its depths in `cast_depths`), as its `Frame` places it. xyz:
    // its right (w: texels a mm), its up (w: a texel's size, mm) and toward the light (w: 1 where the view casts shadows).
    cast_right: vec4<f32>,
    cast_up: vec4<f32>,
    cast_back: vec4<f32>,
    // xyz: the map's target from the mesh's origin.
    cast_at: vec4<f32>,
    // xy: the map's size, texels.
    cast_size: vec4<f32>,
    // The core's `OUT_SQUARE`, `OUT_EDGE_ON`, `DEPTH_SPARE` and `HIDDEN_LINE_TONE`.
    cast_k: vec4<f32>,
}

// A rectangle of a plane drawn over the picture, as the core's `PlaneMark`.
struct Mark {
    // xyz: a point of it, from the mesh's origin. w: 1 where it is drawn.
    origin: vec4<f32>,
    // xyz: across it (unit). w: its grid's step, mm (0 for none).
    across: vec4<f32>,
    // xyz: up it (unit, square to across). w: how many pixels wide its outline is.
    up: vec4<f32>,
    // Its least corner across and up from the origin (xy), and its greatest (zw).
    span: vec4<f32>,
    // Premultiplied, 0 to 1.
    fill: vec4<f32>,
    grid: vec4<f32>,
    edge: vec4<f32>,
}

// A point `d` from the aim in clip space: parallel, or seen from the eye.
fn to_clip(d: vec3<f32>) -> vec4<f32> {
    let x = dot(d, g.right.xyz);
    let y = dot(d, g.up.xyz);
    let z = dot(d, g.back.xyz);
    if g.lens.x > 0.0 {
        let ahead = g.lens.y - z;
        return vec4<f32>(x * g.right.w, y * g.up.w, g.lens.z * ahead + g.lens.w, ahead);
    }
    return vec4<f32>(x * g.right.w, y * g.up.w, 0.5 + z * g.back.w, 1.0);
}

struct Owner {
    // rgb: the edge colour; w: how much of the element shows over what is behind it, 1 for opaque.
    edge: vec4<f32>,
    // rgb: the tint; w: 1 where the element is tinted.
    tint: vec4<f32>,
    // The element's pattern frame: where its surface pattern starts (x, y, absolute mm) and its turn's sine and cosine.
    frame: vec4<f32>,
}

struct Skin {
    size: vec2<f32>,
    turn: vec2<f32>,
    offset: vec2<f32>,
    // The finest level: where it starts in `texels`, and its width and height, a half each.
    finest: vec2<u32>,
    // The level looked up: where it starts in `texels`, its width and height (0 for no texture). w: how many of the finest
    // level's pixels a pixel covers, a float's bits.
    level: vec4<u32>,
}

struct Lay {
    // xyz: where it is measured from (from the mesh's origin; of a copy's shape, in its axes). w: 0 a plane, 1 a cylinder
    // or a cone, 2 a sphere.
    origin: vec4<f32>,
    // xyz: its axes. w: the radius; how much longer its slope is than its axis; and the texture.
    x: vec4<f32>,
    y: vec4<f32>,
    z: vec4<f32>,
    // The picture turned (two rows), then moved (xy); z: how many times as big as it is made.
    turn: vec4<f32>,
    shift: vec4<f32>,
}

struct Seg {
    // xyz: an end; w: how many px wide.
    a: vec4<f32>,
    b: vec4<f32>,
    color: vec4<f32>,
}

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> owners: array<Owner>;
@group(0) @binding(2) var<storage, read> segs: array<Seg>;
@group(0) @binding(3) var<storage, read> skins: array<Skin>;
@group(0) @binding(4) var<storage, read> texels: array<u32>;
// Each copy's triangles' plane numbers, from where its instance says.
@group(0) @binding(5) var<storage, read> planes: array<u32>;
// How each curved surface's picture is rolled round it, as the core's `gpu::Lay` packs it.
@group(0) @binding(6) var<storage, read> lays: array<Lay>;

@group(1) @binding(0) var scene_color: texture_2d<f32>;
@group(1) @binding(1) var scene_ids: texture_2d<u32>;
@group(1) @binding(2) var scene_depth: texture_depth_2d;

// The shadow map's depths, a row of texels after another: bound for the opaque surfaces alone, which take the shadows.
@group(1) @binding(3) var<storage, read> cast_depths: array<f32>;

@group(2) @binding(0) var clear_color: texture_2d<f32>;
@group(2) @binding(1) var clear_ids: texture_2d<u32>;
@group(2) @binding(4) var clear_depth: texture_depth_2d;

// Lit from over the viewer's left shoulder, a face turned away from the light keeping 62%; or by the view's own light,
// which stands in the model, as the core's `light::Shade` has it.
fn lit(n: vec3<f32>) -> f32 {
    if g.light.w > 0.0 {
        let d = dot(n, g.light.xyz);
        return 0.62 + 0.38 * max(d, 0.0) + g.light.w * min(d, 0.0);
    }
    let light = normalize(-0.35 * g.right.xyz + 0.55 * g.up.xyz + 0.75 * g.back.xyz);
    return 0.62 + 0.38 * max(dot(n, light), 0.0);
}

fn texel(s: Skin, x: i32, y: i32) -> vec3<f32> {
    let w = i32(s.level.y);
    let h = i32(s.level.z);
    let t = texels[s.level.x + u32(((y % h) + h) % h * w + ((x % w) + w) % w)];
    return vec3<f32>(f32(t & 255u), f32((t >> 8u) & 255u), f32((t >> 16u) & 255u));
}

// What `Sampler::at` gives: the texture laid over the face's plane at the point `world` (from the mesh's origin), across
// the plane's level direction and up it, wrapping and blended between the four pixels round it.
// A face as high up as this is a ground's: its texture lies in plan, as the processor's `basis` has it.
const PAVED: f32 = 0.5;

// Where a point of a flat face is across it and up it.
fn flat_at(world: vec3<f32>, n: vec3<f32>, frame: vec4<f32>) -> vec2<f32> {
    // A ground's top takes the plan's axes, turned by the element's pattern angle, so one paving runs over its folds;
    // anything steeper takes the level across its own face. The processor's `basis` and `textured` ask it the same way.
    var across = vec3<f32>(1.0, 0.0, 0.0);
    var up = vec3<f32>(0.0, 1.0, 0.0);
    var p = world + g.origin.xyz;
    // A frame with no turn at all (sine and cosine both 0) is no ground's: a roof's or a wall's runs along its own face.
    if n.z > PAVED && (frame.z != 0.0 || frame.w != 0.0) {
        across = vec3<f32>(frame.w, frame.z, 0.0);
        up = vec3<f32>(-frame.z, frame.w, 0.0);
        p = vec3<f32>(p.x - frame.x, p.y - frame.y, p.z);
    } else {
        let level = vec3<f32>(-n.y, n.x, 0.0);
        if dot(level, level) >= 0.0001 {
            across = normalize(level);
        }
        up = normalize(cross(n, across));
    }
    return vec2<f32>(dot(p, across), dot(p, up));
}

// Where a point of a curved surface is across it and up it, rolled out as the core's `Lay::at` does.
fn laid_at(l: Lay, p: vec3<f32>) -> vec2<f32> {
    let d = p - l.origin.xyz;
    let q = vec3<f32>(dot(d, l.x.xyz), dot(d, l.y.xyz), dot(d, l.z.xyz));
    let roll = u32(l.origin.w);
    var at = q.xy;
    if roll == 1u {
        at = vec2<f32>(l.x.w * atan2(q.y, q.x), q.z * l.y.w);
    } else if roll == 2u {
        at = vec2<f32>(l.x.w * atan2(q.y, q.x), l.x.w * atan2(q.z, length(q.xy)));
    }
    return vec2<f32>(dot(at, l.turn.xy), dot(at, l.turn.zw)) + l.shift.xy;
}

// The texture `id` at `at`, mm across and up, laid `scale` times as big as it is.
fn skin_color(id: u32, at: vec2<f32>, scale: f32) -> vec3<f32> {
    var s = skins[id];
    if s.level.y == 0u || s.level.z == 0u {
        return vec3<f32>(128.0);
    }
    if abs(scale - 1.0) > 0.00001 {
        // The level as the core's `level_for` finds it, each half the one before.
        var start = s.finest.x;
        var w = s.finest.y & 0xffffu;
        var h = s.finest.y >> 16u;
        var left = u32(floor(max(log2(bitcast<f32>(s.level.w) / scale), 0.0) + 0.5));
        while left > 0u && (w > 1u || h > 1u) {
            start += w * h;
            w = max(w / 2u, 1u);
            h = max(h / 2u, 1u);
            left -= 1u;
        }
        s.level = vec4<u32>(start, w, h, 0u);
    }
    let ox = at.x - s.offset.x;
    let oy = at.y - s.offset.y;
    let x = ox * s.turn.y + oy * s.turn.x;
    let y = oy * s.turn.y - ox * s.turn.x;
    let fu = x / s.size.x;
    let fv = -y / s.size.y;
    let px = (fu - floor(fu)) * f32(s.level.y) - 0.5;
    let py = (fv - floor(fv)) * f32(s.level.z) - 0.5;
    let x0 = floor(px);
    let y0 = floor(py);
    let tx = px - x0;
    let ty = py - y0;
    let ix = i32(x0);
    let iy = i32(y0);
    let a = texel(s, ix, iy);
    let b = texel(s, ix + 1, iy);
    let c = texel(s, ix, iy + 1);
    let d = texel(s, ix + 1, iy + 1);
    let mixed = (a * (1.0 - tx) + b * tx) * (1.0 - ty) + (c * (1.0 - tx) + d * tx) * ty;
    return floor(clamp(mixed, vec3<f32>(0.0), vec3<f32>(255.0)));
}

// The normals come as 16-bit signed fractions. The look is the texture's number with the top bit set where the face is textured
// (which shows its texture, never its colour), else the colour.
struct SceneIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) face: vec4<f32>,
    @location(3) look: u32,
    @location(4) owner: u32,
    @location(5) plane: u32,
}

const TEXTURED: u32 = 0x80000000u;
// Of a look's texture: it is a curved surface's, and the rest its place in `lays`.
const LAID: u32 = 0x40000000u;

// A look's texture, 0 for none.
fn tex_of(look: u32) -> u32 {
    return select(0u, look & ~TEXTURED, (look & TEXTURED) != 0u);
}

struct SceneOut {
    @builtin(position) clip: vec4<f32>,
    // How lit the corner is as the face shows its front, and as it shows its back.
    @location(0) light: vec2<f32>,
    @location(1) @interpolate(flat) base: vec3<f32>,
    @location(2) @interpolate(flat) ids: vec2<u32>,
    @location(3) world: vec3<f32>,
    @location(4) @interpolate(flat) face: vec3<f32>,
    @location(5) @interpolate(flat) tex: u32,
    // Where a curved surface's picture is laid by: from the mesh's origin, or in a copy's shape's axes.
    @location(6) laid: vec3<f32>,
}

// A surface's corner: where it is from the mesh's origin, its normal and its face's, and the rest as a vertex holds them.
fn scene_out(position: vec3<f32>, normal: vec3<f32>, face: vec3<f32>, color: u32, ids: vec2<u32>, tex: u32) -> SceneOut {
    var o: SceneOut;
    o.clip = to_clip(position - g.aim.xyz);
    let n = normalize(normal);
    o.light = vec2<f32>(lit(n), lit(-n));
    o.base = vec3<f32>(f32(color & 255u), f32((color >> 8u) & 255u), f32((color >> 16u) & 255u));
    o.ids = ids;
    o.world = position;
    o.laid = position;
    o.face = normalize(face);
    o.tex = tex;
    return o;
}

// Whether an owner is left out: an element an edit's patch drawn over the mesh made again (its edge's w below 0).
fn left_out(owner: u32) -> bool {
    return owner != 0u && owners[owner - 1u].edge.w < 0.0;
}

// A triangle of an owner left out, all its corners at one point outside the picture: nothing is drawn of it.
fn gone(o: SceneOut) -> SceneOut {
    var out = o;
    out.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
    return out;
}

@vertex
fn vs_scene(v: SceneIn) -> SceneOut {
    let o = scene_out(v.position, v.normal.xyz, v.face.xyz, v.look, vec2<u32>(v.plane, v.owner), tex_of(v.look));
    if left_out(v.owner) {
        return gone(o);
    }
    return o;
}

// A copy of a shape: where its shape's origin is from the mesh's origin, where its axes go (square to each other: turned, and a
// run's tube stretched), its element, and where its planes are (less a third of where its shape's vertices start, so that this
// and the vertex's index find its own).
struct InstanceIn {
    @location(7) at: vec3<f32>,
    @location(8) x: vec3<f32>,
    @location(9) y: vec3<f32>,
    @location(10) z: vec3<f32>,
    @location(11) owner: u32,
    @location(12) planes: u32,
    // Its element as the part of it seen through.
    @location(13) clear_owner: u32,
}

fn moved(v: vec3<f32>, c: InstanceIn) -> vec3<f32> {
    return v.x * c.x + v.y * c.y + v.z * c.z;
}

// A normal along each axis by its share over the axis's length squared: square to the surface however it is stretched.
fn normal_of(n: vec3<f32>, c: InstanceIn) -> vec3<f32> {
    let w = vec3<f32>(1.0 / dot(c.x, c.x), 1.0 / dot(c.y, c.y), 1.0 / dot(c.z, c.z));
    return normalize(moved(n * w, c));
}

fn placed(v: SceneIn, c: InstanceIn, k: u32, owner: u32) -> SceneOut {
    let plane = planes[c.planes + k / 3u];
    let position = moved(v.position, c) + c.at;
    var o = scene_out(position, normal_of(v.normal.xyz, c), normal_of(v.face.xyz, c), v.look, vec2<u32>(plane, owner), tex_of(v.look));
    o.laid = v.position;
    if left_out(owner) {
        return gone(o);
    }
    return o;
}

@vertex
fn vs_instanced(v: SceneIn, c: InstanceIn, @builtin(vertex_index) k: u32) -> SceneOut {
    return placed(v, c, k, c.owner);
}

// What is seen through of a copy, drawn with those seen through (fs_clear).
@vertex
fn vs_instanced_clear(v: SceneIn, c: InstanceIn, @builtin(vertex_index) k: u32) -> SceneOut {
    return placed(v, c, k, c.clear_owner);
}

struct SceneTargets {
    @location(0) color: vec4<f32>,
    @location(1) ids: vec2<u32>,
}

// Whether the shadow map's texel is nearer the light than `z`: past the map's edge nothing was drawn.
fn cast_dark(tx: i32, ty: i32, z: f32) -> f32 {
    let size = vec2<i32>(g.cast_size.xy);
    if tx < 0 || ty < 0 || tx >= size.x || ty >= size.y {
        return 0.0;
    }
    return select(0.0, 1.0, cast_depths[u32(ty * size.x + tx)] > z);
}

// How much of the light reaches a point of a face whose normal, on the side seen, is `n`, as the core's `ShadowMap::lit`
// works it out: the point tested a little out along the normal, the nine texels round it weighed by where it lies in its own.
fn cast_lit(world: vec3<f32>, n: vec3<f32>) -> f32 {
    let facing = clamp(dot(n, g.cast_back.xyz), -1.0, 1.0);
    let texel = g.cast_up.w;
    let out = g.cast_k.x + g.cast_k.y * sqrt(max(1.0 - facing * facing, 0.0));
    let d = world + n * (texel * out) - g.cast_at.xyz;
    let x = g.cast_size.x / 2.0 + dot(d, g.cast_right.xyz) * g.cast_right.w;
    let y = g.cast_size.y / 2.0 - dot(d, g.cast_up.xyz) * g.cast_right.w;
    let z = dot(d, g.cast_back.xyz) + texel * g.cast_k.z;
    let cx = floor(x);
    let cy = floor(y);
    var wx = vec3<f32>(1.0 - (x - cx), 1.0, x - cx);
    var wy = vec3<f32>(1.0 - (y - cy), 1.0, y - cy);
    var dark = 0.0;
    for (var j = 0; j < 3; j++) {
        for (var i = 0; i < 3; i++) {
            dark += wx[i] * wy[j] * cast_dark(i32(cx) + i - 1, i32(cy) + j - 1, z);
        }
    }
    return clamp(1.0 - dark / 4.0, 0.0, 1.0);
}

// What a cast shadow leaves of the colour of a face at `world`, 1 in the open, as the core's `ShadowMap::leaves`: shaded, a
// face in shadow shows what one turned straight from the light does (`Shade::shadowed`); in hidden line, one tone for a face in shadow and one turned
// from the light. The face's normal is taken on the side the camera sees.
fn cast_leaves(world: vec3<f32>, face: vec3<f32>) -> f32 {
    if g.cast_back.w < 0.5 {
        return 1.0;
    }
    var to_eye = g.back.xyz;
    if g.lens.x > 0.0 {
        to_eye = g.aim.xyz + g.back.xyz * g.lens.y - world;
    }
    let n = select(face, -face, dot(face, to_eye) < 0.0);
    let d = dot(n, g.light.xyz);
    var share = 0.0;
    if d > 0.0 {
        share = cast_lit(world, n);
    }
    if g.ground.w > 0.5 {
        return 1.0 - (1.0 - g.cast_k.w) * (1.0 - share);
    }
    let open = 0.62 + 0.38 * max(d, 0.0) + g.light.w * min(d, 0.0);
    if d > 0.0 && open > 1e-9 {
        return (0.62 - g.light.w * (1.0 - share) + 0.38 * d * share) / open;
    }
    return 1.0;
}

// A surface's colour, lit (0 to 255), untinted: the tint is the picture's (fs_post), so a selection changes no surface.
fn shaded(in: SceneOut, front: bool) -> vec3<f32> {
    var c = in.base;
    if (in.tex & LAID) != 0u {
        let l = lays[in.tex & ~LAID];
        c = skin_color(u32(l.z.w), laid_at(l, in.laid), l.shift.z);
    } else if in.tex != 0u {
        var frame = vec4<f32>(0.0);
        if in.ids.y != 0u {
            frame = owners[in.ids.y - 1u].frame;
        }
        c = skin_color(in.tex, flat_at(in.world, in.face, frame), 1.0);
    }
    return floor(c * select(in.light.y, in.light.x, front) + vec3<f32>(0.5));
}

fn scene_targets(in: SceneOut, front: bool) -> SceneTargets {
    var out: SceneTargets;
    // In cast shadow: the colour darkened, and what the shadow leaves kept beside it for hidden line, whose surfaces are
    // paper (fs_post).
    let left = cast_leaves(in.world, in.face);
    out.color = vec4<f32>(floor(shaded(in, front) * left + vec3<f32>(0.5)) / 255.0, left);
    out.ids = in.ids;
    return out;
}

@fragment
fn fs_scene(in: SceneOut, @builtin(front_facing) front: bool) -> SceneTargets {
    return scene_targets(in, front);
}

// Whether a surface's point lies outside the section box, as `Boxed::holds` asks it.
fn cut_away(world: vec3<f32>) -> bool {
    return any(world < g.cut_lo.xyz) || any(world > g.cut_hi.xyz);
}

@fragment
fn fs_scene_cut(in: SceneOut, @builtin(front_facing) front: bool) -> SceneTargets {
    if cut_away(in.world) {
        discard;
    }
    return scene_targets(in, front);
}

// Only nearer than what is opaque there: as near is behind it. Two surfaces in one plane, a wall's face and a copy's back flush
// against it, come out apart here where the processor's depths are equal, as a card snaps each triangle's corners to 1/256 of a pixel:
// so as near is within a sixty-fourth of how far the depth runs across a pixel, and a few of f32's steps.
@fragment
fn fs_clear(in: SceneOut, @builtin(front_facing) front: bool) -> SceneTargets {
    let tie = max(fwidth(in.clip.z) / 64.0, 2.5e-7);
    if in.clip.z <= textureLoad(scene_depth, vec2<i32>(in.clip.xy), 0) + tie || (g.cut_lo.w > 0.5 && cut_away(in.world)) {
        discard;
    }
    var out: SceneTargets;
    out.color = vec4<f32>(shaded(in, front) / 255.0, 1.0);
    out.ids = in.ids;
    return out;
}

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

// A plane, its owner and its depth in either the opaque or the nearest translucent layer.
fn plane_and_owner(q: vec2<i32>, clear: bool) -> vec2<u32> {
    if clear {
        return textureLoad(clear_ids, q, 0).xy;
    }
    return textureLoad(scene_ids, q, 0).xy;
}

fn surface_depth(q: vec2<i32>, clear: bool) -> f32 {
    if clear {
        return textureLoad(clear_depth, q, 0);
    }
    return textureLoad(scene_depth, q, 0);
}

fn ids_at(x: i32, y: i32, clear: bool) -> vec2<u32> {
    let size = vec2<i32>(g.size.xy);
    if x < 0 || y < 0 || x >= size.x || y >= size.y {
        return vec2<u32>(0u, 0u);
    }
    return plane_and_owner(vec2<i32>(x, y), clear);
}

// A colour target's pixel as 0 to 255.
fn bytes(c: vec4<f32>) -> vec3<f32> {
    return floor(c.xyz * 255.0 + vec3<f32>(0.5));
}

// The depth of the surface at a pixel: 0 where nothing is, at a scan point and outside the picture.
fn depth_at(x: i32, y: i32, clear: bool) -> f32 {
    let q = vec2<i32>(x, y);
    if any(q < vec2<i32>(0)) || any(q >= vec2<i32>(g.size.xy)) || plane_and_owner(q, clear).x == DOT_PLANE {
        return 0.0;
    }
    return surface_depth(q, clear);
}

// A pixel's worth of depth where the depth is `d`, as the core's `Camera::slack` gives it.
fn worth(d: f32) -> f32 {
    if g.lens.x > 0.0 {
        return (d - g.lens.z) / g.lens.x;
    }
    return g.back.w / g.aim.w;
}

// How lit the surface at a pixel of depth `z` is under ambient shadows, as the core's `ambient` works it out: as dark as the
// surfaces round it rise toward the eye on both sides of it.
fn ambient(x: i32, y: i32, z: f32) -> f32 {
    var offsets = array<vec2<i32>, 8>(
        vec2<i32>(12, 0), vec2<i32>(0, 12), vec2<i32>(8, 8), vec2<i32>(8, -8),
        vec2<i32>(6, 0), vec2<i32>(0, 6), vec2<i32>(4, 4), vec2<i32>(4, -4),
    );
    let px = worth(z);
    var sum = 0.0;
    var n = 0.0;
    for (var i = 0; i < 8; i++) {
        let o = offsets[i];
        let a = depth_at(x + o.x, y + o.y, false);
        let b = depth_at(x - o.x, y - o.y, false);
        let unit = px * length(vec2<f32>(o));
        if a <= 0.0 || b <= 0.0 || !(unit > 0.0) || abs(a - z) > 4.0 * unit || abs(b - z) > 4.0 * unit {
            continue;
        }
        sum += ((a + b) * 0.5 - z) / unit;
        n += 1.0;
    }
    if n == 0.0 {
        return 1.0;
    }
    return 1.0 - 0.6 * clamp(sum / n, 0.0, 1.0);
}

// Whether two neighbouring pixels, each its depth and plane, have a silhouette between them: one on a surface and one on
// nothing, or on two surfaces four pixels' worth apart in depth.
fn gap(d0: f32, p0: u32, d1: f32, p1: u32) -> bool {
    if (d0 > 0.0) != (d1 > 0.0) {
        return true;
    }
    return d0 > 0.0 && p0 != p1 && abs(d0 - d1) > 4.0 * worth(max(d0, d1));
}

// Whether a plane is a soft surface's, a low-poly plant's (the core's `SOFT_PLANE`), which has no line of its own.
fn is_soft(p: u32) -> bool {
    return p != DOT_PLANE && (p & SOFT_PLANE) != 0u;
}

// Whether two neighbouring pixels on different planes may have a line between them, as the core's `line_between`: always in
// hidden line and between surfaces that aren't soft; never on a soft one's own outline; and where something stands in front of
// a soft one, told by lying nearer than it by four pixels' worth and twice as much again as it slopes a pixel.
fn line_between(a: vec2<i32>, b: vec2<i32>, clear: bool) -> bool {
    let soft_a = is_soft(ids_at(a.x, a.y, clear).x);
    let soft_b = is_soft(ids_at(b.x, b.y, clear).x);
    if g.ground.w > 0.5 || !(soft_a || soft_b) {
        return true;
    }
    if soft_a && soft_b {
        return false;
    }
    var hard = a;
    var leaf = b;
    if soft_a {
        hard = b;
        leaf = a;
    }
    let front = depth_at(hard.x, hard.y, clear);
    let back = depth_at(leaf.x, leaf.y, clear);
    if front <= 0.0 || back <= 0.0 {
        return false;
    }
    let past = 2 * hard - leaf;
    let beyond = depth_at(past.x, past.y, clear);
    var slope = 0.0;
    if beyond > 0.0 && ids_at(past.x, past.y, clear).x == ids_at(hard.x, hard.y, clear).x {
        slope = abs(beyond - front);
    }
    return front - back > 4.0 * worth(front) + 2.0 * slope;
}

// Whether a pixel is in a silhouette as wide as the view says: whether the square one wider than it, from half its width before
// the pixel, holds two neighbours with a silhouette between them, as the core's `outlines` finds.
fn outlined(x: i32, y: i32, clear: bool) -> bool {
    let width = min(i32(g.display.y), 10);
    if width <= 0 {
        return false;
    }
    let size = vec2<i32>(g.size.xy);
    let corner = vec2<i32>(x - width / 2, y - width / 2);
    var above_d: array<f32, 11>;
    var above_p: array<u32, 11>;
    var above_in: array<bool, 11>;
    for (var j = 0; j <= width; j++) {
        var left_d = 0.0;
        var left_p = 0u;
        var left_in = false;
        for (var i = 0; i <= width; i++) {
            let q = corner + vec2<i32>(i, j);
            var inside = q.x >= 0 && q.y >= 0 && q.x < size.x && q.y < size.y;
            var d = 0.0;
            var p = 0u;
            if inside {
                p = plane_and_owner(q, clear).x;
                d = surface_depth(q, clear);
            }
            // The processor finds silhouettes before a scan's points are drawn: a pixel a point covers is asked of no neighbour.
            if p == DOT_PLANE {
                inside = false;
            }
            if inside && left_in && gap(left_d, left_p, d, p) && line_between(q - vec2<i32>(1, 0), q, clear) {
                return true;
            }
            if inside && above_in[i] && gap(above_d[i], above_p[i], d, p) && line_between(q - vec2<i32>(0, 1), q, clear) {
                return true;
            }
            above_d[i] = d;
            above_p[i] = p;
            above_in[i] = inside;
            left_d = d;
            left_p = p;
            left_in = inside;
        }
    }
    return false;
}

// A colour on a dark canvas, where paper and ink swap, as `canvas::color` has it.
fn inked(c: vec3<f32>) -> vec3<f32> {
    if g.origin.w < 0.5 {
        return c;
    }
    let shift = 255.0 - max(c.x, max(c.y, c.z)) - min(c.x, min(c.y, c.z));
    return floor(vec3<f32>(26.0) + floor(clamp(c + vec3<f32>(shift), vec3<f32>(0.0), vec3<f32>(255.0)) * 206.0 / 255.0));
}

// Whether the pixel at (x, y), on plane `here`, is the first of a surface two pixels across between others (a face seen nearly
// edge on, a door leaf's top under its head), which is edge throughout rather than its colour showing between its two lines a
// pixel here and there: the processor's `view3d::edge_at`.
fn sliver(x: i32, y: i32, here: u32, clear: bool) -> bool {
    if here == 0u || here == DOT_PLANE {
        return false;
    }
    let size = vec2<i32>(g.size.xy);
    let across = x >= 1 && x + 2 < size.x && plane_differs(x - 1, y, here, clear) && plane_same(x + 1, y, here, clear) && plane_differs(x + 2, y, here, clear)
        && line_between(vec2<i32>(x - 1, y), vec2<i32>(x, y), clear) && line_between(vec2<i32>(x + 1, y), vec2<i32>(x + 2, y), clear);
    let down = y >= 1 && y + 2 < size.y && plane_differs(x, y - 1, here, clear) && plane_same(x, y + 1, here, clear) && plane_differs(x, y + 2, here, clear)
        && line_between(vec2<i32>(x, y - 1), vec2<i32>(x, y), clear) && line_between(vec2<i32>(x, y + 1), vec2<i32>(x, y + 2), clear);
    return across || down;
}

// Whether the pixel at (x, y) shows a surface on another plane than `here`, or nothing (a point is neither).
fn plane_differs(x: i32, y: i32, here: u32, clear: bool) -> bool {
    let p = ids_at(x, y, clear).x;
    return p != DOT_PLANE && p != here;
}

// Whether the pixel at (x, y) shows plane `here` (not a point).
fn plane_same(x: i32, y: i32, here: u32, clear: bool) -> bool {
    let p = ids_at(x, y, clear).x;
    return p != DOT_PLANE && p == here;
}

// The same edge test for each layer. Hidden line draws its edges whatever the view says.
fn edge_at(x: i32, y: i32, here: u32, right: u32, below: u32, clear: bool) -> bool {
    if here == DOT_PLANE {
        return false;
    }
    if g.display.x > 0.5 || g.ground.w > 0.5 {
        let size = vec2<i32>(g.size.xy);
        let at = vec2<i32>(x, y);
        if (x + 1 < size.x && right != DOT_PLANE && right != here && line_between(at, at + vec2<i32>(1, 0), clear))
            || (y + 1 < size.y && below != DOT_PLANE && below != here && line_between(at, at + vec2<i32>(0, 1), clear))
            || sliver(x, y, here, clear) {
            return true;
        }
    }
    return outlined(x, y, clear);
}

// For a stroke outside its surface, take the ink and opacity from a visible neighbour, as in the core's clear_ink.
fn clear_neighbour(at: vec2<i32>) -> u32 {
    let behind = textureLoad(scene_depth, at, 0);
    let width = min(i32(g.display.y), 10);
    let corner = at - vec2<i32>(width / 2);
    for (var j = 0; j <= max(width, 1); j++) {
        for (var i = 0; i <= max(width, 1); i++) {
            if width == 0 && i + j != 1 {
                continue;
            }
            let q = corner + vec2<i32>(i, j);
            let v = ids_at(q.x, q.y, true);
            if v.y != 0u && v.x != DOT_PLANE && !is_soft(v.x) && textureLoad(clear_depth, q, 0) > behind {
                return v.y;
            }
        }
    }
    return 0u;
}

@fragment
fn fs_post(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let x = i32(frag.x);
    let y = i32(frag.y);
    let here = ids_at(x, y, false);
    let right = ids_at(x + 1, y, false);
    let below = ids_at(x, y + 1, false);
    let on_dot = here.x == DOT_PLANE;
    let lines = g.ground.w > 0.5;
    let edge = edge_at(x, y, here.x, right.x, below.x, false);
    var rgb = select(g.ground.xyz, vec3<f32>(255.0), lines);
    if edge {
        // In the tint where the pixel's own element is tinted, else in the edge colour of the first element of it, the pixel
        // to its right and the one below it that shows one.
        var color = vec3<f32>(48.0);
        if here.y != 0u && owners[here.y - 1u].tint.w > 0.5 {
            color = owners[here.y - 1u].tint.xyz;
        } else if here.y != 0u {
            color = owners[here.y - 1u].edge.xyz;
        } else if right.y != 0u && right.x != DOT_PLANE {
            color = owners[right.y - 1u].edge.xyz;
        } else if below.y != 0u && below.x != DOT_PLANE {
            color = owners[below.y - 1u].edge.xyz;
        }
        rgb = color;
    } else if here.y != 0u {
        if !lines || on_dot {
            rgb = bytes(textureLoad(scene_color, vec2<i32>(x, y), 0));
        } else if g.cast_back.w > 0.5 {
            // Hidden line's paper, in the one tone of a cast shadow where the surface is in one.
            rgb = floor(rgb * textureLoad(scene_color, vec2<i32>(x, y), 0).w + vec3<f32>(0.5));
        }
        if on_dot && g.display.w > 1.5 {
            rgb = floor(rgb * dome(x, y));
        }
        if g.display.z > 0.5 && !on_dot {
            rgb = floor(rgb * ambient(x, y, textureLoad(scene_depth, vec2<i32>(x, y), 0)) + vec3<f32>(0.5));
        }
        if owners[here.y - 1u].tint.w > 0.5 {
            rgb = floor((rgb + owners[here.y - 1u].tint.xyz) / 2.0);
        }
    }
    // Over it, the nearest surface seen through, as much of it as the view lets show (and a tinted one always a little, or
    // selecting it would show nothing).
    var glass = false;
    if g.size.w > 0.5 {
        let front = ids_at(x, y, true);
        let stroke = edge_at(x, y, front.x, ids_at(x + 1, y, true).x, ids_at(x, y + 1, true).x, true);
        var clear = front.y;
        if stroke && clear == 0u {
            clear = clear_neighbour(vec2<i32>(x, y));
        }
        if clear != 0u {
            let owner = owners[clear - 1u];
            var s = select(bytes(textureLoad(clear_color, vec2<i32>(x, y), 0)), owner.edge.xyz, stroke);
            var weight = owner.edge.w;
            if owner.tint.w > 0.5 {
                s = select(floor((s + owner.tint.xyz) / 2.0), owner.tint.xyz, stroke);
                weight = max(weight, 0.35);
            }
            glass = weight > 0.0;
            rgb = floor(rgb + (s - rgb) * weight + vec3<f32>(0.5));
        }
    }
    // Nothing here: the view's own background shows, painted under the picture.
    if g.display.w % 2.0 > 0.5 && !edge && here.y == 0u && !glass {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(inked(rgb) / 255.0, 1.0);
}

// How far from the eye, mm, what a pixel of opaque depth `d` shows lies, as the core's `eye_dome` takes it: in perspective
// how far ahead of the eye; in a parallel view how far behind the nearest thing in the picture, and ten widths of the view more.
fn dome_distance(d: f32) -> f32 {
    if g.lens.x > 0.0 {
        return g.lens.w / (d - g.lens.z);
    }
    return (g.cut_hi.w - d) / g.back.w + 20.0 / g.right.w;
}

// How lit by eye-dome lighting the point at a pixel is, 0 to 1, as the core's `eye_dome`: of the four pixels two off, how far
// (in the log of the distance from the eye) it lies behind those nearer, averaged, shaded by exp(-300 x). One with nothing
// there counts, as lying behind it.
fn dome(x: i32, y: i32) -> f32 {
    let me = textureLoad(scene_depth, vec2<i32>(x, y), 0);
    let a = dome_distance(me);
    if me <= 0.0 || !(a > 0.0) {
        return 1.0;
    }
    let size = vec2<i32>(g.size.xy);
    var offsets = array<vec2<i32>, 4>(vec2<i32>(2, 0), vec2<i32>(-2, 0), vec2<i32>(0, 2), vec2<i32>(0, -2));
    var sum = 0.0;
    var n = 0.0;
    for (var i = 0; i < 4; i++) {
        let q = vec2<i32>(x, y) + offsets[i];
        if q.x < 0 || q.y < 0 || q.x >= size.x || q.y >= size.y {
            continue;
        }
        n += 1.0;
        let d = textureLoad(scene_depth, q, 0);
        let b = dome_distance(d);
        if d > 0.0 && b > 0.0 {
            sum += max(0.0, log(a) - log(b));
        }
    }
    if n == 0.0 {
        return 1.0;
    }
    return exp(-(sum / n) * 300.0);
}

// The nearest opaque depth in the picture, as the bits of a float (which order as the floats do, all being positive).
@group(2) @binding(2) var<storage, read_write> nearest: atomic<u32>;

@compute @workgroup_size(8, 8)
fn cs_near(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(scene_depth);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let d = textureLoad(scene_depth, vec2<i32>(id.xy), 0);
    if d > 0.0 {
        atomicMax(&nearest, bitcast<u32>(d));
    }
}

// The plane a pixel showing a scan's point holds: past any surface's.
const DOT_PLANE: u32 = 0xffffffffu;
// The bit of a soft surface's plane: the core's `SOFT_PLANE`.
const SOFT_PLANE: u32 = 0x80000000u;

struct DotIn {
    @location(0) at: vec3<f32>,
    @location(1) color: u32,
    @location(2) owner: u32,
}

struct DotOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) color: vec3<f32>,
    @location(1) @interpolate(flat) ids: vec2<u32>,
}

// A point as the processor's `dots` draws it: two pixels each way from the one nearest, all at the point's own depth, kept whole
// or not at all by a section box. One with nothing to draw is a point of nothing.
@vertex
fn vs_dot(v: DotIn, @builtin(vertex_index) i: u32) -> DotOut {
    return dot_at(v.at, v.color, v.owner, i);
}

// A node of a scan's index (`gpu::NodeUp`): its points' least corner from the mesh's origin and the step of their 16-bit
// places, mm; and its owner, as the mesh numbers them.
struct Node {
    min: vec4<f32>,
    step: vec4<f32>,
    owner: vec4<u32>,
}

@group(1) @binding(3) var<uniform> node: Node;

// A node's point: x and y as 16-bit places in its box, z, and its colour.
struct NodeIn {
    @location(0) xy: u32,
    @location(1) z: u32,
    @location(2) color: u32,
}

@vertex
fn vs_node(v: NodeIn, @builtin(vertex_index) i: u32) -> DotOut {
    let q = vec3<f32>(f32(v.xy & 0xffffu), f32(v.xy >> 16u), f32(v.z));
    return dot_at(node.min.xyz + q * node.step.xyz, v.color, node.owner.x, i);
}

// Corner `i` of the point at `at` (from the mesh's origin), of its colour and owner.
fn dot_at(at: vec3<f32>, color: u32, owner: u32, i: u32) -> DotOut {
    var o: DotOut;
    o.clip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    if g.cut_lo.w > 0.5 && (any(at < g.cut_lo.xyz) || any(at > g.cut_hi.xyz)) {
        return o;
    }
    if g.lens.x > 0.0 && g.lens.y - dot(at - g.aim.xyz, g.back.xyz) <= 0.0 {
        return o;
    }
    let seen = to_pixel(at);
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(2.0, 0.0), vec2<f32>(0.0, 2.0),
        vec2<f32>(0.0, 2.0), vec2<f32>(2.0, 0.0), vec2<f32>(2.0, 2.0),
    );
    let xy = floor(seen.xy - vec2<f32>(0.5)) + corners[i];
    // A point nearer than the near plane is drawn all the same, as near as depth goes.
    o.clip = vec4<f32>(xy.x / g.size.x * 2.0 - 1.0, 1.0 - xy.y / g.size.y * 2.0, min(seen.z, 1.0), 1.0);
    o.color = vec3<f32>(f32(color & 255u), f32((color >> 8u) & 255u), f32((color >> 16u) & 255u));
    o.ids = vec2<u32>(DOT_PLANE, owner);
    return o;
}

@fragment
fn fs_dot(in: DotOut) -> SceneTargets {
    var out: SceneTargets;
    out.color = vec4<f32>(in.color / 255.0, 1.0);
    out.ids = in.ids;
    return out;
}

// A point of a scan the view sees through, drawn with the surfaces seen through (fs_clear): only nearer than what is opaque there,
// as the processor's are, the nearest of them and of those surfaces holding the pixel.
@fragment
fn fs_dot_clear(in: DotOut) -> SceneTargets {
    if in.clip.z <= textureLoad(scene_depth, vec2<i32>(in.clip.xy), 0) {
        discard;
    }
    var out: SceneTargets;
    out.color = vec4<f32>(in.color / 255.0, 1.0);
    out.ids = in.ids;
    return out;
}

// A node's numbers when it is drawn with what is seen through, whose pass binds the opaque targets second.
@group(2) @binding(3) var<uniform> node_seen_through: Node;

@vertex
fn vs_node_clear(v: NodeIn, @builtin(vertex_index) i: u32) -> DotOut {
    let q = vec3<f32>(f32(v.xy & 0xffffu), f32(v.xy >> 16u), f32(v.z));
    return dot_at(node_seen_through.min.xyz + q * node_seen_through.step.xyz, v.color, node_seen_through.owner.x, i);
}

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) color: vec3<f32>,
    @location(1) depth: f32,
}

// Where a model point is in the picture: its pixel, and its depth (0 to 1; larger is nearer).
fn to_pixel(p: vec3<f32>) -> vec3<f32> {
    let d = p - g.aim.xyz;
    if g.lens.x > 0.0 {
        let ahead = g.lens.y - dot(d, g.back.xyz);
        let k = g.lens.x / ahead;
        return vec3<f32>(
            g.size.x * 0.5 + dot(d, g.right.xyz) * k,
            g.size.y * 0.5 - dot(d, g.up.xyz) * k,
            g.lens.z + g.lens.w / ahead,
        );
    }
    return vec3<f32>(
        g.size.x * 0.5 + dot(d, g.right.xyz) * g.aim.w,
        g.size.y * 0.5 - dot(d, g.up.xyz) * g.aim.w,
        0.5 + dot(d, g.back.xyz) * g.back.w,
    );
}

// Each segment is a quad of two triangles, as wide as it says and half a pixel longer at each end.
@vertex
fn vs_line(@builtin(vertex_index) i: u32, @builtin(instance_index) k: u32) -> LineOut {
    let s = segs[k];
    let a = to_pixel(s.a.xyz);
    let b = to_pixel(s.b.xyz);
    let d = b.xy - a.xy;
    var along = vec2<f32>(1.0, 0.0);
    if length(d) > 0.0001 {
        along = normalize(d);
    }
    var corners = array<u32, 6>(0u, 1u, 2u, 2u, 1u, 3u);
    let c = corners[i];
    let at_b = (c & 2u) != 0u;
    let end = select(a, b, at_b);
    let side = select(-1.0, 1.0, (c & 1u) == 0u);
    let xy = end.xy + select(-along, along, at_b) * 0.5 + vec2<f32>(-along.y, along.x) * (side * s.a.w * 0.5);
    var o: LineOut;
    o.clip = vec4<f32>(xy.x / g.size.x * 2.0 - 1.0, 1.0 - xy.y / g.size.y * 2.0, 0.5, 1.0);
    o.color = s.color.xyz;
    o.depth = end.z;
    return o;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    let behind = textureLoad(scene_depth, vec2<i32>(in.clip.xy), 0);
    var slack = g.size.z;
    if g.lens.x > 0.0 {
        slack = g.size.z * (in.depth - g.lens.z);
    }
    if behind > 0.0 && behind > in.depth + slack {
        discard;
    }
    return vec4<f32>(inked(in.color) / 255.0, 1.0);
}

struct WireIn {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) owner: u32,
}

struct WireOut {
    @builtin(position) clip: vec4<f32>,
    // The line's ends in the picture, as the processor's `wire_line` has them.
    @location(0) @interpolate(flat) p: vec2<f32>,
    @location(1) @interpolate(flat) q: vec2<f32>,
    @location(2) @interpolate(flat) color: vec3<f32>,
}

// The core's `NEAR`: how far in front of the eye a line must be, mm.
const NEAR: f32 = 10.0;

// A clipping range (Liang and Barsky's) less what lies past one side, as the processor's `within` and `clip` have it. Empty is
// a range that ends before it starts.
fn narrowed(t: vec2<f32>, p: f32, q: f32) -> vec2<f32> {
    if p == 0.0 {
        return select(t, vec2<f32>(1.0, 0.0), q < 0.0);
    }
    if p < 0.0 {
        return vec2<f32>(max(t.x, q / p), t.y);
    }
    return vec2<f32>(t.x, min(t.y, q / p));
}

// Two triangles a little wider and longer than the line, each pixel of which `fs_wire` asks of the line's steps: every pixel a
// step lands in has its centre within a pixel of the line. One with nothing to draw is a point.
fn wire_quad(w: WireIn, i: u32) -> WireOut {
    var o: WireOut;
    o.clip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var a = w.a;
    var b = w.b;
    if g.cut_lo.w > 0.5 {
        let d = b - a;
        var t = vec2<f32>(0.0, 1.0);
        for (var k = 0; k < 3; k += 1) {
            t = narrowed(t, -d[k], a[k] - g.cut_lo[k]);
            t = narrowed(t, d[k], g.cut_hi[k] - a[k]);
        }
        if t.x > t.y {
            return o;
        }
        let start = a;
        a = start + d * t.x;
        b = start + d * t.y;
    }
    if g.lens.x > 0.0 {
        let da = g.lens.y - dot(a - g.aim.xyz, g.back.xyz) - NEAR;
        let db = g.lens.y - dot(b - g.aim.xyz, g.back.xyz) - NEAR;
        if da < 0.0 && db < 0.0 {
            return o;
        }
        if da < 0.0 || db < 0.0 {
            let cut = a + (b - a) * (da / (da - db));
            if da >= 0.0 {
                b = cut;
            } else {
                a = cut;
            }
        }
    }
    let pa = to_pixel(a).xy;
    let d = to_pixel(b).xy - pa;
    var t = vec2<f32>(0.0, 1.0);
    t = narrowed(t, -d.x, pa.x);
    t = narrowed(t, d.x, g.size.x - pa.x);
    t = narrowed(t, -d.y, pa.y);
    t = narrowed(t, d.y, g.size.y - pa.y);
    if t.x > t.y {
        return o;
    }
    let p = pa + d * t.x;
    let q = pa + d * t.y;
    var along = vec2<f32>(1.0, 0.0);
    if length(q - p) > 0.0001 {
        along = normalize(q - p);
    }
    var corners = array<u32, 6>(0u, 1u, 2u, 2u, 1u, 3u);
    let c = corners[i];
    let at_q = (c & 2u) != 0u;
    let side = select(-1.0, 1.0, (c & 1u) == 0u);
    let xy = select(p, q, at_q) + select(-along, along, at_q) + vec2<f32>(-along.y, along.x) * side;
    o.clip = vec4<f32>(xy.x / g.size.x * 2.0 - 1.0, 1.0 - xy.y / g.size.y * 2.0, 0.5, 1.0);
    o.p = p;
    o.q = q;
    let owner = owners[w.owner - 1u];
    o.color = select(owner.edge.xyz, owner.tint.xyz, owner.tint.w > 0.5);
    return o;
}

@vertex
fn vs_wire(w: WireIn, @builtin(vertex_index) i: u32) -> WireOut {
    return wire_quad(w, i);
}

// Only what is tinted, which is drawn over the rest. A point for the others.
@vertex
fn vs_wire_tinted(w: WireIn, @builtin(vertex_index) i: u32) -> WireOut {
    if owners[w.owner - 1u].tint.w < 0.5 {
        var o: WireOut;
        o.clip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        return o;
    }
    return wire_quad(w, i);
}

// A pixel the line's steps land in, as the processor's `wire_pixels` takes them: a step no longer than a pixel, each point
// floored. Only the few steps along its longer way that can land in this pixel are asked.
@fragment
fn fs_wire(in: WireOut) -> @location(0) vec4<f32> {
    let at = floor(in.clip.xy);
    let d = in.q - in.p;
    let steps = max(ceil(length(d)), 1.0);
    let way = select(0, 1, abs(d.y) > abs(d.x));
    var first = 0.0;
    var last = steps;
    if abs(d[way]) > 0.000001 {
        let i = (at[way] - in.p[way]) / d[way] * steps;
        let j = (at[way] + 1.0 - in.p[way]) / d[way] * steps;
        first = max(floor(min(i, j)), 0.0);
        last = min(ceil(max(i, j)), steps);
    }
    var landed = false;
    for (var k = first; k <= last; k += 1.0) {
        if all(floor(in.p + d * (k / steps)) == at) {
            landed = true;
            break;
        }
    }
    if !landed {
        discard;
    }
    return vec4<f32>(inked(in.color) / 255.0, 1.0);
}

// How much nearer than a mark, in pixels' worth of depth, a surface must be to hide it: the core's `MARK_SLACK`.
const MARK_SLACK: f32 = 0.5;

// `c` laid over `under`, both premultiplied.
fn laid(c: vec4<f32>, under: vec4<f32>) -> vec4<f32> {
    return c + under * (1.0 - c.a);
}

// Mark `m` at the pixel whose middle is `xy`, premultiplied (nothing where it is not seen); `behind`, the opaque depth there.
fn mark_at(m: Mark, xy: vec2<f32>, behind: f32) -> vec4<f32> {
    let n = cross(m.across.xyz, m.up.xyz);
    let right = g.right.xyz;
    let up = g.up.xyz;
    let back = g.back.xyz;
    let off = vec2<f32>(xy.x - g.size.x * 0.5, g.size.y * 0.5 - xy.y);
    // The pixel's ray: from the eye in perspective, else straight in from the plane through the aim.
    var start = g.aim.xyz + right * (off.x / g.aim.w) + up * (off.y / g.aim.w);
    var ray = -back;
    if g.lens.x > 0.0 {
        start = g.aim.xyz + back * g.lens.y;
        ray = normalize(right * (off.x / g.lens.x) + up * (off.y / g.lens.x) - back);
    }
    let facing = dot(ray, n);
    let t = dot(m.origin.xyz - start, n) / select(facing, 1.0, abs(facing) < 1e-9);
    let p = start + ray * t;
    let d = p - m.origin.xyz;
    let u = dot(d, m.across.xyz);
    let v = dot(d, m.up.xyz);
    // How far the plane runs across a pixel here: half that either side of a line is that line's pixel. Taken before any
    // pixel leaves, as a derivative must be.
    let r = max(max(abs(dpdx(u)), abs(dpdy(u))), max(abs(dpdx(v)), abs(dpdy(v)))) * 0.5;
    let z = to_pixel(p).z;
    var slack = g.size.z / 1.5 * MARK_SLACK;
    if g.lens.x > 0.0 {
        slack = MARK_SLACK / g.lens.x * (z - g.lens.z);
    }
    let hidden = behind > 0.0 && behind > z + slack;
    let away = abs(facing) < 1e-9 || (g.lens.x > 0.0 && t <= 0.0);
    let outside = u < m.span.x || u > m.span.z || v < m.span.y || v > m.span.w;
    if m.origin.w < 0.5 || hidden || away || outside {
        return vec4<f32>(0.0);
    }
    let e = 2.0 * r * m.up.w;
    let pitch = m.across.w;
    var c = m.fill;
    if abs(u - m.span.x) <= e || abs(u - m.span.z) <= e || abs(v - m.span.y) <= e || abs(v - m.span.w) <= e {
        c = laid(m.edge, c);
    } else if pitch > 0.0 && (abs(u - round(u / pitch) * pitch) <= r || abs(v - round(v / pitch) * pitch) <= r) {
        c = laid(m.grid, c);
    }
    return c;
}

@fragment
fn fs_marks(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let behind = textureLoad(scene_depth, vec2<i32>(frag.xy), 0);
    let first = mark_at(g.marks[0], frag.xy, behind);
    let second = mark_at(g.marks[1], frag.xy, behind);
    return laid(second, first);
}
