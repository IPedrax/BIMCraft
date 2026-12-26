//! A default Butt for a pair of compound walls at a square corner: the finishes wrap
//! round the structure of the wall they meet, however many of them a phase's composition
//! carries, instead of every layer mitring on the diagonal. The structure is one layer
//! (a wall snapshot keeps the type's structure layers, thickened or not); the
//! finishes either side of it may be any number, and the two walls need not carry the
//! same ones — a finish one wall gains in a renovation and its neighbour does not still
//! ends on the neighbour's face, as it does on site.
use super::{Arm, WallEnd};
use crate::geom::{self, P2};
use crate::model::{Element, Function, Layer, Model, Wall};

pub(super) struct Butt {
    // Exterior to interior, one turn per layer boundary. The long lines between layers
    // end at these turns.
    pub(super) turns: Vec<P2>,
    // The actual end of the structural band, also exterior to interior.
    pub(super) core: [P2; 2],
    // Which band is the structure's, exterior first: the one `core` ends.
    pub(super) core_band: usize,
    pub(super) draw_seam: bool,
}

/// A wall's build-up in `phase` where a compound corner can share it: one structure
/// layer with finishes either side of it, every finish real and named. The location
/// line it was drawn on and what its top or base is attached to do not bar the corner:
/// the arm's faces already stand where the composition puts them, and a wall attached
/// to a roof meets its neighbour in plan exactly as a free one does — Fabio's brick
/// walls under the roof were refused here on both counts and their finish bands
/// stopped short of every corner.
/// A type that holds only its thickness stands as one structure layer of no material —
/// the build-up its editor seeds — and a snapshot over it keeps that unnamed structure;
/// neither is a bar to the corner closing where a phase's composition is in play, as
/// Fabio's concrete yard walls showed: both clad in ceramic, both refused here, and the
/// finish bands stopped short of the corner. With no snapshot on either wall the corner
/// is the ordinary mitre it always was.
fn corner_layers<'a>(
    m: &'a Model,
    a: &Arm,
    reach: f64,
    phase: Option<&str>,
    composed: bool,
) -> Option<(std::borrow::Cow<'a, [Layer]>, usize)> {
    let w = m.wall(a.id)?;
    let layers = m.wall_layers_at(w, phase);
    let layers = if layers.is_empty() && composed {
        let t = m.types.wall.get(&w.type_name)?;
        std::borrow::Cow::Owned(vec![Layer {
            function: Function::Structure,
            material: String::new(),
            thickness: t.thickness,
            ..Default::default()
        }])
    } else {
        layers
    };
    let core = layers.iter().position(|l| l.function == Function::Structure)?;
    if layers.iter().filter(|l| l.function == Function::Structure).count() != 1
        || layers
            .iter()
            .any(|l| ((l.function != Function::Structure || !composed) && l.material.is_empty()) || l.thickness <= 0.0 || l.variable)
        || w.arc != 0.0
        || w.start.dist(w.end) <= 2.0 * reach
    {
        return None;
    }
    // An opening within the join can cut away a returning band. Leave it to the ordinary cap.
    let guid = m.guid(a.id);
    let occupied = m.lookup().referrers(&guid).any(|id| {
        let Some(e @ (Element::Door(o) | Element::Window(o))) = m.elements.get(id) else { return false };
        let (middle, _) = m.opening_middle(o);
        let station = if a.at_end { w.start.dist(w.end) - middle } else { middle };
        m.opening_type_in_phase(e, phase).is_some_and(|t| station - t.width / 2.0 <= reach)
    });
    (!occupied).then_some((layers, core))
}

/// The finishes on one side of the core, from the core outward: before it, exterior
/// side; after it, interior.
fn side_layers(layers: &[Layer], core: usize, exterior: bool) -> Vec<&Layer> {
    if exterior { layers[..core].iter().rev().collect() } else { layers[core + 1..].iter().collect() }
}

/// Whether the finishes two walls bring to a meeting side can wrap the same corner:
/// layer for layer from the core outward they are the same material, as far as both
/// carry them. A finish only one of them carries — the ceramic a renovation adds to
/// one wall of a bathroom — is no bar: it ends on the other's face.
fn sides_agree(mine: &[&Layer], theirs: &[&Layer]) -> bool {
    mine.iter().zip(theirs).all(|(a, b)| a.material == b.material)
}

