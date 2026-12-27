//! A default Butt for a pair of compound walls at a square corner: the finishes wrap
//! round the structure of the wall they meet, however many of them a phase's composition
//! carries, instead of every layer mitring on the diagonal. The structure is one layer
//! (a wall snapshot keeps the type's structure layers, thickened or not); the
//! finishes either side of it may be any number, and the two walls need not carry the
//! same ones — a finish one wall gains in a renovation and its neighbour does not still
//! ends on the neighbour's face, as it does on site.
//!
//! Where a phase composition is in play the corner keeps the mitre the walls had
//! before the snapshot: the outline is the ordinary diagonal cap and every layer
//! boundary turns on the diagonal, the finishes meeting at 45 degrees. Extending
//! the butt outline to snapshot walls turned meetings that were mitred into
//! straight elbows, with graphic artefacts on the wall tops where Fabio's walls
//! meet — the butt is the compound type's own corner, kept where no snapshot is
//! involved, as it always was.
use super::{Arm, WallEnd};
use crate::geom::{self, P2};
use crate::model::{Element, Function, Layer, Location, Model, Wall};

pub(super) struct Butt {
    // Exterior to interior, one turn per layer boundary. The long lines between layers
    // end at these turns.
    pub(super) turns: Vec<P2>,
    // The actual end of the structural band, also exterior to interior.
    pub(super) core: [P2; 2],
    // Which band is the structure's, exterior first: the one `core` ends.
    pub(super) core_band: usize,
    pub(super) draw_seam: bool,
    // A phase composition is in play: the corner mitres as it did before the
    // snapshot, every band ending on the diagonal of its turns, the structure's
    // included — no butt elbow in the outline or the core band.
    pub(super) mitre: bool,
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
    // An opening within the join can cut away a returning band. Leave the butt
    // corner to the ordinary cap; a mitred composition corner is not barred —
    // its bands end on the diagonal and the opening cuts them as it cuts any
    // band. Barring it refused Fabio's 100137/100135 corner (a window near
    // 100135's end), so 100137 mitred with the wall running on and its brick
    // band ran through 100135's structure.
    let guid = m.guid(a.id);
    let occupied = !composed
        && m.lookup().referrers(&guid).any(|id| {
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
    // equal bases and tops refused most of Fabio's real corners. Their location
    // lines need not end at the same point either: walls drawn on different lines
    // meet with their ends offset by up to a thickness (`ends_meet`, which put
    // these arms at the node), and the corner is still the crossing of their
    // faces. Requiring coincident ends refused Fabio's 100323/100246 corner,
    // offset 70 mm, and its finish bands mitred instead of closing.
    let reach = me.thick.max(other.thick);
    if node(me, wall).dist(node(other, neighbour)) > reach || m.base_z(wall) >= m.top_z(neighbour) || m.base_z(neighbour) >= m.top_z(wall) {
        return None;
    }
    let composed = m.wall_snapshot_at(wall, phase).is_some() || m.wall_snapshot_at(neighbour, phase).is_some();
    let (mine, my_core) = corner_layers(m, me, reach, phase, composed)?;
    let (theirs, their_core) = corner_layers(m, other, reach, phase, composed)?;
    // Walk each arm clockwise to counterclockwise. Opposing sides meet in pairs: my
    // clockwise side against the other's counterclockwise, and the other way round.
    // Which of a wall's sides is clockwise depends on which end leaves the node:
    // leaving from its end, its exterior face is clockwise; from its start, its
    // interior face is. So the side of mine at the clockwise corner is exterior
    // exactly when I leave from my end, and the side of the other's meeting it —
    // its counterclockwise side — is exterior exactly when it leaves from its
    // start. Pairing mine with the opposite designation of the other's, as an
    // earlier version of this corner did, is only right when both walls leave
    // from the same kind of end; drawn head to tail round a corner, as Fabio's
    // yard walls are, exterior meets exterior and the pairing was wrong.
    let cw_is_exterior = |a: &Arm| a.at_end;
    let agree = |cw_side: bool| {
        sides_agree(&side_layers(&mine, my_core, cw_side == me.at_end), &side_layers(&theirs, their_core, cw_side != other.at_end))
    };
    // Where a phase composition is in play, finishes of unlike material still meet
    // on the corner's diagonal, as walls meet at 45 degrees: ceramic against brick
    // is cut on the bisector, neither entering the other nor leaving a void. The
    // material agreement is only asked of a corner no snapshot touches.
    if !composed {
        // No snapshot on either wall: the compound type's own corner, exactly as
        // it was before phase compositions — finish/structure/finish types only,
        // drawn on their centre lines, unattached, ends coincident, bases and
        // tops equal, finishes agreeing side for side. Anything else is the
        // ordinary cap. The loosened corner below is only for a composition
        // in play; extending it to every compound wall broke the butt order
        // (guid through-wall, seam) and mitred junctions the main keeps square.
        let plain = |w: &Wall, layers: &[Layer]| {
            layers.len() == 3
                && layers[0].function == Function::Finish
                && layers[1].function == Function::Structure
                && layers[2].function == Function::Finish
                && w.location == Location::Centre
                && w.attach_base.is_none()
                && w.attach_top.is_none()
        };
        if !plain(wall, &mine)
            || !plain(neighbour, &theirs)
            || node(me, wall).dist(node(other, neighbour)) > 1e-6
            || (m.own_base(wall) - m.own_base(neighbour)).abs() > 1e-6
            || (m.own_top(wall) - m.own_top(neighbour)).abs() > 1e-6
            || !agree(true)
            || !agree(false)
        {
            return None;
        }
        let cross = |p, q| geom::line_intersection(p, p + me.way, q, q + other.way);
        let normal = me.way.perp();
        let other_normal = other.way.perp();
        let cw = cross(me.cw, other.ccw)?;
        let ccw = cross(me.ccw, other.cw)?;
        let sides = |arm: &Arm| if arm.at_end { [0, 2] } else { [2, 0] };
        let [cw_finish, ccw_finish] = sides(me);
        let [other_cw, other_ccw] = sides(other);
        let core_cw = cross(me.cw + normal * mine[cw_finish].thickness, other.ccw - other_normal * theirs[other_ccw].thickness)?;
        let core_ccw = cross(me.ccw - normal * mine[ccw_finish].thickness, other.cw + other_normal * theirs[other_cw].thickness)?;
        let cw_is_outer = (core_cw - core_ccw).dot(me.way) < 0.0;
        let (outer, inner) = if cw_is_outer { (core_cw, core_ccw) } else { (core_ccw, core_cw) };
        let through = m.guid(me.id) < m.guid(other.id);
        let (through_way, return_way) = if through { (me.way, other.way) } else { (other.way, me.way) };
        let elbow = geom::line_intersection(outer, outer + return_way, inner, inner + through_way)?;
        let mut core = if through == cw_is_outer { [core_cw, elbow] } else { [elbow, core_ccw] };
        // Turns exterior to interior, as `layer_geometry` indexes them by boundary.
        let mut turns = if me.at_end { vec![cw, core_cw, core_ccw, ccw] } else { vec![ccw, core_ccw, core_cw, cw] };
        if !me.at_end {
            core.reverse();
        }
        let _ = &mut turns;
        return Some(WallEnd {
            outline: vec![cw, core_cw, elbow, core_ccw, ccw],
            butt: Some(Butt { turns, core, core_band: 1, draw_seam: !through && mine[1].material != theirs[1].material, mitre: false }),
        });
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
        // At the clockwise corner the neighbour's counterclockwise side meets mine,
        // exterior exactly when it leaves from its start; at the other corner its
        // clockwise side, exterior exactly when it leaves from its end. Reading the
        // opposite side's thickness here — the pairing an earlier version made —
        // cut every finish band of a head-to-tail corner by the wrong side: where
        // the finish was on the corner's inner side both bands stopped at the
        // corner point and left the finish square empty (Fabio's yard walls,
        // ceramic inside), and where it was on the outer side both bands ran over
        // the square and overlapped, which same-material finishes hid (his
        // 100386/100387 corner, the one that looked right).
        let their_side: f64 = side_layers(&theirs, their_core, cw_side != other.at_end).iter().map(|l| l.thickness).sum();
        let my_side: f64 = side_layers(&mine, my_core, exterior).iter().map(|l| l.thickness).sum();
        // Unlike build-ups on the meeting side — Fabio's 100386 gained a cement
        // substrate its neighbour 100387 did not — still split the finish region
        // on one shared polyline: straight along the thicker side's excess, then
        // diagonal. A boundary farther from my core than everything the
        // neighbour carries on that side — the face of a finish only I have —
        // ends on the neighbour's face, as it does on site. Clamping the
        // crossing to both sides' thicknesses is that polyline;
        // running a boundary to the neighbour's face instead overlapped the
        // neighbour's finish band in the corner square, coplanar faces
        // disputing depth as the camera moved.
        let into_theirs = (their_side - from_core).abs().min(my_side).min(their_side);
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
    // With a snapshot in play the outline is the mitre cap the walls had before
    // it — corner point, centre-line crossing, corner point — and the bands end
    // on their turns' diagonal. Without one, the compound type's butt outline.
    let outline = if composed {
        let hub = geom::line_intersection(me.centre, me.centre + me.way, other.centre, other.centre + other.way).unwrap_or(elbow);
        vec![cw, hub, ccw]
    } else {
        vec![cw, core_cw, elbow, core_ccw, ccw]
    };
    Some(WallEnd {
        outline,
        butt: Some(Butt {
            turns,
            core,
            core_band: my_core,
            draw_seam: !composed && !through && mine[my_core].material != theirs[their_core].material,
            mitre: composed,
        }),
    })
}
