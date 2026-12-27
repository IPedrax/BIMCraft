//! What a Model by Code script calls ([`super`]): `p`, the family's parameters; profiles (`rect`, `circle`, `polygon`, …);
//! solids (`box`, `cylinder`, `extrude`, `revolve`, `loft`, `sweep`, `mesh`, …) and what moves, turns, mirrors and joins
//! them (`+`, `-`, `&`); surfaces; and `material`. Each is a Rust function over [`super::shapes`], registered on a Rhai
//! engine made for one run and held to the limits [`super`] sets. An error a function finds names the line it was called
//! on.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use rhai::{Array, Dynamic, Engine, EvalAltResult, INT, ImmutableString, NativeCallContext, Position};

use super::shapes::{self, Affine, Op, Profile, Tris};
use super::{Body, MAX_MADE, MAX_PRINTED, MAX_PRINTED_LINE, MAX_SURFACES, Made, Value};
use crate::csg;
use crate::family::MAX_TRIANGLES;
use crate::geom::P2;
use crate::model::MAX_COORD;
use crate::view3d::P3;

type Res<T> = Result<T, Box<EvalAltResult>>;

/// What the script's functions share while it runs.
struct Run {
    values: BTreeMap<String, Value>,
    read: RefCell<BTreeSet<String>>,
    made: Cell<usize>,
    meter: RefCell<csg::Meter>,
    printed: RefCell<Vec<String>>,
}

/// `p`: the family's parameters, read by name.
#[derive(Clone)]
struct Params(Rc<Run>);

/// A closed solid: its triangles turned out, its material (none, the form's), the line that made it.
#[derive(Clone)]
struct Solid {
    tris: Arc<Tris>,
    material: Option<String>,
    line: usize,
}

/// A flat surface, seen from both sides: a cutout's.
#[derive(Clone)]
struct Surface {
    tris: Arc<Tris>,
    material: Option<String>,
    line: usize,
}

/// An error at the call `ctx` is of.
fn fail(ctx: &NativeCallContext, msg: impl Into<String>) -> Box<EvalAltResult> {
    EvalAltResult::ErrorRuntime(Dynamic::from(msg.into()), ctx.call_position()).into()
}

fn line_of(ctx: &NativeCallContext) -> usize {
    ctx.call_position().line().unwrap_or(0)
}

/// A number a script gave, `what` it is.
fn num(ctx: &NativeCallContext, d: &Dynamic, what: &str) -> Res<f64> {
    let x = match (d.as_float(), d.as_int()) {
        (Ok(x), _) => x,
        (_, Ok(i)) => i as f64,
        _ => return Err(fail(ctx, format!("{what} is a number, not {}", d.type_name()))),
    };
    if x.is_finite() && x.abs() <= MAX_COORD { Ok(x) } else { Err(fail(ctx, format!("{what} is {x}, not a usable number"))) }
}

/// A point [x, y] a script gave.
fn point2(ctx: &NativeCallContext, d: &Dynamic, what: &str) -> Res<P2> {
    let Some(a) = d.read_lock::<Array>().map(|a| a.clone()) else {
        return Err(fail(ctx, format!("{what} is a point [x, y], not {}", d.type_name())));
    };
    match a.as_slice() {
        [x, y] => Ok(P2(num(ctx, x, what)?, num(ctx, y, what)?)),
        _ => Err(fail(ctx, format!("{what} is a point [x, y] of two numbers; it has {}", a.len()))),
    }
}

/// A point [x, y, z] a script gave.
fn point3(ctx: &NativeCallContext, d: &Dynamic, what: &str) -> Res<P3> {
    let Some(a) = d.read_lock::<Array>().map(|a| a.clone()) else {
        return Err(fail(ctx, format!("{what} is a point [x, y, z], not {}", d.type_name())));
    };
    match a.as_slice() {
        [x, y, z] => Ok([num(ctx, x, what)?, num(ctx, y, what)?, num(ctx, z, what)?]),
        _ => Err(fail(ctx, format!("{what} is a point [x, y, z] of three numbers; it has {}", a.len()))),
    }
}

impl Run {
    /// A solid of `tris` made at `ctx`'s line, counted against what the script may make.
    fn solid(&self, ctx: &NativeCallContext, made: Result<Tris, String>, material: Option<String>) -> Res<Solid> {
        let tris = made.map_err(|e| fail(ctx, e))?;
        self.count(ctx, tris.len())?;
        Ok(Solid { tris: Arc::new(tris), material, line: line_of(ctx) })
    }

