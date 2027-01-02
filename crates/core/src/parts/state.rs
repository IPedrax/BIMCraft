//! What a part is now, worked out from its host as the host stands: its layer, what it is made of, how thick it is, its solid
//! and what that measures, and whether its recipe still applies. Nothing here is stored, so nothing here goes stale.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::solid::{self, FLAT, Piece, ROUND};
use super::{BuildingPart, Source};
use crate::geom::{self, P2};
use crate::library::same_layers;
use crate::model::{Element, Function, Id, Key, Layer, Model, Variable, Wall};
use crate::phasing::{self, CREATED, DEMOLISHED};
use crate::takeoff::{Mass, layers_of};
use crate::view3d::{self, P3};
use crate::walls::{self, Axis, Plane};

/// A part less than this, mm³, is nothing.
const NOTHING: f64 = 1.0;

/// Keep a reference to a stored layer, or move the selected layer out of an inherited composition
/// when earlier demolition has left only part of the snapshot standing.
fn selected(layers: Cow<'_, [Layer]>, k: usize) -> Cow<'_, Layer> {
    match layers {
        Cow::Borrowed(layers) => Cow::Borrowed(&layers[k]),
        Cow::Owned(mut layers) => Cow::Owned(layers.swap_remove(k)),
    }
}

/// The snapshot actually written for this phase, before a later phase drops demolished
/// layers. As in `snapshot_at`, the last snapshot wins if a file has two for one phase.
fn snapshot_layers<'a>(host: &'a Element, phase: &str) -> Option<&'a [Layer]> {
    match host {
        Element::Wall(w) => Some(&w.compositions.iter().rfind(|c| c.phase == phase)?.layers),
        Element::Floor(f) => Some(&f.compositions.iter().rfind(|c| c.phase == phase)?.layers),
        Element::Ceiling(c) => Some(&c.compositions.iter().rfind(|c| c.phase == phase)?.layers),
        _ => None,
    }
}

impl Model {
    /// What a part inherits when it has no value of its own. Only consider changes during
    /// its host's life. An old snapshot must not take down a later copy or reverse explicit dates.
    pub(crate) fn part_inherited_value(&self, p: &BuildingPart, key: &str) -> Option<&str> {
        let host = self.elements.get(p.host)?;
        let params = host.params()?;
        let held = |name: &str| params.get(name).and_then(Value::as_str);
        let fallback = held(key);
        let Source::Layer(guid) = p.source else { return fallback };
        if !matches!(key, CREATED | DEMOLISHED) {
            return fallback;
        }
        let when = |value: &str| phasing::index(self, value);
        let start = held(CREATED).and_then(when).unwrap_or(0);
        let end = held(DEMOLISHED).and_then(when).unwrap_or(usize::MAX);
        for (at, phase) in self.phases.iter().enumerate().rev() {
            if at < start || at > end {
                continue;
            }
            let Some(layers) = snapshot_layers(host, phase) else { continue };
            let Some(k) = layers.iter().position(|l| l.guid == guid) else { continue };
            if key == DEMOLISHED {
                // A later snapshot that carries the same layer standing cancels an earlier mark.
                let made = p.params.get(CREATED).and_then(Value::as_str).and_then(when).unwrap_or(0);
                return if layers[k].demolished && made <= at { Some(phase) } else { fallback };
            }
            // Only a snapshot's own phase can be new work. Use the same classification as the drawing.
            let statuses = match host {
                Element::Wall(w) => self.wall_layer_statuses_at(w, Some(phase)),
                Element::Floor(f) => self.floor_layer_statuses_at(f, Some(phase)),
                Element::Ceiling(c) => self.ceiling_layer_statuses_at(c, Some(phase)),
                _ => return fallback,
            };
            if statuses.get(k) == Some(&crate::model::LayerStatus::New) {
                let down = p.params.get(DEMOLISHED).and_then(Value::as_str).and_then(when);
                return if down.is_none_or(|d| at <= d) { Some(phase) } else { fallback };
            }
        }
        fallback
    }

