//! A component's forms written exactly from their recipe ([`crate::family::exact`]), in IFC4 and IFC4.3: an extrusion as an
//! `IfcExtrudedAreaSolid`, a revolve as an `IfcRevolvedAreaSolid`, over a profile whose arcs are trimmed circles
//! (`IfcCompositeCurve` of `IfcPolyline` and `IfcTrimmedCurve` segments), its holes inner curves
//! (`IfcArbitraryProfileDefWithVoids`); a cut that isn't a hole through it an `IfcBooleanResult` difference. A sweep is one
//! of the two for each line and arc of its path, its corners cut by a half space (`IfcBooleanClippingResult`). A component
//! where some forms have no exact solid is a `SolidModel` of the solids beside the others' triangles as faceted B-reps, and
//! is all triangles, as before, where one of those isn't one closed shell or they are many ([`worth_breps`]); so is every
//! component in IFC2x3. A nested family's solids stand where its instance does, in its host's body or, shared, in an element of its own. A mirrored
//! copy's solids are on a reflected place ([`crate::family::exact::Swept::placed`]). Doors and windows of a family, and
//! their openings where the family's voids make them, are written so too ([`Step::solid_bodies`], [`Step::exact_solids`]).

use super::{Step, corners, ratio, real, refs};
use crate::family::Piece;
use crate::family::exact::{Exact, Loop, Motion, Place, Profile, Swept};
use crate::geom::P2;
use crate::project_geometry::occupied;
use crate::view3d::{P3, cross};
use std::cell::Cell;
use std::collections::HashMap;

thread_local! {
    static FACETED: Cell<bool> = const { Cell::new(false) };
}

/// `f`, its IFC4 exports writing every component as triangles, as IFC2x3 does: what the exact solids are measured
/// against. The setting before is back after it, however `f` ends.
#[cfg(test)]
pub(crate) fn faceted<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            FACETED.with(|c| c.set(self.0));
        }
    }
    let _back = Back(FACETED.with(|c| c.replace(true)));
    f()
}

/// Whether exports on this thread write exact solids where they can.
pub(super) fn wanted() -> bool {
    !FACETED.with(Cell::get)
}

/// The representation type of a body of `pieces`' exact solids: `SweptSolid` where none has a cut, `Clipping` where all have
/// and planes alone (a mitred sweep), `CSG` where all have any, else `SolidModel`, each difference then held by an
/// `IfcCsgSolid`, as that type takes solid models only.
pub(super) fn kind(pieces: &[&[Exact]]) -> &'static str {
    let all = || pieces.iter().flat_map(|p| p.iter());
    if !all().any(difference) {
        "SweptSolid"
    } else if all().all(|e| e.minus.is_empty() && !e.body.clips.is_empty()) {
        "Clipping"
    } else if all().all(difference) {
        "CSG"
    } else {
        "SolidModel"
    }
}

/// Whether `e` is written as a boolean difference: it has a cut, by a solid or a plane.
fn difference(e: &Exact) -> bool {
    !e.minus.is_empty() || !e.body.clips.is_empty()
}

impl Step {
    /// A piece's exact solids written, as items of a body of representation type `kind` ([`kind`]).
    pub(super) fn exact_piece(&mut self, solids: &[Exact], kind: &str) -> Vec<u64> {
        solids
            .iter()
            .map(|e| {
                let item = self.exact(e);
                if kind == "SolidModel" && difference(e) { self.add(format!("IFCCSGSOLID(#{item})")) } else { item }
            })
            .collect()
    }