    fn count(&self, ctx: &NativeCallContext, n: usize) -> Res<()> {
        if n > MAX_TRIANGLES {
            return Err(fail(ctx, format!("it has {n} triangles; a shape may have {MAX_TRIANGLES}")));
        }
        let all = self.made.get().saturating_add(n);
        if all > MAX_MADE {
            return Err(fail(ctx, format!("the code has made more than {MAX_MADE} triangles in all: make fewer shapes, or simpler ones")));
        }
        self.made.set(all);
        Ok(())
    }
}

/// A material a script named: its words.
fn words(ctx: &NativeCallContext, d: &Dynamic) -> Res<String> {
    let s = d.clone().into_string().map_err(|t| fail(ctx, format!("a material is named by words, not {t}")))?;
    if s.trim().is_empty() {
        return Err(fail(ctx, "a material's name is empty"));
    }
    if s.chars().count() > crate::model::MAX_TEXT {
        return Err(fail(ctx, format!("a material's name is longer than {} characters", crate::model::MAX_TEXT)));
    }
    Ok(s)
}

/// The engine for one run of a script, its functions sharing `run`.
fn engine(run: &Rc<Run>) -> Engine {
    let mut engine = Engine::new();
    engine
        .set_max_operations(super::MAX_OPERATIONS)
        .set_max_call_levels(super::MAX_CALL_LEVELS)
        .set_max_expr_depths(super::MAX_EXPR_DEPTH, super::MAX_FN_EXPR_DEPTH)
        .set_max_string_size(super::MAX_STRING)
        .set_max_array_size(super::MAX_ARRAY)
        .set_max_map_size(super::MAX_MAP)
        .set_max_functions(1000)
        .set_max_variables(10_000);
    engine.disable_symbol("eval");
    let started = Instant::now();
    engine.on_progress(move |ops| {
        (ops % 4096 == 0 && started.elapsed().as_secs() >= super::MAX_SECONDS)
            .then(|| Dynamic::from(format!("it ran longer than {} seconds", super::MAX_SECONDS)))
    });
    let printed = run.clone();
    engine.on_print(move |s| {
        let mut out = printed.printed.borrow_mut();
        if out.len() < MAX_PRINTED {
            out.push(s.chars().take(MAX_PRINTED_LINE).collect());
        }
    });
    let debugged = run.clone();
    engine.on_debug(move |s, _, _| {
        let mut out = debugged.printed.borrow_mut();
        if out.len() < MAX_PRINTED {
            out.push(s.chars().take(MAX_PRINTED_LINE).collect());
        }
    });
    // `p` is the parameters wherever the script reads it, in its functions too, and nothing else may be called so.
    let params = Params(run.clone());
    #[allow(deprecated)]
    engine.on_var(move |name, _, _| Ok((name == "p").then(|| Dynamic::from(params.clone()))));
    #[allow(deprecated)]
    engine.on_def_var(|_, info, _| Ok(info.name != "p"));
    parameters(&mut engine);
    profiles(&mut engine);
    solids(&mut engine, run);
    surfaces(&mut engine, run);
    numbers(&mut engine);
    engine
}

fn parameters(engine: &mut Engine) {
    engine.register_type_with_name::<Params>("Parameters");
    engine.register_indexer_get(|ctx: NativeCallContext, p: &mut Params, name: ImmutableString| -> Res<Dynamic> {
        let run = &p.0;
        let Some(key) = super::meant(&name, run.values.keys().map(String::as_str)) else {
            let mut known: Vec<&str> = run.values.keys().map(String::as_str).take(40).collect();
            if run.values.len() > known.len() {
                known.push("…");
            }
            let has = if known.is_empty() { "it has none".to_string() } else { format!("it has {}", known.join(", ")) };
            return Err(fail(&ctx, format!("`{name}` isn't one of the family's parameters: {has}")));
        };
        run.read.borrow_mut().insert(key.to_string());
        Ok(match run.values.get(key) {
            Some(Value::Number(x)) => Dynamic::from_float(*x),
            Some(Value::Integer(i)) => Dynamic::from_int(*i as INT),
            Some(Value::YesNo(b)) => Dynamic::from_bool(*b),
            Some(Value::Text(t)) => Dynamic::from(t.clone()),
            None => Dynamic::UNIT,
        })
    });
}

