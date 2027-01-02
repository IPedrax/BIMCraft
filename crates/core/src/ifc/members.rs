//! Columns and beams of more than one section (`segments.rs`): each one product, its body a solid for each of its segments,
//! or its family's faces; and `BIMCraft_Member`, a property set with what IFC has no attribute for (the type's segments and
//! its finish, and what holds each segment's top), which `import.rs` reads back.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ELEMENT, Section, Step, heading, member_quantities, ratio, real, refs, s};
use crate::geom::P2;
use crate::ids::{Guid, Id};
use crate::member_shape::{Curve, Slant};
use crate::model::{Column, ColumnType, Element, Justify, Model, RunType};
use crate::segments::{MemberType, SegmentTop};
use crate::view3d::P3;

/// The property set.
pub const MEMBER: &str = "BIMCraft_Member";
const MEMBER_PROPERTIES: u64 = 135;
const MEMBER_DEFINES: u64 = 136;
const MEMBER_MATERIALS: u64 = 137;

/// How a column that leans or has its ends cut stands from where it is placed, its foot.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct ColumnShape {
    pub height: f64,
    pub slant: Slant,
}

/// How a beam that bows or has its ends cut runs from where it is placed, the start of its middle line.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct BeamShape {
    pub start: P3,
    pub end: P3,
    pub justify: Justify,
    pub curve: Curve,
    pub extensions: [f64; 2],
}

/// The shape a file's `BIMCraft_Member` says, whose numbers are ones; whether it stands the model's check says.
pub(crate) fn column_shape(text: &str) -> Option<ColumnShape> {
    let s: ColumnShape = serde_json::from_str(text).ok()?;
    (s.height.is_finite() && s.height > crate::model::TOL && s.height <= crate::model::MAX_COORD).then_some(s)
}

pub(crate) fn beam_shape(text: &str) -> Option<BeamShape> {
    let s: BeamShape = serde_json::from_str(text).ok()?;
    let sound = |x: &f64| x.is_finite() && x.abs() <= crate::model::MAX_COORD;
    s.start.iter().chain(&s.end).chain(&s.extensions).all(sound).then_some(s)
}

