//! Dividing and uniting rooms by phase: a floor, a ceiling or a wall stays one element, and
//! the boundary that moves by phase is an outline snapshot beside its composition snapshot
//! ([`OutlineSnapshot`]). Drawing a wall in a later phase across an existing floor divides it
//! in that phase; demolishing or deleting the wall unites the regions again; moving the wall
//! moves the frontier and each region keeps its own composition by the room it is. The cut's
//! geometry is at the finished faces of the walls standing in that phase, as an element's
//! own instance composition is drawn and counted: a cell never runs under a wall. The area
//! a room and its cell are named by follows the measure the project takes room areas by
//! (Room Area Computation: centre line, finished face, or by wall) — the named measure and
//! the drawn geometry are two readings of the one division, never one boundary serving both.
//! An open area needs no wall closed around it: the room separator that delimits it
//! (ceramic at the barbecue, grass over the rest of the yard) bounds a room there, and
//! that room is configured like any other — the command is centred on the room
//! ([`room_surfaces`]): selecting the room opens its finishes, the floor, ceiling, wall
//! faces, beams and columns that delimit it, configured once per room and phase instead
//! of element by element. A wall's stretch carries a finish per face, so a wall creating
//! a room on one side and facing two rooms on the other takes tile to one stretch and
//! paint to the next. Named regions drawn inside a slab by an earlier version still read
//! and recut as they did; new ones are delimited with the room separator instead.
//! Without a snapshot an element is one region exactly as it always was, and a project with
//! no snapshot and no wall drawn in a later phase pays nothing here.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::engine::Session;
use crate::geom::{self, P2, Region};
use crate::ids::Changed;
use crate::model::{
    Element, Function, Guid, Id, Layer, LayerStatus, MemberSide, Model, OutlineRegion, OutlineSnapshot, RoomArea, TOL, WallFace,
};
use crate::phasing::{self, Status};

/// The outline snapshots element `e` carries, where it is one that can: a floor, a ceiling
/// or a wall.
pub fn outlines_of(e: &Element) -> Option<&Vec<OutlineSnapshot>> {
    match e {
        Element::Floor(f) => Some(&f.outlines),
        Element::Ceiling(c) => Some(&c.outlines),
        Element::Wall(w) => Some(&w.outlines),
        _ => None,
    }
}

fn outlines_mut(e: &mut Element) -> Option<&mut Vec<OutlineSnapshot>> {
    match e {
        Element::Floor(f) => Some(&mut f.outlines),
        Element::Ceiling(c) => Some(&mut c.outlines),
        Element::Wall(w) => Some(&mut w.outlines),
        _ => None,
    }
}

/// The outline snapshot in force for `e` in `phase` (none: the last phase), inherited
/// forward from the latest snapshot at or before it.
pub fn outline_at<'a>(m: &Model, e: &'a Element, phase: Option<&str>) -> Option<&'a OutlineSnapshot> {
    let phase = m.floor_phase(phase)?;
    OutlineSnapshot::at(outlines_of(e)?, &m.phases, phase)
}

/// The regions `e` is cut into in `phase` (none: the last phase); none, it is one region.
pub fn regions_at<'a>(m: &Model, e: &'a Element, phase: Option<&str>) -> Option<&'a [OutlineRegion]> {
    outline_at(m, e, phase).map(|s| s.regions.as_slice())
}

/// The regions of `outlines` in force in `phase` (none: the last phase).
pub fn regions_of<'a>(m: &Model, outlines: &'a [OutlineSnapshot], phase: Option<&str>) -> Option<&'a [OutlineRegion]> {
    OutlineSnapshot::at(outlines, &m.phases, m.floor_phase(phase)?).map(|s| s.regions.as_slice())
}

/// The element's own build-up in `phase`, which a region without one of its own uses.
pub fn element_layers<'a>(m: &'a Model, e: &'a Element, phase: Option<&str>) -> Cow<'a, [Layer]> {
    match e {
        Element::Floor(f) => m.floor_layers_at(f, phase),
        Element::Ceiling(c) => m.ceiling_layers_at(c, phase),
        Element::Wall(w) => m.wall_layers_at(w, phase),
        _ => Cow::Borrowed(&[]),
    }
}

/// The build-up a slab region without one of its own inherits in `phase`, and the
/// seed its editor starts from: the element's composition as its own editor seeds
/// it, implicit structure and all. A generic type holds only its thickness and no
/// layers, so inheriting the raw layers inherited nothing — the cell opened with
/// no layers to edit from, and standing in the division it had no depth: applying
/// one room's finish made every other room's floor vanish in 3D, a sheet of no
/// thickness at the slab's top, while the remainder under the walls kept the
/// type's depth. A snapshot standing demolished whole still seeds empty, as the
/// element's editor has it; that emptiness is the designer's, not the type's.
pub fn element_seed(m: &Model, e: &Element, phase: Option<&str>) -> Vec<Layer> {
    let Some(phase) = m.floor_phase(phase) else { return element_layers(m, e, phase).into_owned() };
    match e {
        Element::Floor(f) => match m.types.floor.get(&f.type_name) {
            Some(ty) => f.seeded_layers(&m.phases, phase, ty),
            None => Vec::new(),
        },
        Element::Ceiling(c) => match m.types.ceiling.get(&c.type_name) {
            Some(ty) => c.seeded_layers(&m.phases, phase, ty),
            None => Vec::new(),
        },
        _ => element_layers(m, e, Some(phase)).into_owned(),
    }
}

/// A region's own build-up as it stands in a later phase than the one it was written
/// in: a layer marked demolished there is gone, and a `new` mark belongs to its own
/// phase, so what stands on is existing work — as an element's composition snapshot
/// is seeded forward.
pub fn standing_layers(layers: &[Layer]) -> Vec<Layer> {
    layers.iter().filter(|layer| !layer.demolished).map(|layer| Layer { new: false, ..layer.clone() }).collect()
}

/// Regions carried into a later phase than the snapshot they were written in, each
/// own build-up standing on there ([`standing_layers`]): cloning an inherited
/// division to write a later phase's snapshot must not resurrect a layer demolished
/// in the earlier one as demolished again, nor mark it new twice.
pub fn standing_regions(regions: &[OutlineRegion]) -> Vec<OutlineRegion> {
    regions
        .iter()
        .map(|region| OutlineRegion {
            layers: region.layers.as_ref().map(|layers| standing_layers(layers)),
            exterior_layers: region.exterior_layers.as_ref().map(|layers| standing_layers(layers)),
            interior_layers: region.interior_layers.as_ref().map(|layers| standing_layers(layers)),
            ..region.clone()
        })
        .collect()
}

/// The layers of a wall build-up outside its structure on `face`, in the wall's layer
/// order: what a stretch's face finish is seeded with and replaces. A build-up with no
/// structure layer is all core, so both faces seed empty and a finish is added outside it.
pub fn wall_face_seed(layers: &[Layer], face: WallFace) -> Vec<Layer> {
    let (first, last) = core_range(layers);
    match face {
        WallFace::Exterior => layers[..first].to_vec(),
        WallFace::Interior => layers[last..].to_vec(),
    }
}

/// Where a wall build-up's core stands in its layer order: the first structure layer to
/// past the last, or the whole build-up where it has no structure layer.
fn core_range(layers: &[Layer]) -> (usize, usize) {
    let first = layers.iter().position(|l| l.function == Function::Structure);
    let last = layers.iter().rposition(|l| l.function == Function::Structure);
    match (first, last) {
        (Some(first), Some(last)) => (first, last + 1),
        _ => (0, layers.len()),
    }
}

/// A wall stretch's effective build-up: the element's, with each face's own finish where
/// the designer gave the stretch one, the structure and core untouched between them.
fn wall_region_layers(base: &[Layer], region: &OutlineRegion, inherited: bool) -> Vec<Layer> {
    let (first, last) = core_range(base);
    let face = |layers: &Option<Vec<Layer>>, seed: &[Layer]| match layers {
        Some(layers) if inherited => standing_layers(layers),
        Some(layers) => layers.clone(),
        None => seed.to_vec(),
    };
    let mut out = face(&region.exterior_layers, &base[..first]);
    out.extend_from_slice(&base[first..last]);
    out.extend(face(&region.interior_layers, &base[last..]));
    out
}

/// The build-up `region` stands with in `phase`: its own where the designer gave it one,
/// else the element's composition there. A region's own build-up written in an earlier
/// phase stands in this one without its demolished layers and with no `new` mark
/// ([`standing_layers`]); in its snapshot's own phase it stands as written, demolished
/// layer and all, drawn demolished there. A wall stretch stands with the element's
/// build-up and each face's own finish in place of the element's there.
pub fn region_layers<'a>(m: &'a Model, e: &'a Element, region: &'a OutlineRegion, phase: Option<&str>) -> Cow<'a, [Layer]> {
    let inherited = m.floor_phase(phase).is_some_and(|phase| outline_at(m, e, Some(phase)).is_some_and(|snapshot| snapshot.phase != phase));
    if region.span.is_some() {
        if !region.has_own() {
            return element_layers(m, e, phase);
        }
        let base = element_layers(m, e, phase);
        return Cow::Owned(wall_region_layers(&base, region, inherited));
    }
    match &region.layers {
        Some(layers) => {
            if inherited && layers.iter().any(|layer| layer.demolished || layer.new) {
                Cow::Owned(standing_layers(layers))
            } else {
                Cow::Borrowed(layers)
            }
        }
        None => Cow::Owned(element_seed(m, e, phase)),
    }
}

/// The finish layers a region is edited with: a slab region's own build-up (or the
/// element's, where it has none), a wall stretch's own finish on `face` (or the element's
/// layers outside the structure there). `element_layers` is the element's build-up in the
/// phase, pending edits included, as the dialog seeds the whole element.
pub fn region_seed(region: &OutlineRegion, face: Option<WallFace>, element_layers: &[Layer], inherited: bool) -> (bool, Vec<Layer>) {
    match face {
        Some(face) => match region.face_layers(face) {
            Some(layers) if inherited => (true, standing_layers(layers)),
            Some(layers) => (true, layers.clone()),
            None => (false, wall_face_seed(element_layers, face)),
        },
        None => match &region.layers {
            Some(layers) if inherited => (true, standing_layers(layers)),
            Some(layers) => (true, layers.clone()),
            None => (false, element_layers.to_vec()),
        },
    }
}

/// Which region of an element a composition belongs to, across phases and recuts: the
/// room whose space it is, by GUID, or the name of a finish region drawn inside the
/// element, or neither — the rest outside every room, a new room to design. On a wall,
/// the room against one face of a stretch and that face: the same wall facing two rooms
/// on one side and one on the other is three finishes, not one. The same identity the
/// outline snapshot preserves a region's composition by.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RegionKey {
    pub room: Option<Guid>,
    pub name: Option<String>,
    pub face: Option<WallFace>,
}

impl RegionKey {
    pub fn of(region: &OutlineRegion) -> Self {
        Self { room: region.room, name: region.name.clone(), face: None }
    }

    /// A wall stretch's face, by the room against it.
    pub fn of_face(region: &OutlineRegion, face: WallFace) -> Self {
        Self { room: region.face_room(face), name: None, face: Some(face) }
    }

    pub fn matches(&self, region: &OutlineRegion) -> bool {
        match self.face {
            Some(face) => region.span.is_some() && region.face_room(face) == self.room && region.name.is_none(),
            None => region.span.is_none() && self.room == region.room && self.name == region.name,
        }
    }

    /// The rest outside every room: no room, no drawn name, no wall face.
    pub fn is_rest(&self) -> bool {
        self.room.is_none() && self.name.is_none() && self.face.is_none()
    }
}

/// One region's composition as edited in a sitting: the phase it is written in, which
/// region, and its own build-up there — none, it goes back to the element's composition.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionCompositionEdit {
    pub phase: String,
    pub key: RegionKey,
    pub layers: Option<Vec<Layer>>,
}

/// One sitting of configuring an element's regions, beside the draft of its whole
/// composition and in whatever order the designer visits phases and regions: only a
/// region actually changed from what it was seeded with is held as edited, and a phase
/// or region merely looked at is seeded afresh every time it is entered, from the
/// regions edited so far and the snapshots already in the model. Apply writes the
/// edited regions in phase order, so an edit made in a later phase first and one made
/// in an earlier phase after it land as the same snapshots either way round.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegionCompositionDraft {
    edited: Vec<RegionCompositionEdit>,
    /// What the region being shown was seeded with: its phase, which region, whether
    /// the build-up is its own, and the layers as shown.
    shown: Option<(String, RegionKey, bool, Vec<Layer>)>,
}