fn profiles(engine: &mut Engine) {
    engine.register_type_with_name::<Profile>("Profile");
    let made = |ctx: &NativeCallContext, p: Result<Profile, String>| p.map_err(|e| fail(ctx, e));
    engine.register_fn("rect", move |ctx: NativeCallContext, w: Dynamic, h: Dynamic| -> Res<Profile> {
        made(&ctx, shapes::rect(0.0, 0.0, num(&ctx, &w, "a width")?, num(&ctx, &h, "a height")?))
    });
    engine.register_fn("rect", move |ctx: NativeCallContext, x0: Dynamic, y0: Dynamic, x1: Dynamic, y1: Dynamic| -> Res<Profile> {
        let (x0, y0) = (num(&ctx, &x0, "a corner")?, num(&ctx, &y0, "a corner")?);
        made(&ctx, shapes::rect(x0, y0, num(&ctx, &x1, "a corner")?, num(&ctx, &y1, "a corner")?))
    });
    engine.register_fn("circle", move |ctx: NativeCallContext, r: Dynamic| -> Res<Profile> {
        made(&ctx, shapes::circle(0.0, 0.0, num(&ctx, &r, "a radius")?))
    });
    engine.register_fn("circle", move |ctx: NativeCallContext, x: Dynamic, y: Dynamic, r: Dynamic| -> Res<Profile> {
        let (x, y) = (num(&ctx, &x, "a centre")?, num(&ctx, &y, "a centre")?);
        made(&ctx, shapes::circle(x, y, num(&ctx, &r, "a radius")?))
    });
    engine.register_fn("rounded_rect", move |ctx: NativeCallContext, w: Dynamic, h: Dynamic, r: Dynamic| -> Res<Profile> {
        let (w, h) = (num(&ctx, &w, "a width")?, num(&ctx, &h, "a height")?);
        made(&ctx, shapes::rounded_rect(w, h, num(&ctx, &r, "a radius")?))
    });
    engine.register_fn("polygon", move |ctx: NativeCallContext, points: Array| -> Res<Profile> {
        if points.len() > crate::family::forms::MAX_RING {
            return Err(fail(&ctx, format!("it has {} points; an outline may have {}", points.len(), crate::family::forms::MAX_RING)));
        }
        let pts = points.iter().map(|d| point2(&ctx, d, "a polygon's point")).collect::<Res<Vec<P2>>>()?;
        made(&ctx, Profile::ring(pts))
    });
    engine.register_fn("arc", |ctx: NativeCallContext, cx: Dynamic, cy: Dynamic, r: Dynamic, from: Dynamic, to: Dynamic| -> Res<Array> {
        let (cx, cy, r) = (num(&ctx, &cx, "a centre")?, num(&ctx, &cy, "a centre")?, num(&ctx, &r, "a radius")?);
        let pts = shapes::arc(cx, cy, r, num(&ctx, &from, "an angle")?, num(&ctx, &to, "an angle")?).map_err(|e| fail(&ctx, e))?;
        Ok(pts.into_iter().map(|p| Dynamic::from_array(vec![Dynamic::from_float(p.0), Dynamic::from_float(p.1)])).collect())
    });
    engine.register_fn("hole", move |ctx: NativeCallContext, a: Profile, b: Profile| -> Res<Profile> { made(&ctx, a.hole(&b)) });
    engine.register_fn("move", |ctx: NativeCallContext, a: Profile, x: Dynamic, y: Dynamic| -> Res<Profile> {
        let (x, y) = (num(&ctx, &x, "a distance")?, num(&ctx, &y, "a distance")?);
        checked(&ctx, a.mapped(false, |p| P2(p.0 + x, p.1 + y)))
    });
    engine.register_fn("rotate", |ctx: NativeCallContext, a: Profile, deg: Dynamic| -> Res<Profile> {
        let (s, c) = shapes::sin_cos(num(&ctx, &deg, "an angle")?);
        checked(&ctx, a.mapped(false, |p| P2(p.0 * c - p.1 * s, p.0 * s + p.1 * c)))
    });
    engine.register_fn("scale", |ctx: NativeCallContext, a: Profile, f: Dynamic| -> Res<Profile> {
        let f = num(&ctx, &f, "a scale")?;
        scaled2(&ctx, &a, f, f)
    });
    engine.register_fn("scale", |ctx: NativeCallContext, a: Profile, x: Dynamic, y: Dynamic| -> Res<Profile> {
        let (x, y) = (num(&ctx, &x, "a scale")?, num(&ctx, &y, "a scale")?);
        scaled2(&ctx, &a, x, y)
    });
    engine.register_fn("mirror_x", |ctx: NativeCallContext, a: Profile| -> Res<Profile> { scaled2(&ctx, &a, -1.0, 1.0) });
    engine.register_fn("mirror_y", |ctx: NativeCallContext, a: Profile| -> Res<Profile> { scaled2(&ctx, &a, 1.0, -1.0) });
}