impl Step {
    /// Column or beam `e` (element `id`) of several segments or of a family, in `storey`; none for one of a single section,
    /// which is written as any other column or beam.
    pub(super) fn built_up(&mut self, m: &Model, id: Id, e: &Element, storey: u64, net: Option<f64>) -> Option<u64> {
        let family = m.is_member_family(e);
        if !family && m.segment_count(e) < 2 && !m.is_shaped(e) {
            return None;
        }
        let (level, type_name) = match (e.column(), e.run()) {
            (Some(c), _) => (c.level, c.type_name.as_str()),
            (_, Some(r)) => (r.level, r.type_name.as_str()),
            _ => return None,
        };
        let parts = m.member_parts(e);
        // Where it is placed: a column's base, turned as it is; a beam's start.
        let (origin, along) = match (e.column(), m.run_geom(e)) {
            (Some(c), _) => ([c.at.0, c.at.1, m.column_span(e).0], heading(c.angle)),
            (_, Some(g)) => (g.a, P2(1.0, 0.0)),
            _ => return None,
        };
        let local = |q: P3| {
            let p = P2(q[0] - origin[0], q[1] - origin[1]);
            [p.dot(along), p.dot(along.perp()), q[2] - origin[2]]
        };
        let at = self.place(Some(storey), (origin[0], origin[1], origin[2] - m.elevation(level)), e.column().map(|_| along));
        let mut names: Vec<String> = Vec::new();
        let mut values: Vec<(&'static str, &'static str, f64)> = Vec::new();
        let shape = if family {
            let pieces = m.member_family_pieces(e);
            let mut sets = Vec::new();
            for piece in &pieces {
                let tris: Vec<[P3; 3]> = piece.tris.iter().map(|t| t.map(local)).collect();
                if !tris.is_empty() {
                    sets.push(self.faceset(&tris));
                    names.push(piece.material.clone());
                }
            }
            if sets.is_empty() {
                return None;
            }
            self.tessellated(&sets)
        } else if m.is_shaped(e) {
            // Leaning, bowed or cut its own way: the faces of what stands.
            let mut sets = Vec::new();
            for part in &parts {
                let material = m.column_type(part).map(|t| t.material.clone()).or(m.run_type(part).map(|t| t.material.clone()));
                for solid in m.member_solids(part) {
                    let tris: Vec<[P3; 3]> = solid.triangles().0.iter().map(|t| t.map(local)).collect();
                    sets.push(self.faceset(&tris));
                }
                names.extend(material);
            }
            if sets.is_empty() {
                return None;
            }
            values.push(("Length", "LENGTH", m.member_length(e)));
            values.extend(net.map(|v| ("NetVolume", "VOLUME", v)));
            self.tessellated(&sets)
        } else {
            let mut items = Vec::new();
            for part in &parts {
                let (section, material, long, start, axis, across) = if let (Some(_), Some(t)) = (part.column(), m.column_type(part)) {
                    let (a, b) = m.column_span(part);
                    (t.section(), &t.material, b - a, [0.0, 0.0, a - origin[2]], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0])
                } else if let (Some(g), Some(t)) = (m.run_geom(part), m.run_type(part)) {
                    let axis = crate::view3d::unit(crate::view3d::sub(g.b, g.a));
                    (
                        t.section(),
                        &t.material,
                        g.length(),
                        crate::view3d::sub(g.a, origin),
                        axis,
                        crate::view3d::unit([-axis[1], axis[0], 0.0]),
                    )
                } else {
                    continue;
                };
                let profile = self.section_profile(Section::new(section.width, section.depth, section.round).with_profile(section.profile));
                let place = self.aim_at(start, axis, across);
                items.push(self.swept(profile, place, long));
                names.push(material.clone());
                for v in member_quantities(section.width, section.depth, section.round, long, section.profile, None) {
                    match values.iter_mut().find(|(name, ..)| *name == v.0) {
                        Some(sum) => sum.2 += v.2,
                        // It has no one section, so no one area of it.
                        None if v.0 == "CrossSectionArea" => {}
                        None => values.push(v),
                    }
                }
            }
            if items.is_empty() {
                return None;
            }
            values.extend(net.map(|v| ("NetVolume", "VOLUME", v)));
            self.solids(&items)
        };
        let (class, kind, common, quantities) = if e.column().is_some() {
            ("IFCCOLUMN", ".COLUMN.", "Pset_ColumnCommon", "Qto_ColumnBaseQuantities")
        } else {
            ("IFCBEAM", ".BEAM.", "Pset_BeamCommon", "Qto_BeamBaseQuantities")
        };
        let name = s(type_name);
        let ent = self.add(format!("{class}({},$,{name},$,{name},#{at},#{shape},'{id}',{kind})", self.guid(ELEMENT, id)));
        if !matches!(e, Element::Column(_)) {
            self.load_bearing(ent, common, id);
        }
        self.typed(&format!("{class}TYPE"), kind, type_name, ent);
        names.retain(|n| !n.is_empty());
        names.sort();
        names.dedup();
        let materials: Vec<u64> = names.iter().map(|n| self.material(m, n)).collect();
        if let Some(&first) = materials.first() {
            let of = if materials.len() == 1 { first } else { self.made_of(&name, &materials) };
            self.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{of})", self.guid(MEMBER_MATERIALS, id)));
        }
        if !values.is_empty() {
            self.quantities(ent, quantities, &values, id);
        }
        Some(ent)
    }

    /// What IFC has no attribute for of column or beam `e`, written as `ent`: its type's segments and finish, and its
    /// segments' tops. Nothing for one of a single plain section, nor for a family, whose shape the file has.
    pub(super) fn member_set(&mut self, m: &Model, id: Id, e: &Element, ent: u64) {
        if !(m.is_built_up(e) || m.is_shaped(e)) || m.is_member_family(e) {
            return;
        }
        let of = match e {
            Element::Beam(_) => m.run_type(e).map(|t| json!(t)),
            _ => m.column_type(e).map(|t| json!(t)),
        };
        let Some(of) = of else { return };
        let mut props = vec![self.text_property("Type", None, &of.to_string())];
        if let Some(c) = e.column().filter(|c| !c.segment_tops.is_empty()) {
            let rows: Vec<Value> = c
                .segment_tops
                .iter()
                .map(|top| match top {
                    None => Value::Null,
                    Some(SegmentTop { level: Some(l), offset, .. }) => {
                        json!({"level": m.level(*l).map(|l| l.name.clone()), "offset": offset})
                    }
                    Some(SegmentTop { height, .. }) => json!({"height": height}),
                })
                .collect();
            props.push(self.text_property("SegmentTops", None, &json!(rows).to_string()));
        }
        // How it stands, whole: its faces alone wouldn't say what it is a slanted or a curved one of.
        if m.is_shaped(e) {
            let shape = match e {
                Element::Beam(r) => {
                    // From where it is placed, the start of its middle line.
                    let Some(g) = m.run_geom(e) else { return };
                    let base = m.elevation(r.level);
                    let from = |q: P2, z: f64| [q.0 - g.a[0], q.1 - g.a[1], base + z - g.a[2]];
                    json!(BeamShape {
                        start: from(r.start, r.offset),
                        end: from(r.end, r.end_offset.unwrap_or(r.offset)),
                        justify: r.justify,
                        curve: r.curve,
                        extensions: [r.start_extension, r.end_extension],
                    })
                }
                _ => {
                    let (lo, hi) = m.column_span(e);
                    let Some(c) = e.column() else { return };
                    json!(ColumnShape { height: hi - lo, slant: c.slant })
                }
            };
            props.push(self.text_property("Shape", None, &shape.to_string()));
        }
        self.define(ent, MEMBER, &props, (MEMBER_PROPERTIES, MEMBER_DEFINES), id);
    }

    /// The placement at `at` whose z is `z` and whose x is `x`.
    fn aim_at(&mut self, at: P3, z: P3, x: P3) -> u64 {
        let o = self.add(format!("IFCCARTESIANPOINT(({},{},{}))", real(at[0]), real(at[1]), real(at[2])));
        let [z, x] = [z, x].map(|d| self.add(format!("IFCDIRECTION(({},{},{}))", ratio(d[0]), ratio(d[1]), ratio(d[2]))));
        self.add(format!("IFCAXIS2PLACEMENT3D(#{o},#{z},#{x})"))
    }

    fn swept(&mut self, profile: u64, at: u64, long: f64) -> u64 {
        self.add(format!("IFCEXTRUDEDAREASOLID(#{profile},#{at},#{},{})", self.z, real(long)))
    }

    fn solids(&mut self, items: &[u64]) -> u64 {
        let rep = self.add(format!("IFCSHAPEREPRESENTATION(#{},'Body','SweptSolid',({}))", self.body, refs(items)));
        self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"))
    }
}