    /// The parts of element `host`, in order of id.
    pub fn parts_of(&self, host: impl Key) -> Vec<Id> {
        let Some(guid) = self.elements.guid(host) else { return Vec::new() };
        let mut ids: Vec<Id> =
            self.lookup().referrers(&guid).filter(|id| matches!(self.elements.get(*id), Some(Element::Part(_)))).collect();
        ids.sort_unstable();
        ids
    }

    /// The layer part `p` is of, in its host's last-phase composition: its place there, counting from zero, and the layer. None
    /// for a part of all of its host. An error, which says what to fix, when the host has no such layer.
    pub fn part_layer(&self, p: &BuildingPart) -> Result<Option<(usize, Cow<'_, Layer>)>, String> {
        let host = self.elements.get(p.host).ok_or("the element it is a part of is gone: delete it")?;
        let Source::Layer(guid) = p.source else { return Ok(None) };
        let kind = host.category();
        let who = format!("{kind} {}", self.shown(p.host));
        let Some((_, name, layers)) = layers_of(self, host) else {
            return Err(format!(
                "it is a layer, and {who} has no layers: make it all of the {kind} (`part` with `layer: null`), or delete it"
            ));
        };
        if let Some(k) = layers.iter().position(|l| l.guid == guid) {
            return Ok(Some((k, selected(layers, k))));
        }
        let phase = match host {
            Element::Floor(f) => self.floor_snapshot_at(f, None).map(|c| &c.phase),
            Element::Wall(w) => self.wall_snapshot_at(w, None).map(|c| &c.phase),
            Element::Ceiling(c) => self.ceiling_snapshot_at(c, None).map(|c| &c.phase),
            _ => None,
        };
        if let Some(phase) = phase {
            return Err(format!(
                "{who} has layers of its own from phase `{phase}` on, and none is the one it was made of: say which it is now (`part` with \
                 `layer`, null for all of the {kind}), or delete it"
            ));
        }
        // What to do keeps what was said of it: it is told which layer it is now.
        let say = format!("say which layer of that type it is now (`part` with `layer`, null for all of the {kind})");
        // Where the layer is now, if the project still has it: in the type the host was of.
        Err(match self.library.part_by_guid(guid) {
            Some((_, part)) => format!(
                "it is {}, and {who} is of {kind} type `{name}` now, which has no such layer: {say}, give the {kind} its type back, or delete it",
                part.name()
            ),
            None => format!("{kind} type `{name}`, which {who} is of, hasn't the layer it was made of: {say}, or delete it"),
        })
    }

    /// What part `p` is made of: its own material, else its layer's; for a part of all of its host, the material of its
    /// first structure layer with one, else of its thickest with one. None where none is said.
    pub fn part_material<'a>(&'a self, p: &'a BuildingPart) -> Option<Cow<'a, str>> {
        if let Some(own) = p.material.as_deref() {
            return Some(Cow::Borrowed(own));
        }
        let layer = match self.part_layer(p).ok()? {
            Some((_, l)) => l,
            None => {
                let (_, _, layers) = layers_of(self, self.elements.get(p.host)?)?;
                let named = || layers.iter().enumerate().filter(|(_, l)| !l.material.trim().is_empty());
                let (k, _) = named()
                    .find(|(_, l)| l.function == Function::Structure)
                    .or_else(|| named().max_by(|(_, a), (_, b)| a.thickness.total_cmp(&b.thickness)))?;
                selected(layers, k)
            }
        };
        if layer.material.trim().is_empty() {
            return None;
        }
        Some(match layer {
            Cow::Borrowed(l) => Cow::Borrowed(&l.material),
            Cow::Owned(l) => Cow::Owned(l.material),
        })
    }