fn checked(ctx: &NativeCallContext, p: Profile) -> Res<Profile> {
    if p.usable() { Ok(p) } else { Err(fail(ctx, "it would reach past where a model may go")) }
}

fn scaled2(ctx: &NativeCallContext, a: &Profile, x: f64, y: f64) -> Res<Profile> {
    if x.abs() < 1e-9 || y.abs() < 1e-9 {
        return Err(fail(ctx, "a scale of 0 flattens it: scale by more, or less, than 0"));
    }
    checked(ctx, a.mapped(x * y < 0.0, |p| P2(p.0 * x, p.1 * y)))
}

fn solids(engine: &mut Engine, run: &Rc<Run>) {
    engine.register_type_with_name::<Solid>("Solid");
    let r = run.clone();
    engine.register_fn("box", move |ctx: NativeCallContext, x: Dynamic, y: Dynamic, z: Dynamic| -> Res<Solid> {
        let (x, y, z) = (num(&ctx, &x, "a size")?, num(&ctx, &y, "a size")?, num(&ctx, &z, "a size")?);
        r.solid(&ctx, shapes::cuboid(x, y, z), None)
    });
    let r = run.clone();
    engine.register_fn("cylinder", move |ctx: NativeCallContext, rad: Dynamic, h: Dynamic| -> Res<Solid> {
        let rad = num(&ctx, &rad, "a radius")?;
        r.solid(&ctx, shapes::frustum(rad, rad, num(&ctx, &h, "a height")?), None)
    });
    let r = run.clone();
    engine.register_fn("cone", move |ctx: NativeCallContext, r1: Dynamic, r2: Dynamic, h: Dynamic| -> Res<Solid> {
        let (r1, r2) = (num(&ctx, &r1, "a radius")?, num(&ctx, &r2, "a radius")?);
        r.solid(&ctx, shapes::frustum(r1, r2, num(&ctx, &h, "a height")?), None)
    });
    let r = run.clone();
    engine.register_fn("sphere", move |ctx: NativeCallContext, rad: Dynamic| -> Res<Solid> {
        r.solid(&ctx, shapes::sphere(num(&ctx, &rad, "a radius")?), None)
    });
    let r = run.clone();
    engine.register_fn("extrude", move |ctx: NativeCallContext, a: Profile, h: Dynamic| -> Res<Solid> {
        r.solid(&ctx, shapes::extrude(&a, 0.0, num(&ctx, &h, "a height")?), None)
    });
    let r = run.clone();
    engine.register_fn("extrude", move |ctx: NativeCallContext, a: Profile, from: Dynamic, to: Dynamic| -> Res<Solid> {
        let from = num(&ctx, &from, "a height")?;
        r.solid(&ctx, shapes::extrude(&a, from, num(&ctx, &to, "a height")?), None)
    });
    let r = run.clone();
    engine.register_fn("revolve", move |ctx: NativeCallContext, a: Profile| -> Res<Solid> {
        r.solid(&ctx, shapes::revolve(&a, 360.0), None)
    });
    let r = run.clone();
    engine.register_fn("revolve", move |ctx: NativeCallContext, a: Profile, deg: Dynamic| -> Res<Solid> {
        r.solid(&ctx, shapes::revolve(&a, num(&ctx, &deg, "an angle")?), None)
    });
    let r = run.clone();
    engine.register_fn("loft", move |ctx: NativeCallContext, a: Profile, b: Profile, h: Dynamic| -> Res<Solid> {
        r.solid(&ctx, shapes::loft(&a, &b, num(&ctx, &h, "a height")?), None)
    });
    let r = run.clone();
    engine.register_fn("sweep", move |ctx: NativeCallContext, a: Profile, path: Array| -> Res<Solid> {
        if path.len() > crate::family::forms::MAX_RING {
            return Err(fail(&ctx, format!("its path has {} points; it may have {}", path.len(), crate::family::forms::MAX_RING)));
        }
        let pts = path.iter().map(|d| point3(&ctx, d, "a path's point")).collect::<Res<Vec<P3>>>()?;
        r.solid(&ctx, shapes::sweep(&a, &pts), None)
    });
    let r = run.clone();
    engine.register_fn("mesh", move |ctx: NativeCallContext, points: Array, faces: Array| -> Res<Solid> {
        if points.len() > MAX_TRIANGLES || faces.len() > MAX_TRIANGLES {
            return Err(fail(&ctx, format!("a mesh may have {MAX_TRIANGLES} points and faces")));
        }
        let pts = points.iter().map(|d| point3(&ctx, d, "a mesh's point")).collect::<Res<Vec<P3>>>()?;
        let mut fs = Vec::with_capacity(faces.len());
        for f in &faces {
            let Some(corners) = f.read_lock::<Array>().map(|a| a.clone()) else {
                return Err(fail(&ctx, format!("a face is a list of point numbers [0, 1, 2], not {}", f.type_name())));
            };
            let face = corners
                .iter()
                .map(|c| c.as_int().ok().and_then(|i| usize::try_from(i).ok()))
                .collect::<Option<Vec<usize>>>()
                .ok_or_else(|| fail(&ctx, "a face's corners are the points' numbers, counted from 0"))?;
            fs.push(face);
        }
        r.solid(&ctx, shapes::mesh(&pts, &fs), None)
    });
    for (op, which) in [("+", Op::Join), ("-", Op::Subtract), ("&", Op::Intersect)] {
        let r = run.clone();
        engine.register_fn(op, move |ctx: NativeCallContext, a: Solid, b: Solid| -> Res<Solid> {
            let made = shapes::boolean(which, &a.tris, &b.tris, &mut r.meter.borrow_mut());
            r.solid(&ctx, made, a.material.clone())
        });
    }
    let r = run.clone();
    engine.register_fn("join", move |ctx: NativeCallContext, all: Array| -> Res<Solid> {
        let mut parts = all.into_iter().map(|d| d.try_cast::<Solid>());
        let first = parts.next().flatten().ok_or_else(|| fail(&ctx, "join takes a list of solids, the first one a solid"))?;
        let mut tris = (*first.tris).clone();
        for p in parts {
            let p = p.ok_or_else(|| fail(&ctx, "join takes a list of solids, and every one of them a solid"))?;
            tris = shapes::boolean(Op::Join, &tris, &p.tris, &mut r.meter.borrow_mut()).map_err(|e| fail(&ctx, e))?;
            r.count(&ctx, tris.len())?;
        }
        Ok(Solid { tris: Arc::new(tris), material: first.material, line: line_of(&ctx) })
    });
    engine.register_get("volume", |s: &mut Solid| shapes::volume(&s.tris));
    engine.register_get("triangles", |s: &mut Solid| s.tris.len() as INT);
    transforms::<Solid>(engine, run);
}