impl RegionCompositionDraft {
    /// The build-up to show for `key` in `phase`, and whether it is the region's own:
    /// the edit made there earlier in this sitting where there is one, else an own
    /// build-up edited in an earlier phase of the sitting standing on into this one,
    /// else the region's own build-up in the outline snapshot in force, else the
    /// element's composition there (`element_layers`, as the dialog seeds the whole
    /// element in that phase, its own pending edits included) — a region without a
    /// composition of its own uses the element's, and says so.
    pub fn enter(&mut self, m: &Model, e: &Element, phase: &str, key: &RegionKey, element_layers: &[Layer]) -> (bool, Vec<Layer>) {
        let at = m.phases.iter().position(|p| p == phase);
        let pending = self
            .edited
            .iter()
            .filter(|edit| &edit.key == key)
            .filter_map(|edit| m.phases.iter().position(|p| p == &edit.phase).map(|i| (i, edit)))
            .filter(|(i, _)| at.is_some_and(|at| *i <= at))
            .max_by_key(|(i, _)| *i)
            .map(|(_, edit)| edit);
        let seed = match key.face {
            Some(face) => wall_face_seed(element_layers, face),
            None => element_layers.to_vec(),
        };
        let (own, layers) = match pending {
            Some(edit) if edit.phase == phase => match &edit.layers {
                Some(layers) => (true, layers.clone()),
                None => (false, seed),
            },
            Some(edit) => match &edit.layers {
                Some(layers) => (true, standing_layers(layers)),
                None => (false, seed),
            },
            None => match outline_at(m, e, Some(phase))
                .and_then(|snapshot| snapshot.regions.iter().find(|region| key.matches(region)).map(|region| (snapshot, region)))
            {
                Some((snapshot, region)) => region_seed(region, key.face, element_layers, snapshot.phase != phase),
                None => (false, seed),
            },
        };
        self.shown = Some((phase.to_string(), key.clone(), own, layers.clone()));
        (own, layers)
    }

    /// Leaving the region being shown as it now stands: changed from its seed, it is
    /// held as edited in this sitting — giving a region a composition of its own where
    /// it used the element's is a change even with the layers untouched, and taking
    /// its own away is one too; unchanged, nothing is held for it, so entering it
    /// again seeds it afresh from what has been edited by then.
    pub fn leave(&mut self, phase: &str, key: &RegionKey, own: bool, layers: Vec<Layer>) {
        self.edited.retain(|edit| !(edit.phase == phase && &edit.key == key));
        if self.shown.as_ref() != Some(&(phase.to_string(), key.clone(), own, layers.clone())) {
            self.edited.push(RegionCompositionEdit { phase: phase.to_string(), key: key.clone(), layers: own.then_some(layers) });
        }
        self.shown = None;
    }

    /// Whether the region being shown, as it now stands, differs from its seed.
    pub fn changed(&self, phase: &str, key: &RegionKey, own: bool, layers: &[Layer]) -> bool {
        self.shown.as_ref().is_none_or(|(shown_phase, shown_key, shown_own, shown_layers)| {
            shown_phase != phase || shown_key != key || *shown_own != own || shown_layers.as_slice() != layers
        })
    }

    /// Whether a region stands with a composition of its own in `phase`, counting the
    /// edits made so far in this sitting: for the selector to say which regions have
    /// one before they are opened.
    pub fn own_at(&self, m: &Model, e: &Element, phase: &str, key: &RegionKey) -> bool {
        let at = m.phases.iter().position(|p| p == phase);
        if let Some(edit) = self
            .edited
            .iter()
            .filter(|edit| &edit.key == key)
            .filter_map(|edit| m.phases.iter().position(|p| p == &edit.phase).map(|i| (i, edit)))
            .filter(|(i, _)| at.is_some_and(|at| *i <= at))
            .max_by_key(|(i, _)| *i)
            .map(|(_, edit)| edit)
        {
            return edit.layers.is_some();
        }
        outline_at(m, e, Some(phase)).and_then(|snapshot| snapshot.regions.iter().find(|region| key.matches(region))).is_some_and(
            |region| match key.face {
                Some(face) => region.face_layers(face).is_some(),
                None => region.layers.is_some(),
            },
        )
    }

    /// Whether nothing was edited in this sitting.
    pub fn is_empty(&self) -> bool {
        self.edited.is_empty()
    }

    /// The regions edited in this sitting, in phase order, for Apply to write. A phase
    /// or region merely looked at is not among them and is never written.
    pub fn edited_in_phase_order(&self, phases: &[String]) -> Vec<RegionCompositionEdit> {
        let mut edited = self.edited.clone();
        edited.sort_by_key(|edit| phases.iter().position(|p| p == &edit.phase).unwrap_or(usize::MAX));
        edited
    }
}

/// What each of `region`'s layers is in `phase`, as a wall's are read
/// ([`Model::wall_layer_statuses_at`]): classified in the outline snapshot's own phase
/// against what stood in that region before it — the same room's region of the snapshot in
/// force in the phase before, else the element's build-up then. Inherited into a later
/// phase, a layer laid in the snapshot's phase stands as existing there.
pub fn region_statuses(m: &Model, e: &Element, region: &OutlineRegion, phase: Option<&str>) -> Vec<LayerStatus> {
    let layers = region_layers(m, e, region, phase);
    let Some(phase) = m.floor_phase(phase) else {
        return vec![LayerStatus::Existing; layers.len()];
    };
    // In a room the whole stretch has the phase, never a layer mark: the
    // virtual floor is born in the room's phase and goes when the room is
    // demolished, so a cell whose room is demolished in this phase is
    // demolished whole, and a layer's standing otherwise derives — one
    // standing as the element's is existing, one added or changed is new.
    // Marks an older sitting left on a cell's layers are not read here.
    let room_cell = region.span.is_none() && region.room.is_some();
    if room_cell
        && region.room.and_then(|guid| m.elements.get(guid)).is_some_and(|room| phasing::value(m, room, phasing::DEMOLISHED) == Some(phase))
    {
        return vec![LayerStatus::Demolished; layers.len()];
    }
    let layers: Cow<[Layer]> = if room_cell {
        Cow::Owned(layers.iter().map(|layer| Layer { new: false, demolished: false, ..layer.clone() }).collect())
    } else {
        layers
    };
    let Some(snapshot) = outline_at(m, e, Some(phase)).filter(|s| s.phase == phase) else {
        // No snapshot written in this phase: a cell standing with layers of
        // its own still derives against the element's build-up here.
        return if room_cell && region.layers.is_some() {
            crate::model::classify_layers(&layers, &element_seed(m, e, Some(phase)))
        } else {
            vec![LayerStatus::Existing; layers.len()]
        };
    };
    let _ = snapshot;
    let at = m.phases.iter().position(|p| p == phase).unwrap_or(0);
    let Some(before) = at.checked_sub(1).and_then(|i| m.phases.get(i)) else {
        // The first phase has nothing standing before it: a region's build-up there
        // is as drawn, existing work throughout unless a layer is marked demolished
        // or new, as the element's own snapshot is read.
        return crate::model::classify_layers(&layers, &layers);
    };
    let previous: Cow<[Layer]> = match regions_at(m, e, Some(before)).and_then(|regions| {
        regions.iter().find(|r| {
            r.has_own()
                && match (r.span, region.span) {
                    (Some([a, b]), Some([c, d])) => a - TOL <= (c + d) / 2.0 && (c + d) / 2.0 <= b + TOL,
                    (None, None) => r.room == region.room && r.name == region.name,
                    _ => false,
                }
        })
    }) {
        Some(old) => region_layers(m, e, old, Some(before)),
        None if region.span.is_none() => Cow::Owned(element_seed(m, e, Some(before))),
        None => element_layers(m, e, Some(before)),
    };
    crate::model::classify_layers(&layers, &previous)
}

/// The region of `e` in `phase` holding plan point `p`, where it has a snapshot there.
pub fn region_holding<'a>(m: &Model, e: &'a Element, phase: Option<&str>, p: P2) -> Option<&'a OutlineRegion> {
    let regions = regions_at(m, e, phase)?;
    match e {
        Element::Wall(w) => {
            let dir = (w.end - w.start).unit();
            let t = (p - w.start).dot(dir);
            regions.iter().find(|r| r.span.is_some_and(|[from, to]| from - TOL <= t && t <= to + TOL))
        }
        _ => regions.iter().find(|r| geom::contains(&r.boundary, p) && !r.openings.iter().any(|o| geom::contains(o, p))),
    }
}

/// The phase index an element was made in: its `Phase Created`, the first phase without one.
fn created_at(m: &Model, e: &Element) -> usize {
    phasing::value(m, e, phasing::CREATED).and_then(|n| phasing::index(m, n)).unwrap_or(0)
}

/// Why `e` may not be cut into regions, where it may not: said so it can be put right. An
/// automatic activation that meets one of these simply does not activate; the explicit
/// command refuses naming it, and nothing already standing is broken either way.
pub fn refusal(m: &Model, e: &Element) -> Option<String> {
    match e {
        Element::Floor(f) => {
            if !f.shape.is_empty() {
                return Some(
                    "a floor with a shaped top (shape points or split lines) is not cut into room regions; \
                     its falls are one surface, so give the whole floor its composition by phase instead"
                        .into(),
                );
            }
            if f.slope != 0.0 || f.arrow.is_some() {
                return Some(
                    "a sloped floor is not cut into room regions; its slope is one surface, so give the \
                     whole floor its composition by phase instead"
                        .into(),
                );
            }
            None
        }
        Element::Ceiling(c) => {
            if c.sloped() {
                return Some(
                    "a sloped ceiling is not cut into room regions; its slopes are one surface, so give \
                     the whole ceiling its composition by phase instead"
                        .into(),
                );
            }
            None
        }
        Element::Wall(w) => {
            if w.arc != 0.0 {
                return Some(
                    "a curved wall is not cut into room regions along its line; give the whole wall its composition by phase instead"
                        .into(),
                );
            }
            if m.types.wall.get(&w.type_name).is_some_and(|t| t.curtain.is_some()) {
                return Some("a curtain wall has no layer composition to version by room; it is not cut into regions".into());
            }
            None
        }
        _ => Some(format!("a {} is not cut into room regions; a floor, a ceiling or a wall is", e.category())),
    }
}

/// A room of a level as a phase has it: its identity and its boundary on one
/// measure (`basis`), of the walls standing then.
struct RoomInPhase {
    guid: Guid,
    region: Region,
    /// Its bottom and top: which slab faces it, a floor at its base and a
    /// ceiling at its top, whatever level either was drawn on.
    base: f64,
    top: f64,
}

/// The rooms on `level` standing in the phase at `at`, each with its boundary
/// on `basis`, the wall rings that measure closes and the separators standing
/// then run on to its lines. Which basis is the caller's to say, and the two
/// readings of a division differ exactly here: the geometry a cell is drawn
/// and counted with is cut at the finished faces ([`RoomArea::Finish`]),
/// whatever the project measures room areas by, so a cell never runs under a
/// wall; the area a room and its cell are named by is read on the project's
/// Room Area Computation. Walls made in a later phase do
/// not bound it yet and walls taken down in an earlier one no longer do; a wall demolished
/// in this phase still stands in it, as it is drawn. (The rooms' own boundary in a phase,
/// [`crate::rooms::Rooms::bound_in_phase`], follows the walls' compositions then but not
/// which walls stand then, so the plan is found the same way here, of the walls standing.)
type RoomsInPhase = (Vec<RoomInPhase>, Vec<Vec<P2>>, Vec<(P2, P2)>);