    /// How thick part `p` is, mm: its layer, or all of its host in the last phase. None for a component's, and for a part of
    /// a layer its host no longer has.
    pub fn part_thickness(&self, p: &BuildingPart) -> Option<f64> {
        if let Some((_, l)) = self.part_layer(p).ok()? {
            return Some(l.thickness);
        }
        let t = &self.types;
        match self.elements.get(p.host)? {
            Element::Wall(w) => Some(self.thickness(w)),
            Element::Floor(f) if self.floor_snapshot_at(f, None).is_some() => {
                Some(self.floor_layers_at(f, None).iter().map(|l| l.thickness).sum())
            }
            Element::Floor(f) => t.floor.get(&f.type_name).map(|x| x.thickness),
            Element::Roof(r) => t.roof.get(&r.type_name).map(|x| x.thickness),
            Element::Ceiling(c) => Some(self.ceiling_thickness(c)),
            _ => None,
        }
    }

    /// The net area of part `p`'s main face, mm², and its net volume, mm³, measured on its solid (`part_pieces`). Its
    /// main face is the one it shows: a wall's layer inside its structure is measured on its interior face, any other on its
    /// exterior one; a ceiling's layer under its structure on its underside; anything else on its top, along its slope. None
    /// for a component's part, which has no layer to have a face of. An error for a part in conflict: why it can't be worked out
    /// from its host as it stands, and what to do about it.
    pub fn part_quantities(&self, p: &BuildingPart) -> Result<(Option<f64>, f64), String> {
        let pieces = self.part_pieces(p)?;
        let faced = !matches!(self.elements.get(p.host), Some(Element::Component(_)));
        Ok((faced.then(|| pieces.iter().map(Piece::area).sum()), pieces.iter().map(Piece::volume).sum()))
    }

    /// What part `p` weighs, kg, of its net `area`, mm², and `volume`, mm³, as a takeoff weighs a layer ([`Mass`]). None where its material doesn't say, or where it is all of a host of
    /// several layers with no material of its own.
    fn part_mass(&self, p: &BuildingPart, area: Option<f64>, volume: f64) -> Option<f64> {
        if p.material.is_none() && p.source.is_whole() {
            let (_, _, layers) = layers_of(self, self.elements.get(p.host)?)?;
            if layers.iter().filter(|l| l.thickness > 0.0).count() > 1 {
                return None;
            }
        }
        let x = self.materials.get(self.part_material(p)?.as_ref())?;
        let kg = Mass { density: x.density, per_area: x.mass_per_m2 }.weigh(area.map(|a| a / 1e6), volume / 1e9);
        (kg > 0.0).then_some(kg)
    }

    /// Part `p`'s solid as its host stands: closed pieces side by side, in model coordinates, each triangle counter-clockwise
    /// seen from outside. A wall's part is its layer between the layer's two faces, with the ends the wall's joins give it, its
    /// base and top where what it is attached to puts them, its doors and windows out of it; a floor's, a roof's or a
    /// ceiling's its layer from the top down, less its openings and the shafts through it; a component's its family's forms.
    /// What cuts the host's own solid (a family's voids, Cut Geometry, Join Geometry) cuts it too. An error for a part in
    /// conflict.
    pub(super) fn part_pieces(&self, p: &BuildingPart) -> Result<Vec<Piece>, String> {
        if let Some(why) = self.recipe_conflict(p) {
            return Err(why);
        }
        let k = self.part_layer(p)?.map(|(k, _)| k);
        let gone = "the element it is a part of is gone: delete it";
        let id = self.elements.id(p.host).ok_or(gone)?;
        let mut pieces = match self.elements.get(id).ok_or(gone)? {
            Element::Wall(w) => self.part_of_wall(id, w, k)?,
            // Its own forms, with what its project's voids cut out of them already out.
            Element::Component(c) => self.component_pieces(c).into_iter().map(|x| Piece::faceless(x.tris)).collect(),
            e => self.part_of_slab(id, e, k),
        };
        pieces.retain(|x| x.volume() > NOTHING);
        if pieces.is_empty() {
            let kind = self.elements.get(id).map_or("element", Element::category);
            return Err(format!("there is nothing of it: {kind} {id} has no solid there now; exclude it or delete it"));
        }
        Ok(pieces)
    }

