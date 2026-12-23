//! A component's forms written exactly from their recipe ([`crate::family::exact`]), in IFC4 and IFC4.3: an extrusion as an
//! `IfcExtrudedAreaSolid`, a revolve as an `IfcRevolvedAreaSolid`, over a profile whose arcs are trimmed circles
//! (`IfcCompositeCurve` of `IfcPolyline` and `IfcTrimmedCurve` segments), its holes inner curves
//! (`IfcArbitraryProfileDefWithVoids`); a cut that isn't a hole through it an `IfcBooleanResult` difference. A component
//! with any form that has no exact solid is written as triangles, as before; so is every component in IFC2x3. A nested
//! family's solids stand where its instance does, in its host's body or, shared, in an element of its own. A mirrored
//! copy's solids are on a reflected place ([`crate::family::exact::Swept::placed`]). Doors and windows of a family, and
//! their openings where the family's voids make them, are written so too ([`Step::solid_bodies`], [`Step::exact_solids`]).

use super::{Step, ratio, real, refs};
use crate::family::Piece;
use crate::family::exact::{Exact, Loop, Motion, Place, Profile, Swept};
use crate::geom::P2;
use crate::view3d::{P3, cross};
use std::cell::Cell;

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

/// The representation type of a body of `pieces`' exact solids: `SweptSolid` where none has a cut, `CSG` where all have,
/// else `SolidModel`, each difference then held by an `IfcCsgSolid`, as that type takes solid models only.
pub(super) fn kind(pieces: &[&[Exact]]) -> &'static str {
    let all = pieces.iter().map(|p| p.len()).sum::<usize>();
    match pieces.iter().flat_map(|p| p.iter()).filter(|e| !e.minus.is_empty()).count() {
        0 => "SweptSolid",
        n if n == all => "CSG",
        _ => "SolidModel",
    }
}

impl Step {
    /// A piece's exact solids written, as items of a body of representation type `kind` ([`kind`]).
    pub(super) fn exact_piece(&mut self, solids: &[Exact], kind: &str) -> Vec<u64> {
        solids
            .iter()
            .map(|e| {
                let item = self.exact(e);
                if kind == "SolidModel" && !e.minus.is_empty() { self.add(format!("IFCCSGSOLID(#{item})")) } else { item }
            })
            .collect()
    }

    /// The items of a body of `pieces` written exactly, each piece's `solids` its exact solids: each styled in its piece's
    /// material's colour, as a component's are. Also the materials they are made of, in the order first met, and the
    /// representation type of the body ([`kind`]). None where any piece has no solid, or this export writes triangles:
    /// nothing is written, and the body is its triangles, as before.
    pub(super) fn solid_bodies(
        &mut self,
        m: &crate::model::Model,
        pieces: &[&Piece],
        solids: &[Option<&[Exact]>],
    ) -> Option<(Vec<u64>, Vec<u64>, &'static str)> {
        if !self.exact || pieces.is_empty() || pieces.len() != solids.len() {
            return None;
        }
        let all = solids.iter().copied().collect::<Option<Vec<&[Exact]>>>()?;
        let kind = kind(&all);
        let (mut items, mut made_of) = (Vec::new(), Vec::new());
        for (piece, solids) in pieces.iter().zip(all) {
            let sets = self.exact_piece(solids, kind);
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

    /// `solids`, each a profile swept or turned, as items of a `SweptSolid` body: a door's or a window's opening.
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

    /// A profile swept or turned.
    fn swept(&mut self, s: &Swept) -> u64 {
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
        let o = place.origin;
        let o = self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(o[0]), real(o[1]), real(o[2])));
        let dir = |w: &mut Step, d: P3| w.add(format!("IFCDIRECTION(({},{},{}))", ratio(d[0]), ratio(d[1]), ratio(d[2])));
        let (z, x) = (dir(self, normal(place)), dir(self, place.x));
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

/// The normal of `place`: x × y.
fn normal(place: &Place) -> P3 {
    cross(place.x, place.y)
}