fn rooms_in_phase(m: &Model, level: Guid, at: usize, basis: RoomArea) -> RoomsInPhase {
    let phase = m.phases.get(at).map(String::as_str);
    // On the centre-line measure no wall ring closes (`room_rings_in_phase`):
    // a boundary there runs through the walls' bodies, which is the named
    // measure, never the geometry. At the finished faces every standing
    // wall's ring is here, and a face inside one is under the wall.
    let rings: Vec<(Id, Vec<P2>)> = m
        .room_rings_in_phase(level, basis, None, phase)
        .into_iter()
        .filter(|(id, _)| m.elements.get(*id).is_some_and(|e| phasing::standing(m, e, at)))
        .collect();
    // The separators standing in this phase — one made in a later phase does
    // not divide this one yet — with each end run on to the finished face it meets, as
    // the room plan runs it: a separator is a limit wherever it is drawn,
    // and it cuts a floor or a ceiling into finish regions where no room is
    // closed on either side.
    let raw: Vec<(P2, P2)> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::RoomSeparator(rs) if m.same(rs.level, level) && phasing::standing(m, e, at) => Some((rs.start, rs.end)),
            _ => None,
        })
        .collect();
    // The limits a separator's end runs on to are the lines of this measure
    // in this phase — centre lines, finished faces or each wall's own — so a
    // separator drawn to a face closes the division on the same base the
    // room's boundary is found on.
    let limits: Vec<(P2, P2)> = m.room_lines_in_phase(level, basis, None, phase);
    let separators = crate::model::extend_separators(&raw, &limits);
    // Each room's boundary is the room's own, in this phase, found among the
    // walls, columns and separators standing then, on this measure: the same
    // perimeter selecting the room demarcates where the measure is the
    // project's, and that perimeter at the finished faces where the geometry
    // is cut. A parallel finding of it here diverged from the room's — the
    // yard one area here and two in the plan, a demolished room still taking
    // the new room's space — so there is one perimeter, the room's, read on
    // the measure the caller asked for.
    let look = crate::rooms::Rooms::new(m);
    let mut rooms = Vec::new();
    for (id, e) in &m.elements {
        let Element::Room(r) = e else { continue };
        if !m.same(r.level, level) || !phasing::standing(m, e, at) {
            continue;
        }
        if let Ok(region) = look.bound_in_phase(r, basis, phase)
            && let Some(guid) = m.elements.guid(*id)
        {
            let (base, top) = m.room_span(r);
            rooms.push(RoomInPhase { guid, region, base, top });
        }
    }
    (rooms, rings.into_iter().map(|(_, ring)| ring).collect(), separators)
}

/// Whether segment `a`-`b` properly crosses segment `c`-`d`: they meet at a point inside
/// both, not at an end and not along each other.
fn crosses(a: P2, b: P2, c: P2, d: P2) -> bool {
    let side = |p: P2, q: P2, r: P2| (q - p).cross(r - p);
    let (s1, s2, s3, s4) = (side(a, b, c), side(a, b, d), side(c, d, a), side(c, d, b));
    let eps = 1.0;
    ((s1 > eps && s2 < -eps) || (s1 < -eps && s2 > eps)) && ((s3 > eps && s4 < -eps) || (s3 < -eps && s4 > eps))
}

/// A point well inside `ring`, less its `holes`.
fn sample(ring: &[P2], holes: &[Vec<P2>]) -> Option<P2> {
    geom::inner_point(&Region { outer: ring.to_vec(), holes: holes.to_vec() }).or_else(|| {
        let c = geom::centroid(ring);
        (geom::contains(ring, c) && !holes.iter().any(|h| geom::contains(h, c))).then_some(c)
    })
}

/// The regions a floor or a ceiling is cut into in the phase at `at`, geometry only: the
/// arrangement of its outline and openings with the rooms' boundaries on `basis`. The
/// division itself is always cut at the finished faces ([`RoomArea::Finish`]), where a
/// face inside a wall standing then is under the wall and is no region; read on the
/// project's Room Area Computation instead, the same arrangement is only the measure a
/// cell is named by, and nothing is drawn or counted from it. A face in
/// no room is the rest, a region of its own to design. Slivers of no area are dropped.
/// A drawn finish region carried into a recut: its name and the boundary drawn for it.
type Drawn = (String, Vec<P2>, Vec<Vec<P2>>);

fn slab_regions(m: &Model, id: Id, e: &Element, at: usize, drawn: &[Drawn], basis: RoomArea) -> Result<Vec<OutlineRegion>, String> {
    let phase = m.phases.get(at).map(String::as_str);
    let (level, boundary, openings, z) = match e {
        // The face the room stands on or under, in this phase.
        Element::Floor(f) => (f.level, &f.boundary, &f.openings, m.floor_top_at(f, phase).z),
        Element::Ceiling(c) => (c.level, &c.boundary, &c.openings, m.elevation(c.level) + m.ceiling_bottom_offset_at(c, phase)),
        _ => return Err(refusal(m, e).unwrap_or_else(|| "not a floor or a ceiling".into())),
    };
    // The rooms this slab faces, of every level: a floor drawn on the yard
    // level with an offset up to the house level is the bedroom's floor
    // there, and reading only its own level's rooms left that part of the
    // bedroom out of the division — a tooth of the element's own finish
    // standing in the room, its area missing from the room's floor. A floor
    // faces a room whose base its top is at, a ceiling one whose top its
    // underside is at, within the same reach the surface list takes.
    let mut rooms: Vec<RoomInPhase> = Vec::new();
    let mut wall_rings: Vec<Vec<P2>> = Vec::new();
    let mut separators: Vec<(P2, P2)> = Vec::new();
    for (level_id, element) in &m.elements {
        if !matches!(element, Element::Level(_)) {
            continue;
        }
        let Some(guid) = m.elements.guid(*level_id) else { continue };
        let (level_rooms, rings, level_separators) = rooms_in_phase(m, guid, at, basis);
        let faced: Vec<RoomInPhase> = level_rooms
            .into_iter()
            .filter(|room| {
                let limit = if matches!(e, Element::Floor(_)) { room.base } else { room.top };
                (z - limit).abs() <= SURFACE_AT_ROOM_LIMIT
            })
            .collect();
        if guid != level && faced.is_empty() {
            continue;
        }
        for room in faced {
            if !rooms.iter().any(|r| r.guid == room.guid) {
                rooms.push(room);
            }
        }
        wall_rings.extend(rings);
        separators.extend(level_separators);
    }
    // The shafts cutting it in this phase: one wholly in a region is a hole in it, one
    // crossing a room boundary is refused, naming it.
    let mut holes: Vec<Vec<P2>> = openings.clone();
    for (shaft_id, se) in &m.elements {
        let Element::Shaft(sh) = se else { continue };
        if phasing::status(m, se, at).is_none() {
            continue;
        }
        let (bottom, top) = m.span(sh.level, sh.base_offset, sh.top_level, sh.height);
        if !(bottom - TOL <= z && z <= top + TOL) {
            continue;
        }
        let Some(p) = sample(&sh.boundary, &sh.openings) else { continue };
        if !geom::contains(boundary, p) {
            continue;
        }
        let crossing = geom::ring_edges(&sh.boundary).any(|(a, b)| {
            rooms
                .iter()
                .flat_map(|r| std::iter::once(&r.region.outer).chain(&r.region.holes))
                .flat_map(|ring| geom::ring_edges(ring))
                .any(|(c, d)| crosses(a, b, c, d))
        });
        if crossing {
            return Err(format!(
                "shaft {shaft_id} crosses a room boundary in this phase, so {} {id} is not cut into regions; \
                 move the shaft wholly into one room or give the whole element its composition by phase",
                e.category()
            ));
        }
        holes.push(sh.boundary.clone());
    }
    // An opening crossing a room boundary likewise: it would belong to two regions.
    for opening in openings {
        let crossing = geom::ring_edges(opening).any(|(a, b)| {
            rooms
                .iter()
                .flat_map(|r| std::iter::once(&r.region.outer).chain(&r.region.holes))
                .flat_map(|ring| geom::ring_edges(ring))
                .any(|(c, d)| crosses(a, b, c, d))
        });
        if crossing {
            return Err(format!(
                "an opening of {} {id} crosses a room boundary in this phase, so it is not cut into regions; \
                 move the opening wholly into one room or give the whole element its composition by phase",
                e.category()
            ));
        }
    }
    let mut lines: Vec<(P2, P2)> = geom::ring_edges(boundary).collect();
    for hole in &holes {
        lines.extend(geom::ring_edges(hole));
    }
    for room in &rooms {
        lines.extend(geom::ring_edges(&room.region.outer));
        for hole in &room.region.holes {
            lines.extend(geom::ring_edges(hole));
        }
    }
    // Separators and drawn finish boundaries cut the slab whether or not a room is
    // closed around either side: ceramic at the barbecue, grass over the rest.
    lines.extend(separators);
    // The physical walls standing in this phase at the slab's face cut the
    // arrangement at their finished faces, whether or not they bound a room
    // here: a cell never runs under a wall, as an element's own instance
    // composition is drawn. The room boundary alone does not say that — a
    // room on one side gives one face, a wall with Room Bounding off or
    // below the computation height gives none, a frozen room gives the
    // faces as they stood when it froze — so the wall's own outline in
    // this phase, faces from its composition then, is a line of the
    // arrangement and the face under it is no region. A passage with no
    // leaf is cut out of it, as the room lines have it, so the cell
    // crosses the vão and stops at its jambs. Only the geometry is cut
    // this way; read on the project's measure, the arrangement is the
    // named area and reaches where that measure reaches.
    if basis == RoomArea::Finish {
        let mut wall_lines: Vec<(P2, P2)> = Vec::new();
        for (wall_id, we) in &m.elements {
            let Element::Wall(w) = we else { continue };
            if w.panel_of.is_some() || !phasing::standing(m, we, at) {
                continue;
            }
            if m.base_z(w) > z + TOL || m.top_z(w) < z - TOL {
                continue;
            }
            let ring = crate::walls::outline_filtered_in_phase(m, *wall_id, None, &|_| true, phase);
            if ring.len() < 3 || geom::area(&ring).abs() <= TOL * TOL {
                continue;
            }
            // A wall nowhere near this slab cuts nothing of it.
            if !ring.iter().any(|q| geom::contains(boundary, *q))
                && !boundary.iter().any(|q| geom::contains(&ring, *q))
                && !geom::ring_edges(&ring).any(|(a, b)| geom::ring_edges(boundary).any(|(c, d)| crosses(a, b, c, d)))
            {
                continue;
            }
            wall_rings.push(ring.clone());
            wall_lines.extend(geom::ring_edges(&ring));
        }
        lines.extend(m.cut_passages(level, phase, wall_lines));
    }
    for (_, boundary, openings) in drawn {
        lines.extend(geom::ring_edges(boundary));
        for hole in openings {
            lines.extend(geom::ring_edges(hole));
        }
    }
    let mut regions = Vec::new();
    // The faces as regions, each less the islands standing inside it: a room
    // boundary at the finished faces stands inside the slab's own outline,
    // and reading the outline's face whole beside the room's cell counted
    // the cell twice — the sample house's floor listed its new room at
    // 34.91 m² and the whole 70 m² floor as the same room again, and
    // applying a finish there painted the house entire. Less its islands,
    // the outline's region is the rest around the cells, and the cells and
    // the rest together are the element, neither more nor less.
    for face in geom::Faces::new(geom::faces(&lines, TOL)).regions(TOL) {
        if face.area() <= TOL * TOL {
            continue;
        }
        let Some(p) = geom::inner_point(&face) else { continue };
        if !geom::contains(boundary, p) || holes.iter().any(|h| geom::contains(h, p)) {
            continue;
        }
        // A face wholly inside a wall's ring is under the wall, no region.
        if wall_rings.iter().any(|ring| {
            face.outer
                .iter()
                .all(|q| geom::contains(ring, *q) || geom::ring_edges(ring).any(|(a, b)| geom::dist_to_segment(*q, a, b) <= TOL))
        }) {
            continue;
        }
        // A drawn finish region first: the designer delimited it on purpose, inside a
        // room or with no room at all. Then the room, then the rest.
        let name = drawn
            .iter()
            .find(|(_, boundary, openings)| geom::contains(boundary, p) && !openings.iter().any(|o| geom::contains(o, p)))
            .map(|(name, _, _)| name.clone());
        let room = if name.is_some() { None } else { rooms.iter().find(|r| crate::model::region_holds(&r.region, p)).map(|r| r.guid) };
        // A residual sliver of rest — the hairline a finished face leaves against a
        // join or a threshold — is no region to design: it would sit in the selector
        // as a Rest of 0.0 m² beside the real ones, saying nothing. It stands with
        // the element's composition, as what no region covers does.
        if room.is_none() && name.is_none() && face.area() < 10_000.0 {
            continue;
        }
        // The rest that lies wholly under the walls standing here is no region
        // either: the frame between the finished faces and the slab's outline
        // at the wall centre lines. It stands with the element's composition,
        // as what no region covers does, and the takeoff counts it there.
        if room.is_none() && name.is_none() && wall_rings.iter().any(|ring| geom::contains(ring, p)) {
            let mut pieces = vec![face.outer.clone()];
            for hole in &face.holes {
                pieces = crate::walls::minus(&pieces, hole);
            }
            for ring in &wall_rings {
                pieces = crate::walls::minus(&pieces, ring);
            }
            if pieces.iter().map(|piece| geom::area(piece).abs()).sum::<f64>() < 10_000.0 {
                continue;
            }
        }
        let mut own_holes: Vec<Vec<P2>> = face.holes.clone();
        own_holes.extend(
            holes
                .iter()
                .filter(|h| {
                    sample(h, &[]).is_some_and(|q| geom::contains(&face.outer, q) && !face.holes.iter().any(|hole| geom::contains(hole, q)))
                })
                .cloned(),
        );
        regions.push(OutlineRegion { room, name, boundary: crate::commands::tidy(&face.outer), openings: own_holes, ..Default::default() });
    }
    // The strip where a demolished room-bounding wall stood, between two
    // ceiling parts drawn to its faces: after demolition it is ceiling
    // again, closing into the room over it — assigned to one part only
    // (the first by id of the parts touching it from either side), so it
    // is counted once. Before demolition the wall limits and no strip
    // closes; a wall that never bounded rooms closes nothing. A floor
    // needs none of this: the slab runs under the wall whole.
    if matches!(e, Element::Ceiling(_)) {
        let ceilings: Vec<_> = m
            .elements
            .iter()
            .filter_map(|(cid, ce)| match ce {
                Element::Ceiling(c) if !c.sloped() => {
                    Some((*cid, c.boundary.clone(), c.openings.clone(), m.elevation(c.level) + m.ceiling_bottom_offset_at(c, phase)))
                }
                _ => None,
            })
            .filter(|(_, _, _, cz)| (cz - z).abs() <= SURFACE_AT_ROOM_LIMIT)
            .collect();
        let seg_dist = |a: P2, b: P2, c: P2, d: P2| -> f64 {
            if crosses(a, b, c, d) {
                0.0
            } else {
                geom::dist_to_segment(a, c, d)
                    .min(geom::dist_to_segment(b, c, d))
                    .min(geom::dist_to_segment(c, a, b))
                    .min(geom::dist_to_segment(d, a, b))
            }
        };
        for (wall_id, we) in &m.elements {
            let Element::Wall(w) = we else { continue };
            if !w.room_bounding || w.panel_of.is_some() || w.arc != 0.0 {
                continue;
            }
            let Some(demolished) = phasing::value(m, we, phasing::DEMOLISHED).and_then(|name| phasing::index(m, name)) else {
                continue;
            };
            if demolished >= at || created_at(m, we) > demolished {
                continue;
            }
            if m.base_z(w) > z + TOL || m.top_z(w) < z - TOL {
                continue;
            }
            let before = m.phases.get(demolished.saturating_sub(1)).map(String::as_str);
            let (ext, int) = crate::walls::faces_in_phase(m, w, before);
            let dir = (w.end - w.start).unit();
            let side = dir.perp();
            let ring = vec![w.start + side * ext, w.end + side * ext, w.end + side * int, w.start + side * int];
            if geom::area(&ring).abs() <= TOL * TOL {
                continue;
            }
            // The parts touching the strip, from either side of the wall.
            let mut touching: Vec<Id> = Vec::new();
            let mut sides = (false, false);
            for (cid, cb, _, _) in &ceilings {
                let near = geom::ring_edges(&ring).any(|(a, b)| geom::ring_edges(cb).any(|(c, d)| seg_dist(a, b, c, d) <= TOL));
                if !near {
                    continue;
                }
                touching.push(*cid);
                let across = (geom::centroid(cb) - w.start).dot(side);
                if across > TOL {
                    sides.0 = true;
                } else if across < -TOL {
                    sides.1 = true;
                }
            }
            if !(sides.0 && sides.1) || touching.iter().min() != Some(&id) {
                continue;
            }
            let _ = wall_id;
            let mut lines: Vec<(P2, P2)> = geom::ring_edges(&ring).collect();
            for room in &rooms {
                lines.extend(geom::ring_edges(&room.region.outer));
                for hole in &room.region.holes {
                    lines.extend(geom::ring_edges(hole));
                }
            }
            for (_, cb, co, _) in &ceilings {
                lines.extend(geom::ring_edges(cb));
                for opening in co {
                    lines.extend(geom::ring_edges(opening));
                }
            }
            for wall_ring in &wall_rings {
                lines.extend(geom::ring_edges(wall_ring));
            }
            for face in geom::Faces::new(geom::faces(&lines, TOL)).regions(TOL) {
                if face.area() <= TOL * TOL {
                    continue;
                }
                let Some(p) = geom::inner_point(&face) else { continue };
                if !geom::contains(&ring, p) {
                    continue;
                }
                // Only the gap itself: ground no ceiling part covers and
                // no wall standing in this phase covers.
                if ceilings.iter().any(|(_, cb, co, _)| geom::contains(cb, p) && !co.iter().any(|o| geom::contains(o, p))) {
                    continue;
                }
                if wall_rings.iter().any(|wall_ring| geom::contains(wall_ring, p)) {
                    continue;
                }
                let Some(room) = rooms.iter().find(|r| crate::model::region_holds(&r.region, p)).map(|r| r.guid) else {
                    continue;
                };
                // Two demolished walls crossing close their corner once.
                if regions.iter().any(|r| r.room == Some(room) && geom::contains(&r.boundary, p)) {
                    continue;
                }
                regions.push(OutlineRegion {
                    room: Some(room),
                    boundary: crate::commands::tidy(&face.outer),
                    openings: face.holes.clone(),
                    ..Default::default()
                });
            }
        }
    }
    // In a steady order: a room's regions by room, the rest last, each by where it lies.
    regions.sort_by(|a, b| {
        let key = |r: &OutlineRegion| {
            let c = geom::centroid(&r.boundary);
            (r.room.is_none() && r.name.is_none(), r.room.map(|g| g.as_u128()).unwrap_or(0), c.0, c.1)
        };
        let (a, b) = (key(a), key(b));
        a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)).then(a.3.total_cmp(&b.3))
    });
    Ok(regions)
}