    /// Wall `id`'s solid, or its layer `k`'s: as the 3D view splits a wall into its layers, across it by how far each lies from
    /// its location line, the outermost and the innermost taking what lies past them at its ends. Where its voids can't be cut,
    /// every opening is its rectangle, as in the wall's own solid.
    fn part_of_wall(&self, id: Id, w: &Wall, k: Option<usize>) -> Result<Vec<Piece>, String> {
        let axis = Axis::of(w);
        let inside = k.is_some_and(|k| interior(&self.wall_layers_at(w, None), k));
        // Its exterior side is to its left, and leans down as the wall leans over it.
        let (sin, cos) = w.slant.clamp(-walls::MAX_SLANT, walls::MAX_SLANT).to_radians().sin_cos();
        let way = |q: P2| {
            let out = axis.tangent(axis.project(q).0).perp() * cos;
            if inside { [-out.0, -out.1, sin] } else { [out.0, out.1, -sin] }
        };
        let faces = walls::boundaries(self, w);
        let last = faces.len().saturating_sub(2);
        let across = |q: P2| axis.project(q).1;
        // Its main face lies where the layer's own does, leaning as the wall leans: a piece's side where another piece of the same
        // layer begins (under a roof's ridge, over the edge of a floor) looks the same way, inside it.
        let k0 = k.unwrap_or(0);
        let own = faces.get(if inside { k0 + 1 } else { k0 }).copied().unwrap_or_default();
        // Off an arc by no more than its flat pieces are ([`Axis::stations`]).
        let (near, off) = axis.radius().map_or((FLAT, 0.01), |r| (ROUND, 0.01 + (r + own.abs()) / r.max(1.0)));
        let ends = [0.0, axis.length()].map(|s| (axis.at(s, 0.0), axis.tangent(s).perp()));
        let on_face = |q: &P3| {
            let (p, own) = (P2(q[0], q[1]), own / cos + walls::lean(self, w, q[2]));
            // At an arc's ends a face goes straight, along the arc's line there, to its corner with the wall it joins.
            let straight = ends.map(|(at, left)| (p - at).dot(left));
            straight.into_iter().chain([across(p)]).any(|a| (a - own).abs() <= off)
        };
        let front = |t: &[P3; 3]| t.iter().all(on_face) && solid::looks(t, way, near);
        let mut voids = walls::host_voids_in(self, id, None);
        voids.extend(view3d::join_voids(self, id, None));
        let between = walls::between_voids(self, id, &voids);
        let made = |voided: bool| -> Result<Vec<Piece>, String> {
            if walls::slant::lofted(self, id, None) {
                let whole = if voided {
                    walls::slant::pieces_apart_in_phase(self, id, None, &between, None)
                } else {
                    walls::slant::pieces_rect_in_phase(self, id, None, None)
                };
                let mut meter = crate::csg::Meter::default();
                let mut out = Vec::with_capacity(whole.len());
                for mut tris in whole {
                    if let Some(k) = k {
                        let (lo, hi) = view3d::tri_box(&tris);
                        let Some(slab) = walls::slant::layer_slab_in_phase(self, id, k, [lo, hi], None) else { continue };
                        tris = solid::within(&tris, &slab, &mut meter)
                            .map_err(|e| format!("wall {id} leans, or joins one that does, and can't be cut into its layers: {e}"))?;
                    }
                    out.push(Piece::new(tris, front));
                }
                return Ok(out);
            }
            let prisms = if voided {
                walls::prisms_apart_in_phase(self, id, None, &between, None)
            } else {
                walls::prisms_rect_in_phase(self, id, None, None)
            };
            Ok(prisms
                .into_iter()
                .filter_map(|x| {
                    let mut ring = x.ring;
                    if let Some(k) = k {
                        if let Some(outer) = faces.get(k).filter(|_| k > 0) {
                            ring = geom::clip(&ring, |q| outer - across(q));
                        }
                        if let Some(inner) = faces.get(k + 1).filter(|_| k < last) {
                            ring = geom::clip(&ring, |q| across(q) - inner);
                        }
                        ring = solid::without_spikes(ring);
                    }
                    (ring.len() >= 3).then(|| Piece::prism(&ring, &x.bottom, &x.top, front))
                })
                .collect())
        };
        let pieces = solid::less(made(true)?, &voids).or_else(|_| made(false))?;
        // Its reveals last, by themselves, as the wall's own solid has them: those that can't be cut are left out.
        let grooves = walls::sweeps::reveals::meshes(self, id, None);
        if grooves.is_empty() || walls::slant::lofted(self, id, None) {
            return Ok(pieces);
        }
        Ok(solid::less(pieces.clone(), &grooves).unwrap_or(pieces))
    }