/// A type as `BIMCraft_Member` gives it, with the materials the project hasn't got left out; none where it isn't one of a
/// column or a beam that holds.
fn sound<T: MemberType>(m: &Model, t: &T, families: &[crate::family::Category]) -> bool {
    let s = t.section();
    let sized = |x: f64| x.is_finite() && x > 0.0 && x <= crate::model::MAX_COORD;
    t.family().is_none()
        && sized(s.width)
        && sized(s.depth)
        && s.profile.is_none_or(|p| !p.shape.curb() && p.check("", s.width, s.depth, s.round).is_ok())
        && crate::segments::check(m, "", t, true, families).is_ok()
}

fn known(m: &Model, material: &mut String) {
    if !m.materials.contains_key(material.as_str()) {
        material.clear();
    }
}

/// The column type a file's `BIMCraft_Member` says.
pub(crate) fn column_type(m: &Model, text: &str) -> Option<ColumnType> {
    let mut t: ColumnType = serde_json::from_str(text).ok()?;
    let clean = |t: &mut ColumnType| {
        known(m, &mut t.material);
        if let Some(f) = &mut t.finish {
            known(m, &mut f.material);
        }
    };
    clean(&mut t);
    t.segments.iter_mut().for_each(clean);
    // A line pattern this project doesn't have: the usual one.
    if crate::member_shape::check_above_cut(m, "", &t, true).is_err() {
        t.above_cut = None;
        t.segments.iter_mut().for_each(|s| s.above_cut = None);
    }
    sound(m, &t, &crate::segments::COLUMN_FAMILIES).then_some(t)
}

/// The beam type a file's `BIMCraft_Member` says.
pub(crate) fn beam_type(m: &Model, text: &str) -> Option<RunType> {
    let mut t: RunType = serde_json::from_str(text).ok()?;
    let clean = |t: &mut RunType| {
        known(m, &mut t.material);
        if let Some(f) = &mut t.finish {
            known(m, &mut f.material);
        }
    };
    clean(&mut t);
    t.segments.iter_mut().for_each(clean);
    let plain = |t: &RunType| {
        t.routing.is_none()
            && t.clear_section.is_none()
            && t.system.is_empty()
            && t.insulation.is_none()
            && t.drip.is_none()
            && t.lift == 0.0
    };
    (plain(&t) && t.segments.iter().all(plain) && sound(m, &t, &crate::segments::BEAM_FAMILIES)).then_some(t)
}

/// The tops a file's `BIMCraft_Member` holds a column's segments to, by the levels `level` finds by their names.
pub(crate) fn segment_tops(text: &str, level: impl Fn(&str) -> Option<Guid>) -> Vec<Option<SegmentTop>> {
    let rows: Vec<Value> = serde_json::from_str(text).unwrap_or_default();
    let number = |v: Option<&Value>| v.and_then(Value::as_f64).filter(|x| x.abs() <= crate::model::MAX_COORD);
    rows.iter()
        .take(crate::segments::MAX_SEGMENTS)
        .map(|row| match row.get("level").and_then(Value::as_str) {
            Some(name) => Some(SegmentTop { level: Some(level(name)?), offset: number(row.get("offset")).unwrap_or(0.0), height: None }),
            None => Some(SegmentTop { level: None, offset: 0.0, height: Some(number(row.get("height")).filter(|h| *h > 0.0)?) }),
        })
        .collect()
}

/// A column with its segments' tops, for a type of several.
pub(crate) fn hold(c: &mut Column, tops: Vec<Option<SegmentTop>>) {
    c.segment_tops = tops;
    while c.segment_tops.last().is_some_and(Option::is_none) {
        c.segment_tops.pop();
    }
}