/// The stretches a wall is cut into in the phase at `at`, geometry only: cut where another
/// wall standing then meets its line or a room boundary crosses it, each stretch naming
/// the room against its exterior face and the room against its interior face, either
/// none where no room stands there — a wall creating a room on one side and facing two
/// on the other is cut where the two meet, and each stretch's faces finish apart.
fn wall_regions(m: &Model, id: Id, e: &Element, at: usize) -> Result<Vec<OutlineRegion>, String> {
    let Element::Wall(w) = e else {
        return Err(refusal(m, e).unwrap_or_else(|| "not a wall".into()));
    };
    let length = w.start.dist(w.end);
    if length <= TOL {
        return Ok(Vec::new());
    }
    let dir = (w.end - w.start) * (1.0 / length);
    // The rooms against this wall are the rooms of every level it bounds,
    // not only of its own level: a wall drawn on the foundation or the slab
    // level still bounds the room beside it, and reading only its own
    // level's rooms left that wall out of the room's surfaces altogether.
    let mut rooms: Vec<RoomInPhase> = Vec::new();
    for (level_id, e) in &m.elements {
        let Element::Level(_) = e else { continue };
        let Some(guid) = m.elements.guid(*level_id) else { continue };
        // The levels whose rooms it can face: those it bounds at the
        // computation height, and those whose height it spans — a wall
        // whose top stops under the computation height still faces the
        // room beside it, and reading only the first left its face out of
        // the room's surfaces, its finish not the designer's to change
        // for the space the room comprises.
        let z = m.elevation(guid);
        if !m.room_bounding(w, guid) && !(m.base_z(w) <= z + 1200.0 && m.top_z(w) > z) {
            continue;
        }
        for room in rooms_in_phase(m, guid, at, m.room_area).0 {
            if !rooms.iter().any(|r| r.guid == room.guid) {
                rooms.push(room);
            }
        }
    }
    if rooms.is_empty() {
        rooms = rooms_in_phase(m, w.level, at, m.room_area).0;
    }
    let mut cuts = vec![0.0, length];
    let mut cut_at = |p: P2| {
        let t = (p - w.start).dot(dir);
        if TOL < t && t < length - TOL {
            cuts.push(t);
        }
    };
    for (other_id, other) in &m.elements {
        if *other_id == id || !phasing::standing(m, other, at) {
            continue;
        }
        match other {
            Element::Wall(o) if o.room_bounding => {
                if let Some(p) = geom::line_intersection(w.start, w.end, o.start, o.end)
                    && geom::dist_to_segment(p, o.start, o.end) <= TOL
                {
                    cut_at(p);
                }
            }
            Element::RoomSeparator(rs) if m.same(rs.level, w.level) => {
                if let Some(p) = geom::line_intersection(w.start, w.end, rs.start, rs.end)
                    && geom::dist_to_segment(p, rs.start, rs.end) <= TOL
                {
                    cut_at(p);
                }
            }
            _ => {}
        }
    }
    for room in &rooms {
        for ring in std::iter::once(&room.region.outer).chain(&room.region.holes) {
            for (a, b) in geom::ring_edges(ring) {
                if let Some(p) = geom::line_intersection(w.start, w.end, a, b)
                    && geom::dist_to_segment(p, a, b) <= TOL
                {
                    cut_at(p);
                }
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() <= TOL);
    // A door or a window astride a cut belongs to neither stretch alone:
    // the cut inside its span goes, and the stretches either side of the
    // opening stand as one. Refusing the whole wall for it left the wall
    // out of the room's surfaces with no word said.
    if let Some(guid) = m.elements.guid(id) {
        for (_, opening) in &m.elements {
            let host = match opening {
                Element::Door(o) | Element::Window(o) => o.host,
                _ => continue,
            };
            if host != guid {
                continue;
            }
            let offset = match opening {
                Element::Door(o) | Element::Window(o) => o.offset,
                _ => 0.0,
            };
            let half = m.opening_type(opening).map_or(0.0, |t| t.width / 2.0);
            cuts.retain(|t| !(offset - half + TOL < *t && *t < offset + half - TOL));
        }
    }
    let half = m.wall_thickness_at(w, m.phases.get(at).map(String::as_str)) / 2.0;
    let room_at = |p: P2| rooms.iter().find(|r| crate::model::region_holds(&r.region, p)).map(|r| r.guid);
    let mut regions: Vec<OutlineRegion> = Vec::new();
    for pair in cuts.windows(2) {
        let [from, to] = [pair[0], pair[1]];
        if to - from <= TOL {
            continue;
        }
        let mid = w.start + dir * ((from + to) / 2.0);
        let interior_room = room_at(mid - dir.perp() * (half + 10.0));
        let exterior_room = room_at(mid + dir.perp() * (half + 10.0));
        match regions.last_mut() {
            Some(last) if last.interior_room == interior_room && last.exterior_room == exterior_room => {
                if let Some(span) = &mut last.span {
                    span[1] = to;
                }
            }
            _ => regions.push(OutlineRegion { span: Some([from, to]), exterior_room, interior_room, ..Default::default() }),
        }
    }
    Ok(regions)
}

/// The regions `id` is cut into in `phase`, geometry only, or why it may not be: a shaped
/// or sloped floor, a sloped ceiling, an opening or a shaft crossing the frontier. A
/// floor's or a ceiling's regions are cut at the finished faces of the walls standing
/// in that phase, whatever the project measures room areas by: this is the geometry
/// drawn and counted, and a cell never runs under a wall. (A wall's stretches still
/// follow the project's measure; wall finishes by stretch are a later front.)
pub fn compute(m: &Model, id: Id, phase: &str) -> Result<Vec<OutlineRegion>, String> {
    let e = m.elements.get(id).ok_or_else(|| format!("no element {id}"))?;
    if let Some(why) = refusal(m, e) {
        return Err(why);
    }
    let at = phasing::index(m, phase).ok_or_else(|| format!("unknown phase `{phase}`"))?;
    match e {
        Element::Wall(_) => wall_regions(m, id, e, at),
        // The drawn finish regions in force there are cut again along their drawn
        // boundaries, so a recut — a wall drawn, deleted or moved — never loses one.
        _ => slab_regions(m, id, e, at, &drawn_in_force(m, e, phase, None, None), RoomArea::Finish),
    }
}

/// The drawn finish regions in force in `phase`, as seeds for a recut: the named regions
/// of the snapshot there, less `without`, with `with` (a name and its drawn boundary)
/// replacing any of that name.
fn drawn_in_force(m: &Model, e: &Element, phase: &str, without: Option<&str>, with: Option<(String, Vec<P2>)>) -> Vec<Drawn> {
    let mut seeds: Vec<Drawn> = outline_at(m, e, Some(phase))
        .map(|snapshot| {
            snapshot.regions.iter().filter_map(|r| r.name.clone().map(|name| (name, r.boundary.clone(), r.openings.clone()))).collect()
        })
        .unwrap_or_default();
    seeds.retain(|(name, _, _)| Some(name.as_str()) != without && with.as_ref().is_none_or(|(n, _)| n != name));
    if let Some((name, boundary)) = with {
        seeds.push((name, boundary, Vec::new()));
    }
    seeds
}

/// The regions `id` is cut into in `phase` with one drawn finish region delimited by
/// `boundary` under `name` — or, `boundary` none, with that drawn region let go and its
/// ground back to the room or the rest around it. The drawn boundary is stored in the
/// snapshot, so it survives every later recut.
pub fn compute_drawn(m: &Model, id: Id, phase: &str, name: &str, boundary: Option<Vec<P2>>) -> Result<Vec<OutlineRegion>, String> {
    let e = m.elements.get(id).ok_or_else(|| format!("no element {id}"))?;
    if let Some(why) = refusal(m, e) {
        return Err(why);
    }
    if matches!(e, Element::Wall(_)) {
        return Err(format!(
            "a drawn finish region delimits part of a floor or a ceiling; wall {id} is cut into stretches along its line,              each given its build-up by its room"
        ));
    }
    let at = phasing::index(m, phase).ok_or_else(|| format!("unknown phase `{phase}`"))?;
    let seeds = drawn_in_force(m, e, phase, Some(name), boundary.map(|b| (name.to_string(), b)));
    slab_regions(m, id, e, at, &seeds, RoomArea::Finish)
}

/// A point that says where a region lies, for telling which old region a new one came from.
fn region_sample(r: &OutlineRegion) -> Option<P2> {
    match r.span {
        Some([from, to]) => Some(P2((from + to) / 2.0, 0.0)),
        None => sample(&r.boundary, &r.openings),
    }
}

/// Whether new region `new` came from old region `old`, by where they lie: one's sample
/// point in the other (a stretch's midpoint in the other's span, a region's inner point in
/// the other's outline).
fn came_from(new: &OutlineRegion, old: &OutlineRegion) -> bool {
    match (new.span, old.span) {
        (Some([a, b]), Some([c, d])) => {
            let (n, o) = ((a + b) / 2.0, (c + d) / 2.0);
            (c - TOL <= n && n <= d + TOL) || (a - TOL <= o && o <= b + TOL)
        }
        (None, None) => {
            let inside = |p: Option<P2>, r: &OutlineRegion| {
                p.is_some_and(|p| geom::contains(&r.boundary, p) && !r.openings.iter().any(|o| geom::contains(o, p)))
            };
            inside(region_sample(old), new) || inside(region_sample(new), old)
        }
        _ => false,
    }
}

/// New regions with the compositions of the old ones they came from: a region that is one
/// old region moved or split keeps its own composition; a region two old ones united into
/// keeps none — the finish is the designer's to redo, and the system picks no side. A wall
/// stretch keeps each face's finish apart: uniting two finishes on one face loses that
/// face's, the other face's standing as it was.
pub fn preserve(old: &[OutlineRegion], mut new: Vec<OutlineRegion>) -> Vec<OutlineRegion> {
    for region in &mut new {
        // A drawn finish region is itself by name, wherever the frontier moved: it keeps
        // its composition through a recut that also touches the ground around it.
        if let Some(name) = &region.name
            && let Some(one) = old.iter().find(|o| o.name.as_ref() == Some(name))
        {
            region.layers = one.layers.clone();
            continue;
        }
        let from: Vec<&OutlineRegion> = old.iter().filter(|o| came_from(region, o)).collect();
        // Identity before geometry: a region of a room, or the rest
        // outside every room, whose old regions of that same identity
        // agree on one composition keeps it wherever the frontier moved
        // — an open area recut by a separator, its cell united with a
        // stretch of rest, lost its finish on every reading and stood
        // at the element's top while the sill over it rose. Two
        // different finishes united still keep none: the designer
        // redoes the finish, the system picks no side. A finish united
        // with ground that had none of its own is one finish, and it
        // stands.
        let same_identity: Vec<&OutlineRegion> =
            old.iter().filter(|o| o.room == region.room && o.name.is_none() && o.span.is_none() == region.span.is_none()).collect();
        let agreed = |regions: &[&OutlineRegion]| -> Option<Option<Vec<Layer>>> {
            let own: Vec<&Vec<Layer>> = regions.iter().filter_map(|o| o.layers.as_ref()).collect();
            match own.first() {
                None => None,
                Some(first) if own.iter().all(|layers| *layers == *first) => Some(Some((*first).clone())),
                Some(_) => Some(None),
            }
        };
        region.layers = match from.as_slice() {
            [one] => one.layers.clone(),
            [] => agreed(&same_identity).unwrap_or(None),
            many => agreed(many).unwrap_or_else(|| agreed(&same_identity).unwrap_or(None)),
        };
        for face in WallFace::BOTH {
            let kept = match from.as_slice() {
                [one] => one.face_layers(face).cloned(),
                [] => None,
                many => {
                    let first = many[0].face_layers(face);
                    many.iter().all(|o| o.face_layers(face) == first).then(|| first.cloned()).flatten()
                }
            };
            *region.face_layers_mut(face) = kept;
        }
    }
    new
}

/// Whether two region lists are the same division, geometry and identity, within a
/// millimetre: following the boundary then writes nothing.
fn same_division(a: &[OutlineRegion], b: &[OutlineRegion]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let ring_same = |x: &[P2], y: &[P2]| x.len() == y.len() && x.iter().all(|p| y.iter().any(|q| p.dist(*q) <= TOL));
    a.iter().zip(b).all(|(x, y)| {
        x.room == y.room
            && x.exterior_room == y.exterior_room
            && x.interior_room == y.interior_room
            && x.name == y.name
            && match (x.span, y.span) {
                (Some(s), Some(t)) => (s[0] - t[0]).abs() <= TOL && (s[1] - t[1]).abs() <= TOL,
                (None, None) => ring_same(&x.boundary, &y.boundary) && x.openings.len() == y.openings.len(),
                _ => false,
            }
    })
}

/// Every element that can carry an outline, with the snapshots it carries.
fn outlined(m: &Model) -> Vec<(Id, Vec<OutlineSnapshot>)> {
    m.elements.iter().filter_map(|(id, e)| outlines_of(e).filter(|o| !o.is_empty()).map(|o| (*id, o.clone()))).collect()
}

/// The outline snapshots brought up to date with what the command that made the model of
/// `before` changed: a wall drawn in a phase after an existing floor, ceiling or wall was
/// made, dividing it into two or more regions there, writes its snapshot in that phase —
/// drawing the wall is the command, no separate one — and every snapshot already standing
/// follows the boundary as it now is, keeping each region's composition by its room. A
/// project with no snapshot and no such wall pays a look at what changed and nothing more.
pub(crate) fn follow(s: &mut Session, before: &Model) -> Result<(), String> {
    let m = &s.model;
    let changed: Vec<Id> = match m.elements.changed_since(&before.elements) {
        Changed::Ids(ids) => ids.into_iter().collect(),
        Changed::All => m.elements.keys().copied().collect(),
    };
    let types_changed = !std::ptr::eq(&*m.types, &*before.types)
        && (m.types.wall != before.types.wall || m.types.floor != before.types.floor || m.types.ceiling != before.types.ceiling);
    let phases_changed = m.phases != before.phases;
    // The measure rooms are named by changed: a snapshot cut on an older
    // measure — a cell reaching the wall centre lines, under the wall — is
    // recut at the finished faces, where its geometry belongs. Opening a
    // file lands here too, every element changed against the model before.
    let measure_changed = m.room_area != before.room_area || m.room_area_default != before.room_area_default;
    // A wall this command made: in the model now, not in `before` (a copy, an array's or a
    // group's wall counts as drawn; undoing a deletion restores its snapshot with it, and
    // following then finds the same division and writes nothing).
    let new_walls: Vec<Id> = changed
        .iter()
        .copied()
        .filter(|id| {
            matches!(m.elements.get(*id), Some(Element::Wall(w)) if w.room_bounding && w.panel_of.is_none())
                && before.elements.get(*id).is_none()
        })
        .collect();
    // A room separator drawn likewise: it cuts a floor or a ceiling into finish regions
    // with no room closed on either side, so drawing it in a later phase activates too.
    let new_separators: Vec<Id> = changed
        .iter()
        .copied()
        .filter(|id| matches!(m.elements.get(*id), Some(Element::RoomSeparator(_))) && before.elements.get(*id).is_none())
        .collect();
    let standing = outlined(m);
    let boundary_changed = types_changed
        || phases_changed
        || measure_changed
        || changed.iter().any(|id| {
            [m.elements.get(*id), before.elements.get(*id)].into_iter().flatten().any(|e| {
                matches!(
                    e,
                    Element::Wall(_)
                        | Element::Room(_)
                        | Element::RoomSeparator(_)
                        | Element::Door(_)
                        | Element::Floor(_)
                        | Element::Ceiling(_)
                        | Element::Level(_)
                        | Element::Shaft(_)
                        | Element::Column(_)
                        | Element::StructuralColumn(_)
                )
            })
        });
    if new_walls.is_empty() && new_separators.is_empty() && (standing.is_empty() || !boundary_changed) {
        return Ok(());
    }
    // The snapshots each element ends with, worked out against the model as it stands and
    // applied after: geometry reads the model, preservation reads this map.
    let mut ending: BTreeMap<Id, Vec<OutlineSnapshot>> = standing.into_iter().collect();
    if boundary_changed {
        for (id, snapshots) in ending.clone() {
            let mut next = snapshots.clone();
            for snapshot in &mut next {
                // A snapshot whose element may no longer be cut (a slope given it since)
                // stands as it was: following never breaks what exists.
                if let Ok(regions) = compute(m, id, &snapshot.phase)
                    && !regions.is_empty()
                    && !same_division(&snapshot.regions, &regions)
                {
                    snapshot.regions = preserve(&snapshot.regions, regions);
                }
            }
            ending.insert(id, next);
        }
    }
    // A boundary actor changed — a wall demolished, deleted or moved, a room or a
    // separator come or gone, a door demolished, made in its place or marked an
    // aperture: a later phase with no snapshot of its own follows too,
    // where the division there is no longer the one it inherits. A wall demolished in
    // New Construction still bounds New Construction, drawn demolished; the phase after
    // is where the regions unite, and that phase gets its snapshot then. A phase merely
    // looked at, or added, writes nothing: this runs only on the actor's change.
    let actor_changed = changed.iter().any(|id| {
        [m.elements.get(*id), before.elements.get(*id)]
            .into_iter()
            .flatten()
            .any(|e| matches!(e, Element::Wall(_) | Element::Room(_) | Element::RoomSeparator(_) | Element::Door(_)))
    });
    if actor_changed {
        for (id, snapshots) in ending.clone() {
            let Some(first) = snapshots.iter().filter_map(|x| phasing::index(m, &x.phase)).min() else { continue };
            let mut next = snapshots;
            let mut inherited: Vec<OutlineRegion> = Vec::new();
            for at in first..m.phases.len() {
                let phase = m.phases[at].clone();
                if let Some(snapshot) = next.iter().find(|x| x.phase == phase) {
                    inherited = snapshot.regions.clone();
                    continue;
                }
                if let Ok(regions) = compute(m, id, &phase)
                    && !regions.is_empty()
                    && !same_division(&inherited, &regions)
                {
                    let regions = preserve(&standing_regions(&inherited), regions);
                    inherited = regions.clone();
                    let _ = OutlineSnapshot::set(&mut next, &m.phases, OutlineSnapshot { phase, regions });
                }
            }
            ending.insert(id, next);
        }
    }
    // Activation: each wall drawn in a phase after an element was made, dividing it there.
    let mut activations: Vec<(Id, usize)> = Vec::new();
    for wall_id in &new_walls {
        let Some(wall) = m.elements.get(*wall_id) else { continue };
        let at = created_at(m, wall);
        if at == 0 {
            continue;
        }
        let Element::Wall(w) = wall else { continue };
        for (id, e) in &m.elements {
            if id == wall_id || outlines_of(e).is_none() || before.elements.get(*id).is_none() {
                continue;
            }
            if created_at(m, e) >= at {
                continue;
            }
            // Standing in that phase, and not coming down in it.
            if !matches!(phasing::status(m, e, at), Some(Status::New | Status::Existing)) {
                continue;
            }
            let near = match e {
                Element::Floor(f) => m.bounding(w, f.level),
                Element::Ceiling(c) => m.bounding(w, c.level),
                Element::Wall(o) => {
                    m.same(o.level, w.level)
                        && geom::line_intersection(o.start, o.end, w.start, w.end).is_some_and(|p| {
                            geom::dist_to_segment(p, o.start, o.end) <= TOL && geom::dist_to_segment(p, w.start, w.end) <= TOL
                        })
                }
                _ => false,
            };
            if near {
                activations.push((*id, at));
            }
        }
    }
    for separator_id in &new_separators {
        let Some(separator) = m.elements.get(*separator_id) else { continue };
        let at = created_at(m, separator);
        if at == 0 {
            continue;
        }
        let Element::RoomSeparator(rs) = separator else { continue };
        for (id, e) in &m.elements {
            let (level, boundary) = match e {
                Element::Floor(f) => (f.level, &f.boundary),
                Element::Ceiling(c) => (c.level, &c.boundary),
                _ => continue,
            };
            if before.elements.get(*id).is_none() || created_at(m, e) >= at || !m.same(level, rs.level) {
                continue;
            }
            if !matches!(phasing::status(m, e, at), Some(Status::New | Status::Existing)) {
                continue;
            }
            if geom::contains(boundary, rs.start) || geom::contains(boundary, rs.end) {
                activations.push((*id, at));
            }
        }
    }
    activations.sort_unstable();
    activations.dedup();
    for (id, at) in activations {
        let Some(phase) = m.phases.get(at).cloned() else { continue };
        // Refused (a shaped floor, an opening astride the frontier): the wall stands, the
        // element simply does not activate.
        let Ok(regions) = compute(m, id, &phase) else { continue };
        if regions.len() < 2 {
            continue;
        }
        let snapshots = ending.entry(id).or_default();
        if snapshots.iter().any(|s| s.phase == phase) {
            continue;
        }
        let old: Vec<OutlineRegion> = match OutlineSnapshot::at(snapshots, &m.phases, &phase) {
            Some(snapshot) if snapshot.phase != phase => standing_regions(&snapshot.regions),
            Some(snapshot) => snapshot.regions.clone(),
            None => Vec::new(),
        };
        let regions = preserve(&old, regions);
        let _ = OutlineSnapshot::set(snapshots, &m.phases, OutlineSnapshot { phase, regions });
    }
    apply(s, ending);
    Ok(())
}

/// [`follow`] of every snapshot standing, whatever changed: what a file read needs, and
/// what the tests hold `follow` to. Activation is not repeated here — a wall already drawn
/// has its snapshot or was refused — so this is following the boundary alone, and it is
/// idempotent on a model `follow` has already brought up to date.
#[cfg(test)]
pub(crate) fn follow_all(s: &mut Session) -> Result<(), String> {
    let standing = outlined(&s.model);
    let mut ending: BTreeMap<Id, Vec<OutlineSnapshot>> = BTreeMap::new();
    for (id, snapshots) in standing {
        let mut next = snapshots;
        for snapshot in &mut next {
            if let Ok(regions) = compute(&s.model, id, &snapshot.phase)
                && !regions.is_empty()
                && !same_division(&snapshot.regions, &regions)
            {
                snapshot.regions = preserve(&snapshot.regions, regions);
            }
        }
        ending.insert(id, next);
    }
    apply(s, ending);
    Ok(())
}

fn apply(s: &mut Session, ending: BTreeMap<Id, Vec<OutlineSnapshot>>) {
    for (id, snapshots) in ending {
        let m = s.model_mut();
        if let Some(outlines) = m.elements.get_mut(id).and_then(outlines_mut)
            && *outlines != snapshots
        {
            *outlines = snapshots;
        }
    }
}

/// A region's outline in pieces, less its openings: what a solid of it is made of.
pub fn region_pieces(region: &OutlineRegion) -> Vec<Vec<P2>> {
    // Less its openings, cut out: the outline's face whole beside the
    // opening's own filled the opening in again.
    let mut pieces = vec![region.boundary.clone()];
    for opening in &region.openings {
        pieces = crate::walls::minus(&pieces, opening);
    }
    pieces
}

/// What of an element's outline no region covers — under the walls standing in the phase,
/// mostly — in pieces, less its openings: it stands with the element's composition.
pub fn remainder_pieces(boundary: &[P2], openings: &[Vec<P2>], regions: &[OutlineRegion]) -> Vec<Vec<P2>> {
    let mut lines: Vec<(P2, P2)> = geom::ring_edges(boundary).collect();
    for opening in openings {
        lines.extend(geom::ring_edges(opening));
    }
    for region in regions {
        lines.extend(geom::ring_edges(&region.boundary));
        for opening in &region.openings {
            lines.extend(geom::ring_edges(opening));
        }
    }
    // Regions less their islands, as the division itself is read: the
    // outline's face whole would claim every cell inside it as remainder too.
    geom::Faces::new(geom::faces(&lines, TOL))
        .regions(TOL)
        .into_iter()
        .filter(|face| face.area() > TOL * TOL)
        .filter(|face| {
            geom::inner_point(face).is_some_and(|p| {
                geom::contains(boundary, p)
                    && !openings.iter().any(|o| geom::contains(o, p))
                    && !regions.iter().any(|r| geom::contains(&r.boundary, p) && !r.openings.iter().any(|o| geom::contains(o, p)))
            })
        })
        .flat_map(|face| {
            let mut pieces = vec![face.outer];
            for hole in &face.holes {
                pieces = crate::walls::minus(&pieces, hole);
            }
            pieces
        })
        .collect()
}

/// What kind of surface of a room a [`RoomSurface`] is: the floor under it, the ceiling
/// over it, one face of a wall stretch bounding it, or one side of a beam or column
/// standing in or against it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoomSurfaceKind {
    Floor,
    Ceiling,
    Wall(WallFace),
    Member(MemberSide),
}

impl RoomSurfaceKind {
    /// Its name, as a command writes it: `floor`, `ceiling`, `wall-exterior`,
    /// `wall-interior`, or a member side's word.
    pub fn word(self) -> &'static str {
        match self {
            RoomSurfaceKind::Floor => "floor",
            RoomSurfaceKind::Ceiling => "ceiling",
            RoomSurfaceKind::Wall(WallFace::Exterior) => "wall-exterior",
            RoomSurfaceKind::Wall(WallFace::Interior) => "wall-interior",
            RoomSurfaceKind::Member(side) => side.word(),
        }
    }

    pub fn parse(word: &str) -> Option<RoomSurfaceKind> {
        match word {
            "floor" => Some(RoomSurfaceKind::Floor),
            "ceiling" => Some(RoomSurfaceKind::Ceiling),
            "wall-exterior" => Some(RoomSurfaceKind::Wall(WallFace::Exterior)),
            "wall-interior" => Some(RoomSurfaceKind::Wall(WallFace::Interior)),
            _ => MemberSide::parse(word).map(RoomSurfaceKind::Member),
        }
    }
}

