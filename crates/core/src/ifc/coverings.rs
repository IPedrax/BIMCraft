//! A profile carried along a host (a wall's sweeps, a roof's fascias) as IFC products: each sweep one product of
//! its own, never part of its host's body, as Revit writes a wall sweep. By default an `IfcCovering` (a wall sweep's MOLDING,
//! which IFC4 added; a fascia USERDEFINED, as IFC has no value for one), covering its host: through `IfcRelCoversBldgElements`
//! in IFC4 and IFC2x3, and through `IfcRelAggregates` in IFC4.3, which deprecates the covers relation. A profile family's
//! Export to IFC As (`Family::ifc`) writes its sweeps as that class instead, as Revit's IfcExportAs does, standing in its host's
//! storey and covering nothing. Its body is the sweep's pieces as the 3D view draws them, each a closed face set (IFC2x3's
//! faceted B-rep), with its mitres, returns and the cuts doors and windows make; its GlobalId is the sweep's own GUID.

use super::{
    COVERING_COMMON, COVERING_COMMON_DEFINES, COVERING_MATERIALS, COVERING_OWN, COVERING_OWN_DEFINES, COVERS, ELEMENT, Schema, Step,
    classes, compress, fold, ifc_status, real, refs, s,
};
use crate::model::{Guid, Id, Model};
use crate::view3d::P3;
use crate::walls::sweeps::Built;

/// What a covering of a sweep is when its profile says nothing: IFC4's predefined type, or one of the user's (USERDEFINED,
/// with this as its object type).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Predefined(&'static str),
    User(&'static str),
}

/// A value of a sweep's own set.
pub(crate) enum Value {
    Label(String),
    Length(f64),
    /// Degrees.
    Angle(f64),
    Bool(bool),
}

/// A sweep along a host as the writer takes it: its GUID, its pieces (in the model), the name of its type (a wall sweep's
/// `Profile : Type`, a fascia's fascia type), the profile family and type it carries, the covering it is by default, its own
/// set's name and values, its tag, and its length where the element reports one (a fascia's Length); without it the length
/// is its volume over its section's area.
pub(crate) struct Swept<'a> {
    pub(crate) guid: Guid,
    pub(crate) pieces: Vec<Built>,
    pub(crate) label: String,
    pub(crate) profile: &'a str,
    pub(crate) type_name: &'a str,
    pub(crate) kind: Kind,
    pub(crate) set: &'static str,
    pub(crate) values: Vec<(&'static str, Value)>,
    pub(crate) tag: String,
    pub(crate) length: Option<f64>,
}

/// What a closed set of triangles holds, mm³.
fn volume(tris: &[[P3; 3]]) -> f64 {
    use crate::view3d::{cross, dot};
    tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum()
}