fn surfaces(engine: &mut Engine, run: &Rc<Run>) {
    engine.register_type_with_name::<Surface>("Surface");
    let r = run.clone();
    engine.register_fn("surface", move |ctx: NativeCallContext, a: Profile| -> Res<Surface> {
        let tris = shapes::surface(&a).map_err(|e| fail(&ctx, e))?;
        r.count(&ctx, tris.len())?;
        Ok(Surface { tris: Arc::new(tris), material: None, line: line_of(&ctx) })
    });
    engine.register_get("triangles", |s: &mut Surface| s.tris.len() as INT);
    transforms::<Surface>(engine, run);
}

/// A shape the transforms change: its triangles, its material, a copy with others.
trait Shape: Clone + 'static {
    fn tris(&self) -> &Tris;
    fn with(&self, tris: Tris, material: Option<String>) -> Self;
    fn material(&self) -> Option<String>;
}

impl Shape for Solid {
    fn tris(&self) -> &Tris {
        &self.tris
    }
    fn with(&self, tris: Tris, material: Option<String>) -> Self {
        Solid { tris: Arc::new(tris), material, line: self.line }
    }
    fn material(&self) -> Option<String> {
        self.material.clone()
    }
}

impl Shape for Surface {
    fn tris(&self) -> &Tris {
        &self.tris
    }
    fn with(&self, tris: Tris, material: Option<String>) -> Self {
        Surface { tris: Arc::new(tris), material, line: self.line }
    }
    fn material(&self) -> Option<String> {
        self.material.clone()
    }
}