/// How far a floor's top may lie from a room's base, or a ceiling's underside from
/// its top, and still be the surface facing that room, mm. A finish build-up moves
/// the face it stands on — ceramic laid over wood raises a floor's top by its
/// thickness, a lining lowers a ceiling's underside, demolishing either moves it
/// back — and a room's top is by convention 300 mm under the level above, with the
/// ceiling's underside below that, so the face is never exactly at the room's limit.
/// A floor or ceiling of another storey is a storey's height away, far past this:
/// the basement slab under a bathroom and the slab over it overlap the bathroom in
/// plan, but neither faces it, and listing them left the designer three floors to
/// guess between for one small room.
const SURFACE_AT_ROOM_LIMIT: f64 = 300.0;

/// One surface of a room in one phase, as the room's own configuration lists it: the
/// element that carries it, which surface of it faces the room, the layers it stands
/// with there (a floor's or ceiling's region build-up, a wall face's finish layers, a
/// member side's stack), whether those layers are its own or the element's, and whether
/// a member face is held against a wall or floor and takes no finish in this phase. A
/// wall stretch says where along the wall it runs, so two stretches of one wall facing
/// the room are two surfaces. `area` is what the surface is named by in the room, mm²:
/// a floor's or ceiling's cell measured as the project measures room areas (Room Area
/// Computation), the same number the room's tag stands on, so the surface can be named
/// by its type, its level and that area instead of by an id alone. The geometry drawn
/// and counted stops at the finished faces whatever that measure is; the two differ
/// exactly by the strip under the walls. 0 where the surface is a wall
/// stretch or a member side, which the span and the side already say.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomSurface {
    pub element: Id,
    pub kind: RoomSurfaceKind,
    pub span: Option<[f64; 2]>,
    pub area: f64,
    pub layers: Vec<Layer>,
    pub own: bool,
    pub held: bool,
}