pub(super) fn corner(m: &Model, me: &Arm, other: &Arm, phase: Option<&str>) -> Option<WallEnd> {
    if me.way.dot(other.way).abs() > 1e-9 {
        return None;
    }
    let (wall, neighbour) = (m.wall(me.id)?, m.wall(other.id)?);
    let node = |a: &Arm, w: &Wall| if a.at_end { w.end } else { w.start };
    // The walls need only stand together for some of their height: a corner where
    // one wall's top is offset from the other's, or their bases step, is the same
    // corner in plan, and the caps by height sort out where each stops. Requiring
    // equal bases and tops refused most of Fabio's real corners.
    if node(me, wall).dist(node(other, neighbour)) > 1e-6 || m.base_z(wall) >= m.top_z(neighbour) || m.base_z(neighbour) >= m.top_z(wall) {
        return None;
    }
    let reach = me.thick.max(other.thick);
    let composed = m.wall_snapshot_at(wall, phase).is_some() || m.wall_snapshot_at(neighbour, phase).is_some();
    let (mine, my_core) = corner_layers(m, me, reach, phase, composed)?;
    let (theirs, their_core) = corner_layers(m, other, reach, phase, composed)?;
    // Walk each arm clockwise to counterclockwise. Opposing sides meet in pairs: my
    // clockwise side against the other's counterclockwise, and the other way round.
    // Which of a wall's sides is clockwise depends on which end leaves the node.
    let cw_is_exterior = |a: &Arm| a.at_end;
    let agree = |my_exterior: bool| sides_agree(&side_layers(&mine, my_core, my_exterior), &side_layers(&theirs, their_core, !my_exterior));
    // Where a phase composition is in play, finishes of unlike material still meet
    // on the corner's diagonal, as walls meet at 45 degrees: ceramic against brick
    // is cut on the bisector, neither entering the other nor leaving a void. The
    // material agreement is only asked of a corner no snapshot touches.
    if !composed && (!agree(cw_is_exterior(me)) || !agree(!cw_is_exterior(me))) {
        return None;
    }
    let cross = |p, q| geom::line_intersection(p, p + me.way, q, q + other.way);
    let normal = me.way.perp();
    let other_normal = other.way.perp();
    let cw = cross(me.cw, other.ccw)?;
    let ccw = cross(me.ccw, other.cw)?;
    // How far in from a face each boundary of a build-up lies, exterior first, and where
    // its core starts and ends in the same measure.
    let bounds = |layers: &[Layer]| {
        let mut out = vec![0.0];
        let mut at = 0.0;
        for l in layers {
            at += l.thickness;
            out.push(at);
        }
        out
    };
    let my_bounds = bounds(&mine);
    let my_total = *my_bounds.last()?;
    // A boundary's turn on one side of the corner: where my boundary line crosses the
    // neighbour's line for the boundary at the same distance from the core on the
    // meeting side. A boundary of mine past everything the neighbour carries on that
    // side — the face of a finish only I have — ends on the neighbour's face itself.
    // `cw_side` is the clockwise corner; the other is counterclockwise.
    let turn = |k: usize, cw_side: bool| -> Option<P2> {
        // My boundary's distance from my core, on the side the corner is.
        let exterior = cw_side == cw_is_exterior(me);
        let from_core = if exterior { my_bounds[my_core] - my_bounds[k] } else { my_bounds[k] - my_bounds[my_core + 1] };
        // The neighbour's side that meets it, and how thick its finishes there are.
        let their_side: f64 = side_layers(&theirs, their_core, !exterior).iter().map(|l| l.thickness).sum();
        let into_theirs = (their_side - from_core).max(0.0);
        if cw_side {
            // My boundary line, `d` in from my clockwise face; the neighbour's line
            // `into_theirs` in from its counterclockwise face.
            let d = if cw_is_exterior(me) { my_bounds[k] } else { my_total - my_bounds[k] };
            cross(me.cw + normal * d, other.ccw - other_normal * into_theirs)
        } else {
            let d = if cw_is_exterior(me) { my_total - my_bounds[k] } else { my_bounds[k] };
            cross(me.ccw - normal * d, other.cw + other_normal * into_theirs)
        }
    };
    let core_cw = turn(if cw_is_exterior(me) { my_core } else { my_core + 1 }, true)?;
    let core_ccw = turn(if cw_is_exterior(me) { my_core + 1 } else { my_core }, false)?;
    let cw_is_outer = (core_cw - core_ccw).dot(me.way) < 0.0;
    let (outer, inner) = if cw_is_outer { (core_cw, core_ccw) } else { (core_ccw, core_cw) };
    // The wall of the lower GUID carries its structure to the return's far core face, and the return
    // stops at the near core face of the through wall. An id is given anew when the corner comes in
    // from another file; a GUID never changes, so the same core runs through wherever the corner goes.
    let through = m.guid(me.id) < m.guid(other.id);
    let (through_way, return_way) = if through { (me.way, other.way) } else { (other.way, me.way) };
    let elbow = geom::line_intersection(outer, outer + return_way, inner, inner + through_way)?;
    let mut core = if through == cw_is_outer { [core_cw, elbow] } else { [elbow, core_ccw] };
    // Every boundary's turn, exterior to interior: the exterior group's boundaries turn
    // at the corner their side faces, the interior group's at the other, and the core's
    // two boundaries are the core corners themselves.
    let mut turns = Vec::with_capacity(mine.len() + 1);
    for k in 0..=mine.len() {
        let point = if k == my_core {
            if cw_is_exterior(me) { core_cw } else { core_ccw }
        } else if k == my_core + 1 {
            if cw_is_exterior(me) { core_ccw } else { core_cw }
        } else if k < my_core {
            turn(k, cw_is_exterior(me))?
        } else {
            turn(k, !cw_is_exterior(me))?
        };
        turns.push(point);
    }
    // The face turns are the corner points themselves, whatever the formula made of them.
    turns[0] = if cw_is_exterior(me) { cw } else { ccw };
    turns[mine.len()] = if cw_is_exterior(me) { ccw } else { cw };
    if !me.at_end {
        // Turns are read from the wall's start end in `layer_geometry`; core likewise.
        // They were gathered exterior-first either way, which is that reading already:
        // only the core's order follows the way the wall leaves the node.
        core.reverse();
    }
    Some(WallEnd {
        outline: vec![cw, core_cw, elbow, core_ccw, ccw],
        butt: Some(Butt { turns, core, core_band: my_core, draw_seam: !through && mine[my_core].material != theirs[their_core].material }),
    })
}