    /// Floor, roof or ceiling `id`'s (`e`) solid, or its layer `k`'s: each piece of it less the shafts through it, its layers
    /// each its share of the way down, or with a variable layer over a level underside ([`Variable::bounds`]), those above that
    /// one following the top and those below it the underside. Where its voids can't be cut, uncut, as its own solid is.
    fn part_of_slab(&self, id: Id, e: &Element, k: Option<usize>) -> Vec<Piece> {
        let (prisms, variable) = match e {
            Element::Floor(f) => (self.floor_prisms(f), self.floor_under(f).map(|u| u.1)),
            Element::Roof(r) => (self.roof_prisms(r), self.roof_under(r).map(|u| u.1)),
            Element::Ceiling(c) => (self.ceiling_prisms(c), None),
            _ => return Vec::new(),
        };
        let layers = layers_of(self, e).map(|(_, _, l)| l).unwrap_or_default();
        let layers = layers.as_ref();
        // A ceiling's finish under its structure is measured as it is seen, from below.
        let underside = matches!(e, Element::Ceiling(_)) && k.is_some_and(|k| interior(layers, k));
        let ceiling_total = matches!(e, Element::Ceiling(c) if c.sloped()).then(|| layers.iter().map(|l| l.thickness).sum());
        // A floor may leave a shaft uncut.
        let uncut = if let Element::Floor(f) = e { &f.shaft_exclusions[..] } else { &[] };
        let mut pieces = Vec::new();
        for (ring, bottom, top) in prisms {
            // A shaft that reaches into the slab cuts all of it, so every layer of it: found on the whole slab.
            let rise = ring.iter().map(|q| top.at(*q) - bottom.at(*q)).fold(0.0, f64::max);
            let rings = self.less_shafts_excluding(&bottom.lift(&ring), rise, None, uncut).0;
            // Keep the layer planes of the uncut slope. Only the layers the eave cut reaches lose material.
            if let (Element::Roof(roof), Some(k), None) = (e, k, variable)
                && let Some((under, height)) = view3d::slope_under(self, roof, &ring, &top)
            {
                let shares = crate::framing::roof::shares(self, roof);
                if let (Some(&t), Some(&b)) = (shares.get(k), shares.get(k + 1)) {
                    for r in rings {
                        for (piece, floor, hi) in view3d::roof_layer_at_eave(&r, bottom, under, height, t, b) {
                            let piece = solid::without_spikes(piece);
                            if piece.len() >= 3 {
                                let way = solid::normal(&hi);
                                pieces.push(Piece::prism(&piece, &floor, &hi, |t| solid::looks(t, |_| way, FLAT)));
                            }
                        }
                    }
                    continue;
                }
            }
            if let (Some(k), Some(total)) = (k, ceiling_total) {
                for r in rings {
                    for (layer, ring, bottom, top) in view3d::ceiling_layers(&r, bottom, top, layers, total) {
                        if layer == k {
                            let way = if underside { solid::normal(&bottom).map(|x| -x) } else { solid::normal(&top) };
                            pieces.push(Piece::prism(&ring, &bottom, &top, |t| solid::looks(t, |_| way, FLAT)));
                        }
                    }
                }
                continue;
            }
            // The plane layer `k` starts at, and the one before it ends at.
            let depth = if variable.is_some() { top.z - bottom.z } else { 1.0 };
            let starts = Variable::bounds(variable, layers, depth);
            let at = |k: usize| {
                let down = starts.get(k).copied().unwrap_or(depth);
                match variable {
                    Some(v) if k > v.index => Plane { z: bottom.z + (depth - down), ..bottom },
                    Some(_) => Plane { z: top.z - down, ..top },
                    // Of a mitred roof's piece, whose top and underside aren't parallel, the share at each point.
                    None => Plane { z: top.z + (bottom.z - top.z) * down, g: top.g + (bottom.g - top.g) * down },
                }
            };
            let (bottom, top) = k.map_or((bottom, top), |k| (at(k + 1), at(k)));
            let way = if underside { solid::normal(&bottom).map(|x| -x) } else { solid::normal(&top) };
            pieces
                .extend(rings.iter().filter(|r| r.len() >= 3).map(|r| Piece::prism(r, &bottom, &top, |t| solid::looks(t, |_| way, FLAT))));
        }
        let mut voids: Vec<Vec<[P3; 3]>> = self.hosted_voids(id).into_iter().flat_map(|(_, v)| v).collect();
        voids.extend(view3d::join_voids(self, id, None));
        solid::less(pieces.clone(), &voids).unwrap_or(pieces)
    }