/// The boundary of room `room_id` in `phase`, on the project's Room Area
/// Computation measure, of the walls standing then:
/// what selecting the room demarcates in the view, so the area being configured is
/// the area seen. None where no boundary closes it in that phase.
pub fn room_boundary(m: &Model, room_id: Id, phase: &str) -> Option<Region> {
    let Some(e @ Element::Room(room)) = m.elements.get(room_id) else { return None };
    let at = phasing::index(m, phase)?;
    phasing::status(m, e, at)?;
    let guid = m.elements.guid(room_id)?;
    let (rooms, _, _) = rooms_in_phase(m, room.level, at, m.room_area);
    rooms.into_iter().find(|r| r.guid == guid).map(|r| r.region)
}

/// The division of `e` a room's surfaces are read from in `phase`: the snapshot in
/// force where it names the room, else the division as it would be cut now — a small
/// room placed after the snapshot was written (the bathroom beside the bedroom) is
/// not in the standing division, and reading only that would leave it no floor to
/// configure. Looking writes nothing either way.
fn division_for_room(m: &Model, e: &Element, id: Id, phase: &str, guid: Guid) -> Vec<OutlineRegion> {
    // A slab that does not face the room in this phase has no cell of it,
    // whatever a standing snapshot names: the yard slab projected under a
    // bedroom a storey above it counted its area as the bedroom's floor
    // through the snapshot an older division left on it, while the tooth
    // drawn on the yard level with its top at the bedroom's base is part
    // of that floor. The cota decides, not the level either was drawn on:
    // a floor's top at the room's base, a ceiling's underside at its top,
    // within the same reach the surface list takes.
    let faces_room = match e {
        Element::Floor(f) => m
            .elements
            .get(guid)
            .and_then(|room| match room {
                Element::Room(room) => Some(m.room_span(room).0),
                _ => None,
            })
            .is_some_and(|base| (m.floor_top_at(f, Some(phase)).z - base).abs() <= SURFACE_AT_ROOM_LIMIT),
        Element::Ceiling(c) => m
            .elements
            .get(guid)
            .and_then(|room| match room {
                Element::Room(room) => Some(m.room_span(room).1),
                _ => None,
            })
            .is_some_and(|top| (m.elevation(c.level) + m.ceiling_bottom_offset_at(c, Some(phase)) - top).abs() <= SURFACE_AT_ROOM_LIMIT),
        _ => true,
    };
    if !faces_room {
        return Vec::new();
    }
    let names = |regions: &[OutlineRegion]| {
        regions.iter().any(|r| r.room == Some(guid) || r.exterior_room == Some(guid) || r.interior_room == Some(guid))
    };
    let standing = regions_at(m, e, Some(phase)).map(|regions| regions.to_vec());
    // The division as the boundary stands now, compositions preserved by room: a
    // snapshot written before a separator or a room divided the element still names
    // the old room over the whole of it, and reading only that left the new area
    // with the old division — the yard one region, the bathroom no floor of its
    // own. Looking writes nothing; applying writes this division.
    match compute(m, id, phase) {
        Ok(regions) if names(&regions) => match &standing {
            Some(old) => preserve(old, regions),
            None => regions,
        },
        _ => standing.unwrap_or_default(),
    }
}

/// The one division of a floor or ceiling in `phase`, as every reader has it —
/// drawing, takeoff, schedules: the division as the boundary stands now, the
/// compositions written on it preserved by room, or the standing snapshot
/// where it cannot be cut now. Reading only the snapshot let a stale division
/// count a cell and the whole element over it twice; reading only a fresh cut
/// lost the build-ups written on it. Looking writes nothing.
pub fn division(m: &Model, e: &Element, id: Id, phase: &str) -> Vec<OutlineRegion> {
    let standing = regions_at(m, e, Some(phase)).map(|regions| regions.to_vec());
    match compute(m, id, phase) {
        // Cut now and empty is a division too: no room's cell stands on
        // this slab in this phase, and the standing snapshot naming one
        // there is stale — a slab of the storey below projected under a
        // room counted the room's area through it. Only a slab that
        // cannot be cut now keeps its snapshot's division.
        Ok(regions) => match &standing {
            Some(old) => preserve(old, regions),
            None => regions,
        },
        Err(_) => standing.unwrap_or_default(),
    }
}

/// The division as a drawing reader has it: the one division every reader
/// has ([`division`]), where a snapshot stands at all. Reading the snapshot
/// alone left a stale division drawn separated — the ceiling in two parts
/// in the ceiling plan and in 3D after the wall between them was
/// demolished and the rooms united, the strip where it stood a remainder
/// of the element's composition — while the dialog, the takeoff and the
/// IFC read the division as the boundary stands and had it whole; and
/// editing an unrelated wall's composition, which recut the snapshot, was
/// what closed it, in that session only. One reading, in every view, at
/// once, and the same after saving and reopening: the snapshot carries
/// the compositions, the boundary as it stands carries the geometry. No
/// snapshot, no division drawn: the element whole, as it always was.
pub fn regions_read(m: &Model, e: &Element, id: Id, phase: Option<&str>) -> Option<Vec<OutlineRegion>> {
    let regions = regions_at(m, e, phase)?;
    if !matches!(e, Element::Floor(_) | Element::Ceiling(_)) {
        return Some(regions.to_vec());
    }
    let phase = m.floor_phase(phase)?;
    // Empty where the boundary as it stands cuts no cell: the snapshot's
    // stale cell is not drawn back over the element whole.
    Some(division(m, e, id, phase))
}