    /// The items of a body of `pieces` written exactly, each piece's `solids` its exact solids where it has them: each styled
    /// in its piece's material's colour, as a component's are. Also the materials they are made of, in the order first met,
    /// and the representation type of the body. Where every piece has its solids, they are the body ([`kind`]). Where some
    /// have none, and each of those is one closed shell, the body is a `SolidModel`: the solids beside each other piece's
    /// triangles as a faceted B-rep, IFC4 taking no face set in a body of solids. None where no piece has a solid, or one
    /// that has none isn't such a shell, or those have too many triangles for B-reps ([`worth_breps`]), or this export writes
    /// triangles: nothing is written, and the body is its triangles, as before.
    pub(super) fn solid_bodies(
        &mut self,
        m: &crate::model::Model,
        pieces: &[&Piece],
        solids: &[Option<&[Exact]>],
    ) -> Option<(Vec<u64>, Vec<u64>, &'static str)> {
        if !self.exact || pieces.is_empty() || pieces.len() != solids.len() || solids.iter().all(Option::is_none) {
            return None;
        }
        let triangles =
            |exact: bool| pieces.iter().zip(solids).filter(|(_, s)| s.is_some() == exact).map(|(p, _)| p.tris.len()).sum::<usize>();
        if !worth_breps(triangles(false), triangles(true)) {
            return None;
        }
        // Each piece with no solid as a B-rep's shell, all worked out before anything is written.
        let bodies: Vec<Body> = pieces
            .iter()
            .zip(solids)
            .map(|(piece, solids)| solids.map(Body::Solids).or_else(|| shell(&piece.tris).map(Body::Shell)))
            .collect::<Option<_>>()?;
        let kind = solids.iter().copied().collect::<Option<Vec<&[Exact]>>>().map_or("SolidModel", |all| kind(&all));
        let (mut items, mut made_of) = (Vec::new(), Vec::new());
        for (piece, body) in pieces.iter().zip(bodies) {
            let sets = match body {
                Body::Solids(solids) => self.exact_piece(solids, kind),
                Body::Shell((points, faces)) => vec![self.triangle_shell(&points, &faces)],
            };
            if !piece.material.trim().is_empty() {
                let (material, style) = self.material_style(m, piece.material.trim());
                if let Some(style) = style {
                    for set in &sets {
                        self.add(format!("IFCSTYLEDITEM(#{set},(#{style}),$)"));
                    }
                }
                if !made_of.contains(&material) {
                    made_of.push(material);
                }
            }
            items.extend(sets);
        }
        Some((items, made_of, kind))
    }

    /// `solids`, each a profile swept or turned with no clip, as items of a `SweptSolid` body: a door's or a window's opening.
    pub(super) fn exact_solids(&mut self, solids: &[Swept]) -> Vec<u64> {
        solids.iter().map(|s| self.swept(s)).collect()
    }

    /// `e`: its body, less each cut in order.
    fn exact(&mut self, e: &Exact) -> u64 {
        let mut item = self.swept(&e.body);
        for tool in &e.minus {
            let second = self.swept(tool);
            item = self.add(format!("IFCBOOLEANRESULT(.DIFFERENCE.,#{item},#{second})"));
        }
        item
    }

    /// A profile swept or turned, less the half space past each of its clips, its plane's normal into what is taken.
    fn swept(&mut self, s: &Swept) -> u64 {
        let mut item = self.area_solid(s);
        for c in &s.clips {
            // Square to the plane's normal: the plane holds the profile's y, the way the sweep's host faces.
            let at = self.axes_at(c.at, c.out, s.place.y);
            let plane = self.add(format!("IFCPLANE(#{at})"));
            let half = self.add(format!("IFCHALFSPACESOLID(#{plane},.F.)"));
            item = self.add(format!("IFCBOOLEANCLIPPINGRESULT(.DIFFERENCE.,#{item},#{half})"));
        }
        item
    }

    /// A profile swept or turned, its clips left.
    fn area_solid(&mut self, s: &Swept) -> u64 {
        let profile = self.exact_profile(&s.profile);
        let at = self.exact_place(&s.place);
        match s.motion {
            Motion::Extrude { along, depth } => {
                let n = normal(&s.place);
                let up = if crate::view3d::dot(along, n) < 0.0 { "-1." } else { "1." };
                let d = self.add(format!("IFCDIRECTION((0.,0.,{up}))"));
                self.add(format!("IFCEXTRUDEDAREASOLID(#{profile},#{at},#{d},{})", real(depth)))
            }
            Motion::Revolve { point, dir, angle } => {
                let o = self.add(format!("IFCCARTESIANPOINT(({},{},0.))", real(point.0), real(point.1)));
                let d = self.add(format!("IFCDIRECTION(({},{},0.))", ratio(dir.0), ratio(dir.1)));
                let axis = self.add(format!("IFCAXIS1PLACEMENT(#{o},#{d})"));
                self.add(format!("IFCREVOLVEDAREASOLID(#{profile},#{at},#{axis},{})", ratio(angle)))
            }
        }
    }

