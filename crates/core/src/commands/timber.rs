//! The `timber_framing` command.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Function, MAX_COORD};

use crate::timber::*;
use crate::walls::{self, Axis};

pub(crate) fn query(s: &mut Session, params: &Value) -> Result<Value, String> {
    let rule: Request = serde_json::from_value(params.clone()).map_err(|e| format!("timber_framing: {e}"))?;
    if [rule.spacing, rule.thickness, rule.depth, rule.header_height].iter().any(|&v| !v.is_finite() || v <= EPS || v > MAX_COORD)
        || rule.spacing <= rule.thickness
    {
        return Err("supply positive framing dimensions in mm and spacing greater than stud thickness".into());
    }
    let m = &s.model;
    let id = m.elements.id(rule.wall).ok_or("unknown framing wall")?;
    let w = m.wall(id).ok_or("select a wall for timber framing")?;
    if w.arc != 0. || w.attach_top.is_some() || w.attach_base.is_some() {
        return Err("timber framing requires a straight wall with flat, unattached top and base".into());
    }
    let ty = m.types.wall.get(&w.type_name).ok_or("unknown wall type")?;
    let (index, layer) = ty
        .layers
        .iter()
        .enumerate()
        .find(|(_, l)| l.guid == rule.layer || Some(l.id) == rule.layer.pending())
        .ok_or("select a layer belonging to this wall type")?;
    if layer.function != Function::Structure || (layer.thickness - rule.depth).abs() > EPS {
        return Err("select a structural layer matching the framing depth".into());
    }
    let wall = m.guid(id);
    let e = m.elements.get(rule.window).ok_or("unknown framing window")?;
    let Element::Window(o) = e else { return Err("select a rectangular hosted window".into()) };
    if o.host != wall {
        return Err("window belongs to another wall".into());
    }
    let window = m.elements.guid(rule.window).ok_or("unknown framing window")?;
    if m.lookup()
        .referrers(&wall)
        .any(|k| m.guid(k) != window && matches!(m.elements.get(k), Some(Element::Door(n)|Element::Window(n)) if n.host==wall))
    {
        return Err("timber framing supports one hosted window and no other openings".into());
    }
    if let Some(other) = touching_wall(m, id, w) {
        return Err(format!("timber framing requires an isolated wall; wall {other} meets it"));
    }
    let dims = m.opening_dims(e)?;
    let (middle, sill) = m.opening_middle(o);
    let cut = [middle - dims.width / 2., middle + dims.width / 2., sill, sill + dims.height];
    let axis = Axis::of(w);
    let (base, top) = walls::heights(m, w);
    let result = layout(&rule, axis.length(), top - base, cut, window)?;
    let interior = walls::boundaries(m, w)[index + 1];
    let origin = axis.at(0., interior);
    let dir = axis.tangent(0.);
    Ok(json!({"units":"mm","wall":wall,"layer":layer.guid,"window":window,"opening_xz":cut,
        "origin":[origin.0,origin.1,base],"x_axis":dir,"depth_axis":dir.perp(),"depth":layer.thickness,
        "members":result.members,"bays":result.bays}))
}