/// What of `regions` lies outside the element's own outline — the strip
/// where a demolished wall stood, closing into one ceiling part: real
/// ceiling the element's boundary does not cover, counted with it and
/// not scaled back to the outline as a double count.
pub(crate) fn outside_area(boundary: &[P2], openings: &[Vec<P2>], regions: &[OutlineRegion]) -> f64 {
    regions
        .iter()
        .filter(|region| {
            sample(&region.boundary, &region.openings)
                .is_some_and(|p| !geom::contains(boundary, p) || openings.iter().any(|o| geom::contains(o, p)))
        })
        .map(|region| region.area().max(0.0))
        .sum()
}

/// The set of floor or ceiling pieces inside one perimeter, as one: the
/// pieces whose division names a room the picked piece's division names,
/// each with its regions of those rooms — the picked piece with its whole
/// division. Selecting or marking any piece marks the set, its areas
/// summed, as the room's own surface list has it. Where the pick's point
/// `at` is known and lies in a cell of the picked piece, only that cell's
/// room is the set: one slab under two rooms demarcates the room clicked,
/// not both, while a room's floor in two elements still marks together,
/// every piece's cell of that room. No point, or a point in no room's cell
/// — on the strip under a wall, picked by its edge — keeps the whole division's
/// rooms, as a pick with no point of its own has it.
pub fn slab_set(m: &Model, id: Id, phase: &str, at: Option<P2>) -> Vec<(Id, Vec<OutlineRegion>)> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let ceiling = match e {
        Element::Ceiling(_) => true,
        Element::Floor(_) => false,
        _ => return Vec::new(),
    };
    let mine = division(m, e, id, phase);
    let picked_room = at.and_then(|p| {
        mine.iter()
            .find(|region| geom::contains(&region.boundary, p) && !region.openings.iter().any(|o| geom::contains(o, p)))
            .and_then(|region| region.room)
    });
    let rooms: Vec<Guid> = match picked_room {
        Some(room) => vec![room],
        None => mine.iter().filter_map(|region| region.room).collect(),
    };
    if rooms.is_empty() {
        return vec![(id, mine)];
    }
    let mut out = Vec::new();
    for (other_id, other) in &m.elements {
        if matches!(other, Element::Ceiling(_)) != ceiling || !matches!(other, Element::Floor(_) | Element::Ceiling(_)) {
            continue;
        }
        let regions: Vec<OutlineRegion> = if *other_id == id && picked_room.is_none() {
            mine.clone()
        } else {
            division(m, other, *other_id, phase)
                .into_iter()
                .filter(|region| region.room.is_some_and(|room| rooms.contains(&room)))
                .collect()
        };
        if !regions.is_empty() {
            out.push((*other_id, regions));
        }
    }
    out
}

/// What selecting floor or ceiling `id` demarcates in `phase`, where the
/// pick's point `at` is known or not: the cells of the room picked, but
/// only where that room was reconfigured there — a cell of its set
/// carrying a composition of its own in this phase, given by Room Merge &
/// Cut. A room merely defined, never reconfigured, and a slab no room
/// cuts demarcate nothing here: the element's original geometry is the
/// selection, as it always was. Picking any piece of a reconfigured
/// room's floor demarcates the set together, every part's cell, the
/// strip in the neighbouring room never with it; picking the rest
/// outside every room demarcates it only where the rest itself was
/// given a composition. No point — a selection box, a schedule row —
/// demarcates the cells of every room reconfigured on the slab, and
/// nothing where none was.
/// The cells a selection demarcates: each slab of the set with the regions
/// of it that belong to the clicked room.
pub type SlabSelection = Vec<(Id, Vec<OutlineRegion>)>;

pub fn slab_selection(m: &Model, id: Id, phase: &str, at: Option<P2>) -> Option<SlabSelection> {
    let e = m.elements.get(id)?;
    if !matches!(e, Element::Floor(_) | Element::Ceiling(_)) {
        return None;
    }
    let mine = division(m, e, id, phase);
    if let Some(point) = at {
        let picked = mine.iter().find(|region| {
            geom::contains(&region.boundary, point) && !region.openings.iter().any(|opening| geom::contains(opening, point))
        })?;
        if picked.room.is_none() {
            return picked.layers.is_some().then(|| vec![(id, vec![picked.clone()])]);
        }
        let set = slab_set(m, id, phase, at);
        return set.iter().flat_map(|(_, regions)| regions.iter()).any(|region| region.layers.is_some()).then_some(set);
    }
    let set = slab_set(m, id, phase, None);
    let reconfigured: Vec<Guid> = set
        .iter()
        .flat_map(|(_, regions)| regions.iter())
        .filter(|region| region.layers.is_some())
        .filter_map(|region| region.room)
        .collect();
    let rest_own = mine.iter().any(|region| region.room.is_none() && region.layers.is_some());
    if reconfigured.is_empty() && !rest_own {
        return None;
    }
    let out: Vec<(Id, Vec<OutlineRegion>)> = set
        .into_iter()
        .map(|(piece, regions)| {
            let regions = regions
                .into_iter()
                .filter(|region| match region.room {
                    Some(room) => reconfigured.contains(&room),
                    None => piece == id && region.layers.is_some(),
                })
                .collect::<Vec<_>>();
            (piece, regions)
        })
        .filter(|(_, regions)| !regions.is_empty())
        .collect();
    (!out.is_empty()).then_some(out)
}

/// The stretches of a slab's original boundary `ring` that stand outside every
/// cell of `regions` carrying a composition of its own in `phase` (none: the
/// last phase), as two-point rings: in the phase a room defines the layers of
/// its stretch, the plan shows the cell, and the element's original line does
/// not run over it — the edge between two parts of a bathroom floor, or a
/// slab's edge advancing across the room, is the cell's perimeter there, drawn
/// as the cell's. Outside such a cell the original line stands, and where no
/// cell has a composition of its own — an earlier phase, a slab no room
/// finished — `ring` stands whole, as it always has. The element itself is
/// not redrawn or deleted; `regions` is the reading the plan already draws
/// the cells from.
pub fn boundary_outside_own_cells(m: &Model, e: &Element, phase: Option<&str>, ring: &[P2], regions: &[OutlineRegion]) -> Vec<Vec<P2>> {
    let own: Vec<&OutlineRegion> =
        regions.iter().filter(|region| region.has_own() && !region_layers(m, e, region, phase).is_empty()).collect();
    if own.is_empty() {
        return vec![ring.to_vec()];
    }
    let mut out = Vec::new();
    for (a, b) in geom::ring_edges(ring) {
        let length = a.dist(b);
        if length <= TOL {
            continue;
        }
        let u = (b - a).unit();
        // Where the segment stands inside a cell of its own, or along its
        // edge: crossings of the cell less its openings, and the overlap of
        // a cell edge lying on the segment, which crossings never pair.
        let mut inside: Vec<(f64, f64)> = Vec::new();
        for region in &own {
            let mut spans = crate::view3d::crossings(&region.boundary, a, u);
            for (c, d) in geom::ring_edges(&region.boundary) {
                if (c - a).cross(u).abs() <= TOL && (d - a).cross(u).abs() <= TOL {
                    let (s0, s1) = ((c - a).dot(u), (d - a).dot(u));
                    spans.push((s0.min(s1), s0.max(s1)));
                }
            }
            for opening in &region.openings {
                for (h0, h1) in crate::view3d::crossings(opening, a, u) {
                    spans = spans
                        .into_iter()
                        .flat_map(|(s0, s1)| [(s0, s1.min(h0)), (s0.max(h1), s1)])
                        .filter(|(s0, s1)| s1 - s0 > TOL)
                        .collect();
                }
            }
            inside.extend(spans);
        }
        let mut left: Vec<(f64, f64)> = vec![(0.0, length)];
        for (h0, h1) in inside {
            left = left.into_iter().flat_map(|(s0, s1)| [(s0, s1.min(h0)), (s0.max(h1), s1)]).filter(|(s0, s1)| s1 - s0 > TOL).collect();
        }
        out.extend(left.into_iter().map(|(s0, s1)| vec![a + u * s0, a + u * s1]));
    }
    out
}

/// The set of pieces a slab's drawing reads its regions against, as the
/// selection's marking reads it ([`slab_set`] with no picked point): this
/// piece's regions as the plan already read them, and every other piece of
/// the same kind with its regions of the rooms this piece's division names,
/// from the division as it stands. A ceiling in two parts with the strip a
/// demolished wall left between them is one surface of the united room, and
/// neither part alone sees the whole of it: the strip stands on one part,
/// the cell beyond it on the other. `cache` holds each piece's division for
/// the drawing pass, so a plan of many pieces cuts each once, not once per
/// piece drawn.
pub fn slab_room_context(
    m: &Model,
    id: Id,
    phase: &str,
    own: &[OutlineRegion],
    cache: &mut BTreeMap<Id, Vec<OutlineRegion>>,
) -> Vec<(Id, Vec<OutlineRegion>)> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let ceiling = match e {
        Element::Ceiling(_) => true,
        Element::Floor(_) => false,
        _ => return Vec::new(),
    };
    let rooms: Vec<Guid> = own.iter().filter_map(|region| region.room).collect();
    if rooms.is_empty() {
        return Vec::new();
    }
    cache.entry(id).or_insert_with(|| own.to_vec());
    let mut out = vec![(id, own.to_vec())];
    for (other_id, other) in &m.elements {
        if *other_id == id || matches!(other, Element::Ceiling(_)) != ceiling || !matches!(other, Element::Floor(_) | Element::Ceiling(_)) {
            continue;
        }
        let regions: Vec<OutlineRegion> = cache
            .entry(*other_id)
            .or_insert_with(|| division(m, other, *other_id, phase))
            .iter()
            .filter(|region| region.room.is_some_and(|room| rooms.contains(&room)))
            .cloned()
            .collect();
        if !regions.is_empty() {
            out.push((*other_id, regions));
        }
    }
    out
}

/// The stretches where two regions of `context` meet inside one room with
/// one finish and one status in `phase`: no frontier stands there in the
/// drawing, the selection marking or the dialog, which all read this. After
/// a partition is demolished the united room's ceiling is cell, strip and
/// cell again, and the stretches they share are the demolished wall's faces
/// — drawn, they separate a ceiling the room and the selection both have
/// whole. A room's floor in two elements, unified by Room Merge & Cut, is
/// the same: the parts meet, and where the elements overlap in plan one
/// part's perimeter runs through the other's cell — neither is a frontier
/// of the finished surface. Regions of different rooms, or of one room
/// finished differently on either side, keep their frontier: before the
/// demolition the wall limits, and a finish change is a line. A shared
/// stretch is the collinear overlap of the two perimeters, so a strip
/// ending partway along a cell's edge (a T junction) suppresses that part
/// of the edge and no more; a perimeter stretch lying inside the other
/// region, less its openings, is internal the same way.
pub fn internal_region_edges(m: &Model, phase: Option<&str>, context: &[(&Element, &OutlineRegion)]) -> Vec<(P2, P2)> {
    // The finish a region shows, as one surface with another: every layer
    // but the structure, which is each element's own — two slabs of
    // different thickness under one unified finish are one finished floor,
    // and the seam between them is no finish frontier. Compared as
    // `classify_layers` compares, by function, material and thickness:
    // the layers' ids are identity, not composition, and the same finish
    // written on two parts in two sittings carries different ids.
    let finish = |layers: &[Layer], statuses: &[LayerStatus]| -> Vec<(Function, String, i64, bool, bool, LayerStatus)> {
        layers
            .iter()
            .zip(statuses)
            .filter(|(layer, _)| layer.function != Function::Structure)
            .map(|(layer, status)| {
                (layer.function, layer.material.clone(), (layer.thickness / TOL).round() as i64, layer.framed, layer.variable, *status)
            })
            .collect()
    };
    let read: Vec<_> = context
        .iter()
        .filter(|(_, region)| region.room.is_some() && region.span.is_none() && region.boundary.len() >= 3)
        .map(|(e, region)| (*region, finish(&region_layers(m, e, region, phase), &region_statuses(m, e, region, phase))))
        .collect();
    let mut out = Vec::new();
    for (i, (region, finish)) in read.iter().enumerate() {
        for (other, other_finish) in &read[i + 1..] {
            // A region with no composition of its own is the element's
            // fallback, not a finish frontier: the strip where a
            // demolished wall stood, new ground of the united room,
            // carries none while the cells either side keep theirs, and
            // requiring exact equality drew the demolished wall's faces
            // between them. Two finishes of their own that differ keep
            // their frontier, as a finish change is a line.
            let fallback = !region.has_own() || !other.has_own();
            if region.room != other.room || (!fallback && finish != other_finish) {
                continue;
            }
            for (one, two) in [(region, other), (other, region)] {
                for (a, b) in geom::ring_edges(&one.boundary) {
                    let length = a.dist(b);
                    if length <= TOL {
                        continue;
                    }
                    let u = (b - a).unit();
                    // The collinear overlap of the two perimeters.
                    for (c, d) in geom::ring_edges(&two.boundary) {
                        if (c - a).cross(u).abs() > TOL || (d - a).cross(u).abs() > TOL {
                            continue;
                        }
                        let (s0, s1) = ((c - a).dot(u), (d - a).dot(u));
                        let (from, to) = (s0.min(s1).max(0.0), s0.max(s1).min(length));
                        if to - from > TOL {
                            out.push((a + u * from, a + u * to));
                        }
                    }
                    // And what of this perimeter lies inside the other
                    // region, less its openings: the parts overlap in
                    // plan, and the stretch inside the unified surface
                    // shows the two elements it was made of, nothing else.
                    let mut spans = crate::view3d::crossings(&two.boundary, a, u);
                    for opening in &two.openings {
                        for (h0, h1) in crate::view3d::crossings(opening, a, u) {
                            spans = spans
                                .into_iter()
                                .flat_map(|(s0, s1)| [(s0, s1.min(h0)), (s0.max(h1), s1)])
                                .filter(|(s0, s1)| s1 - s0 > TOL)
                                .collect();
                        }
                    }
                    for (s0, s1) in spans {
                        let (from, to) = (s0.max(0.0), s1.min(length));
                        if to - from > TOL {
                            out.push((a + u * from, a + u * to));
                        }
                    }
                }
            }
        }
    }
    out
}