    /// Axes on `place`: its x, and its normal x × y, so its y is the place's whichever way the place turns.
    fn exact_place(&mut self, place: &Place) -> u64 {
        self.axes_at(place.origin, normal(place), place.x)
    }

    /// Axes at `o`, their z and x given, square to each other.
    fn axes_at(&mut self, o: P3, z: P3, x: P3) -> u64 {
        let o = self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(o[0]), real(o[1]), real(o[2])));
        let dir = |w: &mut Step, d: P3| w.add(format!("IFCDIRECTION(({},{},{}))", ratio(d[0]), ratio(d[1]), ratio(d[2])));
        let (z, x) = (dir(self, z), dir(self, x));
        self.add(format!("IFCAXIS2PLACEMENT3D(#{o},#{z},#{x})"))
    }

    /// A profile: its outline, less its holes.
    fn exact_profile(&mut self, p: &Profile) -> u64 {
        let outer = self.exact_loop(&p.outer);
        if p.holes.is_empty() {
            return self.add(format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{outer})"));
        }
        let inner: Vec<u64> = p.holes.iter().map(|h| self.exact_loop(h)).collect();
        self.add(format!("IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#{outer},({}))", refs(&inner)))
    }

    /// A closed loop: a polyline where it is all straight; else a composite curve of its straight runs, each a polyline,
    /// and its arcs, each a circle trimmed by its parameters (radians) and the way it turns.
    fn exact_loop(&mut self, l: &Loop) -> u64 {
        let n = l.len();
        let end = |i: usize| l[(i + 1) % n].start;
        if l.iter().all(|e| e.mid.is_none()) {
            let ring: Vec<P2> = l.iter().map(|e| e.start).collect();
            return self.polyline(&ring);
        }
        // Start at an arc, so no straight run wraps past the loop's first point.
        let first = l.iter().position(|e| e.mid.is_some()).unwrap_or(0);
        let mut segments = Vec::new();
        let mut straight: Vec<P2> = Vec::new();
        let flush = |w: &mut Step, straight: &mut Vec<P2>, segments: &mut Vec<u64>| {
            if straight.len() >= 2 {
                let pts: Vec<u64> = straight.iter().map(|p| w.point(*p)).collect();
                let line = w.add(format!("IFCPOLYLINE(({}))", refs(&pts)));
                segments.push(w.add(format!("IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#{line})")));
            }
            straight.clear();
        };
        for k in 0..n {
            let i = (first + k) % n;
            let e = &l[i];
            match e.arc(end(i)) {
                None => {
                    if straight.is_empty() {
                        straight.push(e.start);
                    }
                    straight.push(end(i));
                }
                Some((c, r, a0, sweep)) => {
                    flush(self, &mut straight, &mut segments);
                    let centre = self.point(c);
                    let at = self.add(format!("IFCAXIS2PLACEMENT2D(#{centre},$)"));
                    let circle = self.add(format!("IFCCIRCLE(#{at},{})", real(r)));
                    let (t0, t1) = (a0.rem_euclid(std::f64::consts::TAU), (a0 + sweep).rem_euclid(std::f64::consts::TAU));
                    let sense = if sweep > 0.0 { ".T." } else { ".F." };
                    let trimmed = self.add(format!(
                        "IFCTRIMMEDCURVE(#{circle},(IFCPARAMETERVALUE({})),(IFCPARAMETERVALUE({})),{sense},.PARAMETER.)",
                        ratio(t0),
                        ratio(t1)
                    ));
                    segments.push(self.add(format!("IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#{trimmed})")));
                }
            }
        }
        flush(self, &mut straight, &mut segments);
        self.add(format!("IFCCOMPOSITECURVE(({}),.F.)", refs(&segments)))
    }
}

/// How many triangles a body may write as B-reps whatever its solids save: a small blend or two.
const FREE_BREP_TRIANGLES: usize = 128;

/// How many times a face set's bytes a B-rep takes for the same triangles: a loop, a bound and a face for each, about 140
/// bytes for 28.
const BREP_COST: usize = 5;