fn transforms<S: Shape>(engine: &mut Engine, run: &Rc<Run>) {
    let apply = |run: Rc<Run>| {
        move |ctx: &NativeCallContext, s: &S, a: Affine| -> Res<S> {
            let tris = a.apply(s.tris()).map_err(|e| fail(ctx, e))?;
            run.count(ctx, tris.len())?;
            Ok(s.with(tris, s.material()))
        }
    };
    let f = apply(run.clone());
    engine.register_fn("move", move |ctx: NativeCallContext, s: S, x: Dynamic, y: Dynamic, z: Dynamic| -> Res<S> {
        let (x, y, z) = (num(&ctx, &x, "a distance")?, num(&ctx, &y, "a distance")?, num(&ctx, &z, "a distance")?);
        f(&ctx, &s, Affine::moved(x, y, z))
    });
    for (name, k) in [("rotate_x", 0), ("rotate_y", 1), ("rotate_z", 2)] {
        let f = apply(run.clone());
        engine.register_fn(name, move |ctx: NativeCallContext, s: S, deg: Dynamic| -> Res<S> {
            f(&ctx, &s, Affine::turned(k, num(&ctx, &deg, "an angle")?))
        });
    }
    let f = apply(run.clone());
    engine.register_fn("scale", move |ctx: NativeCallContext, s: S, k: Dynamic| -> Res<S> {
        let k = num(&ctx, &k, "a scale")?;
        if k.abs() < 1e-9 {
            return Err(fail(&ctx, "a scale of 0 flattens it: scale by more, or less, than 0"));
        }
        f(&ctx, &s, Affine::scaled(k, k, k))
    });
    let f = apply(run.clone());
    engine.register_fn("scale", move |ctx: NativeCallContext, s: S, x: Dynamic, y: Dynamic, z: Dynamic| -> Res<S> {
        let (x, y, z) = (num(&ctx, &x, "a scale")?, num(&ctx, &y, "a scale")?, num(&ctx, &z, "a scale")?);
        if x.abs() < 1e-9 || y.abs() < 1e-9 || z.abs() < 1e-9 {
            return Err(fail(&ctx, "a scale of 0 flattens it: scale by more, or less, than 0"));
        }
        f(&ctx, &s, Affine::scaled(x, y, z))
    });
    for (name, k) in [("mirror_x", 0), ("mirror_y", 1), ("mirror_z", 2)] {
        let f = apply(run.clone());
        engine.register_fn(name, move |ctx: NativeCallContext, s: S| -> Res<S> {
            let mut m = [1.0; 3];
            m[k] = -1.0;
            f(&ctx, &s, Affine::scaled(m[0], m[1], m[2]))
        });
    }
    engine.register_fn("material", |ctx: NativeCallContext, s: S, m: Dynamic| -> Res<S> {
        let m = words(&ctx, &m)?;
        Ok(s.with(s.tris().clone(), Some(m)))
    });
}

/// Trigonometry in degrees, as the rest of the code's angles are; Rhai's own `sin` and the rest take radians.
fn numbers(engine: &mut Engine) {
    for (name, f) in [("sind", f64::sin as fn(f64) -> f64), ("cosd", f64::cos), ("tand", f64::tan)] {
        engine.register_fn(name, move |ctx: NativeCallContext, d: Dynamic| -> Res<f64> {
            let x = num(&ctx, &d, "an angle")?;
            let (s, c) = shapes::sin_cos(x);
            Ok(match name {
                "sind" => s,
                "cosd" => c,
                _ => f(x.to_radians()),
            })
        });
    }
}