impl Step {
    /// Writes host `host`'s sweeps (`entity` its product, `storey` the placement of the storey it stands in, `base` that
    /// storey's height), and how they cover it. Returns the products that stand in the storey themselves, and IFC4.3's
    /// coverings, which are their host's parts: the caller puts them in the host's one parts relation, with its framing.
    pub(super) fn sweeps(&mut self, m: &Model, host: Id, entity: u64, storey: u64, base: f64, sweeps: Vec<Swept>) -> (Vec<u64>, Vec<u64>) {
        let mut covering = Vec::new();
        let mut standing = Vec::new();
        for sw in sweeps {
            if sw.pieces.is_empty() {
                continue;
            }
            let key = fold(sw.guid);
            let mut items = Vec::new();
            let mut made_of: Vec<u64> = Vec::new();
            let mut held = 0.0;
            for piece in &sw.pieces {
                let tris: Vec<[P3; 3]> = piece.tris.iter().map(|t| t.map(|p| [p[0], p[1], p[2] - base])).collect();
                held += volume(&tris);
                let set = self.faceset(&tris);
                let material = piece.material.trim();
                if !material.is_empty() {
                    let (material, style) = self.material_style(m, material);
                    if let Some(style) = style {
                        self.add(format!("IFCSTYLEDITEM(#{set},(#{style}),$)"));
                    }
                    if !made_of.contains(&material) {
                        made_of.push(material);
                    }
                }
                items.push(set);
            }
            let shape = self.tessellated(&items);
            let at = self.place(Some(storey), (0.0, 0.0, 0.0), None);
            let family = m.families.get(sw.profile);
            let label = sw.label.clone();
            let name = s(&label);
            let (class, kind, object) = match family.filter(|f| f.remembered().is_some()) {
                Some(f) => {
                    let (class, kind, object) = f.ifc();
                    (class.into_owned(), kind.into_owned(), object.map(|o| s(&o)))
                }
                None => match sw.kind {
                    Kind::Predefined(p) => ("IFCCOVERING".to_string(), format!(".{p}."), None),
                    Kind::User(o) => ("IFCCOVERING".to_string(), ".USERDEFINED.".to_string(), Some(s(o))),
                },
            };
            let schema = classes::class(&class);
            let tail = schema.map_or_else(|| format!(",{kind}"), |c| classes::fill(c.1, &kind));
            let object = object.unwrap_or_else(|| "$".to_string());
            let global = s(&compress(sw.guid.as_u128()));
            let ent = self.add(format!("{class}({global},$,{name},$,{object},#{at},#{shape},{}{tail})", s(&sw.tag)));
            // Its type object, of the class it is: a type can't be USERDEFINED without saying what it is, so one is none defined.
            if let Some(attributes) = schema.and_then(|c| c.2) {
                let (before, after) = classes::around(attributes);
                let type_kind = if kind == ".USERDEFINED." { ".NOTDEFINED." } else { kind.as_str() };
                self.typed_with(&format!("{class}TYPE"), &before, type_kind, &after, &label, ent);
            }
            match made_of.as_slice() {
                [] => {}
                [one] => {
                    self.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{one})", self.guid(COVERING_MATERIALS, key)));
                }
                several => {
                    let set = self.made_of(&name, several);
                    self.add(format!("IFCRELASSOCIATESMATERIAL({},$,$,$,(#{ent}),#{set})", self.guid(COVERING_MATERIALS, key)));
                }
            }
            let is_covering = class == "IFCCOVERING";
            if is_covering {
                let mut common = vec![self.add(format!("IFCPROPERTYSINGLEVALUE('Reference',$,IFCIDENTIFIER({name}),$)"))];
                if crate::phasing::any(m)
                    && let Some(status) = m.elements.get(host).and_then(|e| ifc_status(m, e))
                {
                    common.push(self.add(format!("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('{status}')),$)")));
                }
                self.define(ent, "Pset_CoveringCommon", &common, (COVERING_COMMON, COVERING_COMMON_DEFINES), key);
            }
            let mut own = vec![
                self.add(format!("IFCPROPERTYSINGLEVALUE('Profile',$,IFCLABEL({}),$)", s(sw.profile))),
                self.add(format!("IFCPROPERTYSINGLEVALUE('Type',$,IFCLABEL({}),$)", s(sw.type_name))),
                self.add(format!("IFCPROPERTYSINGLEVALUE('Host',$,IFCIDENTIFIER({}),$)", self.guid(ELEMENT, host))),
            ];
            for (n, v) in &sw.values {
                let value = match v {
                    Value::Label(t) => format!("IFCLABEL({})", s(t)),
                    Value::Length(x) => format!("IFCLENGTHMEASURE({})", real(*x)),
                    Value::Angle(x) => format!("IFCPLANEANGLEMEASURE({})", real(x.to_radians())),
                    Value::Bool(b) => format!("IFCBOOLEAN({})", if *b { ".T." } else { ".F." }),
                };
                own.push(self.add(format!("IFCPROPERTYSINGLEVALUE({},$,{value},$)", s(n))));
            }
            self.define(ent, sw.set, &own, (COVERING_OWN, COVERING_OWN_DEFINES), key);
            // Its section's area and what it holds; its length is the element's own, else the one over the other, along the
            // section's middle.
            let area: f64 = family
                .and_then(|f| f.profile_regions(sw.type_name, &Default::default()).ok())
                .map_or(0.0, |r| r.iter().map(|g| g.area().abs()).sum());
            let mut values = vec![("NetVolume", "VOLUME", held.abs() / 1e9)];
            if area > 0.0 {
                values.insert(0, ("CrossSectionArea", "AREA", area / 1e6));
                values.insert(0, ("Length", "LENGTH", sw.length.unwrap_or(held.abs() / area)));
            } else if let Some(l) = sw.length {
                values.insert(0, ("Length", "LENGTH", l));
            }
            self.quantities(ent, "BIMCraft_CoveringQuantities", &values, key);
            if is_covering {
                covering.push(ent);
            }
            if !is_covering || self.schema != Schema::Ifc4x3 {
                standing.push(ent);
            }
        }
        if self.schema == Schema::Ifc4x3 {
            return (standing, covering);
        }
        if !covering.is_empty() {
            self.add(format!("IFCRELCOVERSBLDGELEMENTS({},$,$,$,#{entity},({}))", self.guid(COVERS, host), refs(&covering)));
        }
        (standing, Vec::new())
    }
}