/// `ring` as two-point lines with the stretches lying on an internal edge
/// ([`internal_region_edges`]) cut out, splitting at T junctions: a region's
/// perimeter, a status band's outline or a slab's original boundary, none
/// of which stands where two regions of one room and one composition meet.
/// A two-point ring is one segment, not a closed ring of two. With no
/// internal edge the ring stands whole, as it always has.
pub fn lines_outside_internal_edges(ring: &[P2], edges: &[(P2, P2)]) -> Vec<Vec<P2>> {
    if edges.is_empty() || ring.len() < 2 {
        return vec![ring.to_vec()];
    }
    let segments: Vec<(P2, P2)> = if ring.len() == 2 { vec![(ring[0], ring[1])] } else { geom::ring_edges(ring).collect() };
    let mut out = Vec::new();
    for (a, b) in segments {
        let length = a.dist(b);
        if length <= TOL {
            continue;
        }
        let u = (b - a).unit();
        let mut left: Vec<(f64, f64)> = vec![(0.0, length)];
        for &(c, d) in edges {
            if (c - a).cross(u).abs() > TOL || (d - a).cross(u).abs() > TOL {
                continue;
            }
            let (s0, s1) = ((c - a).dot(u), (d - a).dot(u));
            let (from, to) = (s0.min(s1), s0.max(s1));
            left = left.into_iter().flat_map(|(x0, x1)| [(x0, x1.min(from)), (x0.max(to), x1)]).filter(|(x0, x1)| x1 - x0 > TOL).collect();
        }
        out.extend(left.into_iter().map(|(s0, s1)| vec![a + u * s0, a + u * s1]));
    }
    out
}

/// The regions of floor or ceiling `element` that are room `room_id`'s in `phase`,
/// from the division as it stands calculated there — a snapshot naming the room
/// where one is written, else the division as it would be cut now. What lighting
/// the surface picked in Room Merge & Cut draws: reading only a written snapshot
/// left a floor dark until Apply, so the designer chose between slabs overlapping
/// the room in plan by eye, and only the part just written lit afterwards, as a
/// tear in the floor. Looking writes nothing.
pub fn surface_regions(m: &Model, element: Id, room_id: Id, phase: &str) -> Vec<OutlineRegion> {
    let Some(e) = m.elements.get(element) else { return Vec::new() };
    if !matches!(e, Element::Floor(_) | Element::Ceiling(_)) || refusal(m, e).is_some() {
        return Vec::new();
    }
    let Some(guid) = m.elements.guid(room_id) else { return Vec::new() };
    division_for_room(m, e, element, phase, guid).into_iter().filter(|region| region.room == Some(guid) && region.span.is_none()).collect()
}

/// What room `guid`'s cell of slab `e` is named by in `phase`, mm²: the same
/// arrangement as the division, read on the project's Room Area Computation
/// instead of at the finished faces. At the finished faces the two are one
/// number and the geometric area stands; on a centre-line or by-wall measure
/// the named cell reaches the lines the room's area is measured to, while the
/// geometry drawn and counted still stops at the finished faces — the sample
/// house's new room is named 38.00 m² at the centre lines and its floor is
/// cut at 34.91 m² inside them, and neither number is the other. A measure
/// that cannot be read there falls back to the geometric area, named as it is.
fn measured_cell_area(m: &Model, e: &Element, id: Id, at: usize, phase: &str, guid: Guid, geometric: f64) -> f64 {
    if m.room_area == RoomArea::Finish {
        return geometric;
    }
    match slab_regions(m, id, e, at, &drawn_in_force(m, e, phase, None, None), m.room_area) {
        Ok(regions) => {
            let measured: f64 = regions.iter().filter(|region| region.room == Some(guid)).map(|region| region.area().max(0.0)).sum();
            if measured > 0.0 { measured } else { geometric }
        }
        Err(_) => geometric,
    }
}

/// The surfaces of room `room_id` in `phase`: the floor and ceiling regions under and
/// over it, each wall stretch face bounding it, and each beam or column side facing it,
/// all cut at the finished faces standing in that phase. This is the room instance the
/// designer configures once per room instead of entering every element: writing a
/// surface writes the snapshot that already carries it (the region's, the wall face's,
/// the member side's), so the element dialogs and this one are the same writing. A room
/// no boundary closes in that phase — demolished with its walls, or not yet made — has
/// no surfaces there; a new room in the renovation phase has its own. An open area
/// delimited by room separators is a room like any other here.
pub fn room_surfaces(m: &Model, room_id: Id, phase: &str) -> Vec<RoomSurface> {
    let Some(e @ Element::Room(room)) = m.elements.get(room_id) else { return Vec::new() };
    let Some(at) = phasing::index(m, phase) else { return Vec::new() };
    if phasing::status(m, e, at).is_none() {
        return Vec::new();
    }
    let Some(guid) = m.elements.guid(room_id) else { return Vec::new() };
    let (rooms, _, _) = rooms_in_phase(m, room.level, at, m.room_area);
    let Some(mine) = rooms.iter().find(|r| r.guid == guid) else { return Vec::new() };
    let base = m.elevation(room.level) + room.base_offset;
    let top = base + m.room_height(room);
    let mut out: Vec<RoomSurface> = Vec::new();
    for (id, e) in &m.elements {
        if phasing::status(m, e, at).is_none() {
            continue;
        }
        match e {
            Element::Floor(_) | Element::Ceiling(_) => {
                if refusal(m, e).is_some() {
                    continue;
                }
                // Only the slab whose face is at this room's limit in this phase: a
                // floor's top at its base, a ceiling's underside at its top, within
                // `SURFACE_AT_ROOM_LIMIT`. Every floor and ceiling in the project was
                // scanned before, so a slab of the storey below or above that
                // overlaps the room in plan — its division naming the room where the
                // levels coincide, or a snapshot naming it still — stood in the list
                // beside the room's own floor, with nothing to tell them apart.
                let faces_room = match e {
                    Element::Floor(f) => (m.floor_top_at(f, Some(phase)).z - base).abs() <= SURFACE_AT_ROOM_LIMIT,
                    Element::Ceiling(c) => {
                        (m.elevation(c.level) + m.ceiling_bottom_offset_at(c, Some(phase)) - top).abs() <= SURFACE_AT_ROOM_LIMIT
                    }
                    _ => false,
                };
                if !faces_room {
                    continue;
                }
                let regions = division_for_room(m, e, *id, phase, guid);
                // One surface per element, its cells of this room summed: a
                // floor cut round a column is two cells of the one floor, and
                // listing each beside the other read as two elements — the
                // sample house listed "#100023 + #100023". The build-up shown
                // is the room's own where a cell carries one.
                let mine: Vec<&OutlineRegion> = regions.iter().filter(|region| region.room == Some(guid)).collect();
                if let Some(region) = mine.iter().find(|region| region.has_own()).or_else(|| mine.first()) {
                    let snapshot_phase = outline_at(m, e, Some(phase)).map(|s| s.phase.as_str());
                    let (own, layers) = region_seed(region, None, &element_seed(m, e, Some(phase)), snapshot_phase != Some(phase));
                    out.push(RoomSurface {
                        element: *id,
                        kind: if matches!(e, Element::Floor(_)) { RoomSurfaceKind::Floor } else { RoomSurfaceKind::Ceiling },
                        span: None,
                        area: measured_cell_area(m, e, *id, at, phase, guid, mine.iter().map(|region| region.area().max(0.0)).sum()),
                        layers,
                        own,
                        held: false,
                    });
                }
            }
            Element::Wall(w) => {
                // A wall facing this room: its height overlaps the room's,
                // whatever level it was drawn on and whether its top reaches
                // the computation height — the face against the room is
                // listed and editable for the stretch the room comprises,
                // its outside finish standing as it is. A wall of the
                // storey above, over the same footprint, does not overlap
                // and is not this room's.
                if refusal(m, e).is_some() || m.top_z(w) <= base + TOL || m.base_z(w) >= top - TOL {
                    continue;
                }
                let regions = division_for_room(m, e, *id, phase, guid);
                let snapshot_phase = outline_at(m, e, Some(phase)).map(|s| s.phase.as_str());
                for region in &regions {
                    for face in WallFace::BOTH {
                        if region.face_room(face) != Some(guid) {
                            continue;
                        }
                        let (own, layers) =
                            region_seed(region, Some(face), &element_layers(m, e, Some(phase)), snapshot_phase != Some(phase));
                        out.push(RoomSurface {
                            element: *id,
                            kind: RoomSurfaceKind::Wall(face),
                            span: region.span,
                            area: 0.0,
                            layers,
                            own,
                            held: false,
                        });
                    }
                }
            }
            Element::StructuralColumn(_) | Element::Beam(_) => {
                if m.member_finish_refusal_at(*id, e).is_some() {
                    continue;
                }
                let z = match e {
                    Element::StructuralColumn(_) => m.column_span(e),
                    _ => match m.run_geom(e) {
                        Some(g) => g.z_span(),
                        None => continue,
                    },
                };
                if z.1 <= base + TOL || z.0 >= top - TOL {
                    continue;
                }
                let held = m.member_held_sides(*id, Some(phase));
                for &side in m.member_sides(e) {
                    let Some(face) = m.member_side_face(e, Some(phase), side) else { continue };
                    if face.plan.len() < 2 {
                        continue;
                    }
                    let mid = face.plan.iter().fold(P2(0.0, 0.0), |a, q| a + *q) * (1.0 / face.plan.len() as f64);
                    let sample = mid + face.outward * 10.0;
                    if !crate::model::region_holds(&mine.region, sample) {
                        continue;
                    }
                    out.push(RoomSurface {
                        element: *id,
                        kind: RoomSurfaceKind::Member(side),
                        span: None,
                        area: 0.0,
                        layers: m.member_layers_at(e, Some(phase), side).into_owned(),
                        own: crate::model::MemberComposition::snapshot_at(m.member_compositions(e), &m.phases, phase)
                            .is_some_and(|c| c.sides.iter().any(|s| s.side == side)),
                        held: held.contains(&side),
                    });
                }
            }
            _ => {}
        }
    }
    // In the order a room is configured: floor, ceiling, walls, beams and columns, each
    // by element and stretch.
    let rank = |kind: RoomSurfaceKind| match kind {
        RoomSurfaceKind::Floor => 0,
        RoomSurfaceKind::Ceiling => 1,
        RoomSurfaceKind::Wall(_) => 2,
        RoomSurfaceKind::Member(_) => 3,
    };
    out.sort_by_key(|surface| (rank(surface.kind), surface.element, surface.span.map_or(0, |[from, _]| from as i64)));
    out
}