/// Whether a body is written as solids beside B-reps of `shelled` triangles, its solids standing in for `exact` triangles
/// more: where what the B-reps take over face sets is no more than the face sets the solids do away with, past a small
/// allowance. A dense mesh or a long sweep on a plain box is not: its element's file would grow several times over.
fn worth_breps(shelled: usize, exact: usize) -> bool {
    shelled.saturating_sub(FREE_BREP_TRIANGLES).saturating_mul(BREP_COST - 1) <= exact
}

/// A closed shell: its points and its triangles by them, counted from one.
type Shell = (Vec<P3>, Vec<[usize; 3]>);

/// What a piece is written as in a body of solids.
enum Body<'a> {
    Solids(&'a [Exact]),
    Shell(Shell),
}

/// `tris` as the one closed shell a B-rep takes, facing out (turned round where its volume comes out negative): each edge
/// is two triangles', which run along it opposite ways, and every triangle is reached from the first across them. None
/// for an open surface, one whose corners meet others' edges part way, or several apart.
fn shell(tris: &[[P3; 3]]) -> Option<Shell> {
    let volume = occupied(tris)?;
    let (points, mut faces) = corners(tris);
    if volume < 0.0 {
        faces.iter_mut().for_each(|f| f.swap(1, 2));
    }
    let mut edges = HashMap::new();
    for (i, [a, b, c]) in faces.iter().enumerate() {
        for edge in [(a, b), (b, c), (c, a)] {
            if edges.insert(edge, i).is_some() {
                return None;
            }
        }
    }
    let (mut reached, mut next) = (vec![false; faces.len()], vec![0]);
    while let Some(i) = next.pop() {
        if !std::mem::replace(reached.get_mut(i)?, true) {
            let [a, b, c] = &faces[i];
            for edge in [(b, a), (c, b), (a, c)] {
                next.push(*edges.get(&edge)?);
            }
        }
    }
    reached.iter().all(|r| *r).then_some((points, faces))
}

/// The normal of `place`: x × y.
fn normal(place: &Place) -> P3 {
    cross(place.x, place.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tetrahedron with a corner at `at`, facing out.
    fn tetrahedron(at: P3) -> Vec<[P3; 3]> {
        let [a, b, c, d] =
            [[0.0; 3], [20.0, 0.0, 0.0], [0.0, 20.0, 0.0], [0.0, 0.0, 30.0]].map(|p: P3| std::array::from_fn(|k| p[k] + at[k]));
        vec![[a, c, b], [a, b, d], [b, c, d], [c, a, d]]
    }

    #[test]
    fn breps_are_written_for_few_triangles_or_where_the_solids_save_as_much() {
        assert!(worth_breps(0, 0) && worth_breps(128, 0) && worth_breps(128, 12));
        assert!(!worth_breps(129, 3) && worth_breps(129, 4));
        // A dense mesh on a box of twelve triangles; the same beside rounded parts of many.
        assert!(!worth_breps(20_000, 12) && worth_breps(1_128, 4_000) && !worth_breps(1_129, 4_000));
    }

    #[test]
    fn a_shell_is_one_closed_surface_facing_out() {
        let tris = tetrahedron([5e5, 0.0, 0.0]);
        let (points, faces) = shell(&tris).unwrap();
        assert_eq!((points.len(), faces.len()), (4, 4));
        // Turned in, it is turned back out: the same points, the same way round.
        let inside: Vec<[P3; 3]> = tris.iter().map(|[a, b, c]| [*a, *c, *b]).collect();
        let (points, faces) = shell(&inside).unwrap();
        let back: Vec<[P3; 3]> = faces.iter().map(|f| f.map(|i| points[i - 1])).collect();
        assert!(occupied(&back).unwrap() > 0.0);
        // Open, or two apart: not one shell.
        assert!(shell(&tris[1..]).is_none());
        let apart: Vec<[P3; 3]> = tris.iter().copied().chain(tetrahedron([5e5, 100.0, 0.0])).collect();
        assert!(occupied(&apart).is_some() && shell(&apart).is_none());
        // A corner part way along the next triangle's edge: closed, but that edge isn't two triangles'.
        let [a, c, b] = tris[0];
        let middle = [a[0] + 8.0, a[1], a[2]];
        let split: Vec<[P3; 3]> = [[a, c, middle], [middle, c, b]].into_iter().chain(tris[1..].iter().copied()).collect();
        assert!(occupied(&split).is_some() && shell(&split).is_none());
    }
}