    /// Why part `p`'s recipe no longer applies to its host, and what to do about it; none while it applies.
    fn recipe_conflict(&self, p: &BuildingPart) -> Option<String> {
        if let Some(Element::Wall(w)) = self.elements.get(p.host)
            && crate::curtain::pattern(self, w).is_some()
        {
            return Some(format!(
                "wall {} is a curtain wall now, its panels and mullions drawn in place of layers: give the wall its type back, or delete it",
                self.shown(p.host)
            ));
        }
        match self.part_layer(p) {
            Err(why) => return Some(why),
            Ok(Some((k, l))) if l.thickness <= 0.0 => {
                return Some(format!("layer {} of its type has no thickness, so there is nothing of it: exclude it or delete it", k + 1));
            }
            Ok(Some(_)) => return None,
            // Excluded, it isn't counted at all.
            Ok(None) if p.excluded => return None,
            Ok(None) => {}
        }
        // All of an element that has parts of its layers too, counted as it is, would be counted twice with them.
        let of_layer = |id: &Id| {
            let Some(Element::Part(o)) = self.elements.get(*id) else { return false };
            !o.excluded && self.part_layer(o).is_ok_and(|l| l.is_some_and(|(_, l)| l.thickness > 0.0))
        };
        let layered: Vec<String> = self.parts_of(p.host).iter().filter(|id| of_layer(id)).map(Id::to_string).collect();
        (!layered.is_empty()).then(|| {
            format!(
                "it is all of {} {}, which has parts of its layers too ({}), and would be counted twice with them: exclude or delete it, or them",
                self.elements.get(p.host).map_or("element", Element::category),
                self.shown(p.host),
                layered.join(", ")
            )
        })
    }
}

#[cfg(test)]
impl Model {
    /// Why part `p` can't be worked out from its host as it stands; none while it can.
    pub(crate) fn part_conflict(&self, p: &BuildingPart) -> Option<String> {
        self.part_pieces(p).err()
    }

    /// Part `p`'s solid, piece by piece.
    pub(crate) fn part_solid(&self, p: &BuildingPart) -> Result<Vec<Vec<[P3; 3]>>, String> {
        Ok(self.part_pieces(p)?.into_iter().map(|piece| piece.tris).collect())
    }
}