/// An error as the script's author reads it: the line and column it stopped at, and why.
fn said(mut e: EvalAltResult) -> String {
    // Inside a function of the script's own, where it went wrong in there.
    let mut called = Vec::new();
    loop {
        match e {
            EvalAltResult::ErrorInFunctionCall(name, _, inner, pos) => {
                called.push((name, pos));
                e = *inner;
            }
            other => {
                e = other;
                break;
            }
        }
    }
    let pos = e.take_position();
    let why = match &e {
        EvalAltResult::ErrorRuntime(d, _) => d.to_string(),
        EvalAltResult::ErrorTerminated(d, _) => d.to_string(),
        other => other.to_string(),
    };
    let mut out = at(pos, why);
    for (name, pos) in called.iter().rev() {
        if let Some(l) = pos.line() {
            out.push_str(&format!(" (in `{name}`, called on line {l})"));
        }
    }
    out
}

fn at(pos: Position, why: String) -> String {
    match (pos.line(), pos.position()) {
        (Some(l), Some(c)) => format!("line {l}, column {c}: {why}"),
        (Some(l), None) => format!("line {l}: {why}"),
        _ => why,
    }
}

/// One shape of what the script ended with.
enum Out {
    Solid(Solid),
    Surface(Surface),
}

/// What the script ended with, as shapes: a shape, or a list of them (lists inside it taken apart).
fn shapes_of(d: Dynamic, depth: usize, out: &mut Vec<Out>) -> Result<(), String> {
    if d.is::<Solid>() {
        out.extend(d.try_cast::<Solid>().map(Out::Solid));
    } else if d.is::<Surface>() {
        out.extend(d.try_cast::<Surface>().map(Out::Surface));
    } else if d.is_array() {
        if depth > 8 {
            return Err("what it ends with nests lists more than 8 deep".into());
        }
        for x in d.into_array().unwrap_or_default() {
            shapes_of(x, depth + 1, out)?;
        }
    } else if d.is_unit() {
        return Err("its last line gives no shape: end the code with what the form is, a solid or a surface or a list of \
                    them (a line ending in `;` gives nothing)"
            .into());
    } else {
        return Err(format!(
            "its last line gives {}, not a shape: end the code with what the form is, a solid or a surface or a list of them",
            d.type_name()
        ));
    }
    Ok(())
}

/// `code` run over `values` on this thread: what it made, or why it made nothing.
pub(super) fn evaluate(code: &str, values: BTreeMap<String, Value>) -> Result<Made, String> {
    let run = Rc::new(Run {
        values,
        read: RefCell::default(),
        made: Cell::new(0),
        meter: RefCell::new(csg::Meter::default()),
        printed: RefCell::default(),
    });
    let engine = engine(&run);
    let ast = engine.compile(code).map_err(|e| at(e.1, e.0.to_string()))?;
    let result: Dynamic = engine.eval_ast(&ast).map_err(|e| said(*e))?;
    let mut out = Vec::new();
    shapes_of(result, 0, &mut out)?;
    let (mut bodies, mut solids, mut surfaces) = (Vec::new(), Vec::new(), Vec::new());
    for o in out {
        let (tris, material, line, is_surface) = match o {
            Out::Solid(s) => (s.tris, s.material, s.line, false),
            Out::Surface(s) => (s.tris, s.material, s.line, true),
        };
        if is_surface { &mut surfaces } else { &mut solids }.push(line);
        bodies.push(Body { tris: Arc::unwrap_or_clone(tris), material, line });
    }
    if bodies.is_empty() {
        return Err("it makes no shape: its last line is an empty list".into());
    }
    let lines = |v: &[usize]| v.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
    if !solids.is_empty() && !surfaces.is_empty() {
        return Err(format!(
            "a form is solids, or one or two surfaces, never both: this one has solids (made on lines {}) and surfaces (lines {})",
            lines(&solids),
            lines(&surfaces)
        ));
    }
    if surfaces.len() > MAX_SURFACES {
        return Err(format!(
            "a form of surfaces has one or two (a cutout, or two crossed); this one has {} (made on lines {})",
            surfaces.len(),
            lines(&surfaces)
        ));
    }
    let total: usize = bodies.iter().map(|b| b.tris.len()).sum();
    if total > MAX_TRIANGLES {
        return Err(format!("its shapes have {total} triangles together; a form may have {MAX_TRIANGLES}"));
    }
    let printed = run.printed.take();
    let read = run.read.take();
    Ok(Made { bodies, surfaces: !surfaces.is_empty(), printed, read })
}