/// What a listing shows of part `p`, element `e`, beside its own fields (`element_json`): the level it stands on, its host's
/// category and type, its layer's place in the last phase (from 1) and what the layer does, what it is made of, how thick it is,
/// its net area, net volume and mass or, when it is in conflict, why. A part's values are read from these by name (`schedule::fields` of `part`): by a schedule, a filter and Filter on a
/// selection.
pub(crate) fn json(m: &Model, e: &Element, p: &BuildingPart, extra: &mut Map<String, Value>) {
    extra.insert("level".into(), json!(m.level_of(e)));
    let host = m.elements.get(p.host);
    extra.insert("host_category".into(), json!(host.map(Element::category)));
    let host_type = match host {
        Some(Element::Component(c)) => Some(c.type_name.as_str()),
        Some(host) => layers_of(m, host).map(|(_, name, _)| name),
        None => None,
    };
    if let Some(name) = host_type {
        extra.insert("host_type".into(), json!(name));
    }
    if let Ok(Some((k, layer))) = m.part_layer(p) {
        extra.insert("layer".into(), json!(k + 1));
        extra.insert("function".into(), json!(layer.function));
    }
    // Its own material is the field it holds; what it is made of, whichever says so, is shown under the same name.
    if let Some(material) = m.part_material(p) {
        extra.insert("material".into(), json!(material));
    }
    extra.insert("own_material".into(), json!(p.material.is_some()));
    if let Some(t) = m.part_thickness(p) {
        extra.insert("thickness".into(), json!(t));
    }
    match m.part_quantities(p) {
        // To the square and the cubic centimetre, and the gram: a patch of plaster is small.
        Ok((area, volume)) => {
            if let Some(area) = area {
                extra.insert("area_m2".into(), json!((area / 1e2).round() / 1e4));
            }
            extra.insert("volume_m3".into(), json!((volume / 1e3).round() / 1e6));
            if let Some(mass) = m.part_mass(p, area, volume) {
                extra.insert("mass_kg".into(), json!((mass * 1e3).round() / 1e3));
            }
        }
        Err(conflict) => {
            extra.insert("conflict".into(), json!(conflict));
        }
    }
}

/// The parts among the elements `made` of `from` here (its ids there, and here) that are layers of a type this project had
/// already, under its name and with layers of its own: each made of the layer that is the same here ([`same_layers`]), if one is
/// and the element has no part of it.
pub(crate) fn settle_layers(to: &mut Model, from: &Model, made: &BTreeMap<Id, Id>) {
    let mut found = Vec::new();
    for (there, here) in made {
        let (Some(Element::Part(was)), Some(Element::Part(p))) = (from.elements.get(*there), to.elements.get(*here)) else { continue };
        let Source::Layer(guid) = p.source else { continue };
        let old = from.elements.get(was.host).and_then(|e| layers_of(from, e));
        let new = to.elements.get(p.host).and_then(|e| layers_of(to, e));
        let (Some((_, _, old)), Some((_, _, new))) = (old, new) else { continue };
        if new.iter().any(|l| l.guid == guid) {
            continue;
        }
        let same = same_layers(&old, &new).into_iter().find(|(i, _)| old.get(*i).is_some_and(|l| l.guid == guid));
        let Some(layer) = same.and_then(|(_, j)| new.get(j)) else { continue };
        let source = Source::Layer(layer.guid);
        let has = to.parts_of(p.host).into_iter().any(|id| matches!(to.elements.get(id), Some(Element::Part(o)) if o.source == source));
        if !has {
            found.push((*here, BuildingPart { source, ..p.clone() }));
        }
    }
    for (id, p) in found {
        to.elements.insert(id, Element::Part(p));
    }
}

/// Whether layer `k` of a wall's `layers` (from its exterior in), or of a ceiling's (from its top down), lies past its
/// structure: past the last structure layer, or with none, past the first of the thickest.
fn interior(layers: &[Layer], k: usize) -> bool {
    let thickest = || layers.iter().enumerate().max_by(|a, b| a.1.thickness.total_cmp(&b.1.thickness).then(b.0.cmp(&a.0))).map(|(i, _)| i);
    layers.iter().rposition(|l| l.function == Function::Structure).or_else(thickest).is_some_and(|core| k > core)
}
