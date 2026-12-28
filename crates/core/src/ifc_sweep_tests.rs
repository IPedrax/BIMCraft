//! Wall sweeps in IFC: each sweep a covering of its wall (`IfcCovering` MOLDING, IFC2x3's USERDEFINED one), its body the
//! sweep's own pieces as closed face sets, its GlobalId from the sweep's GUID, related to its wall and contained in the wall's
//! storey; typed by its profile's type, in its material, with its common set, its own values and its quantities; written as
//! another class where its profile family says so (Export to IFC As). Read through the STEP file's entity references.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::ifc::{self, Origin, Schema};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A profile family "Band": 100 deep by 200 high out from the face above its origin (type `Small`), 150 by 300 (`Large`).
fn band(s: &mut Session) {
    run(
        s,
        "family",
        json!({"name": "Band", "category": "profile",
               "parameters": [{"name": "Depth", "kind": "length", "value": 100}, {"name": "Height", "kind": "length", "value": 200}],
               "types": {"Small": {}, "Large": {"Depth": 150, "Height": 300}},
               "profile": [{"start": [0, 0], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": ["Depth", "Height"]},
                           {"start": ["Depth", "Height"], "end": [0, "Height"]}, {"start": [0, "Height"], "end": [0, 0]}]}),
    );
}

/// A 4 m square room of walls, 3 m high, and the profile family "Band".
fn room() -> (Session, Vec<Id>) {
    let mut s = Session::new();
    band(&mut s);
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [0, 4000], [4000, 4000], [4000, 0], [0, 0]], "height": 3000}));
    let ids = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    (s, ids)
}

/// One wall 4 m long from the origin east, 3 m high, and "Band".
fn one_wall() -> (Session, Id) {
    let mut s = Session::new();
    band(&mut s);
    let r = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "height": 3000}));
    (s, r["ids"][0].as_u64().unwrap() as Id)
}

/// A STEP file read back: each entity's class and attributes by its number.
pub(crate) struct File(BTreeMap<u64, (String, Vec<String>)>);

impl File {
    pub(crate) fn read(text: &str) -> File {
        let mut all = BTreeMap::new();
        for line in text.lines().filter(|l| l.starts_with('#')) {
            let (head, body) = line.split_once('=').unwrap();
            let body = body.strip_suffix(';').unwrap();
            let open = body.find('(').unwrap();
            let n: u64 = head[1..].parse().unwrap();
            assert!(all.insert(n, (body[..open].to_string(), split(&body[open + 1..body.len() - 1]))).is_none(), "#{n} twice");
        }
        // Every reference is to an entity written.
        for (n, (_, args)) in &all {
            for a in args {
                for r in a.split('#').skip(1) {
                    let to: u64 = r.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap();
                    assert!(all.contains_key(&to), "#{n} points at #{to}, which isn't written");
                }
            }
        }
        File(all)
    }

    pub(crate) fn of(&self, class: &str) -> Vec<u64> {
        self.0.iter().filter(|(_, (c, _))| c == class).map(|(n, _)| *n).collect()
    }

    pub(crate) fn args(&self, n: u64) -> &[String] {
        &self.0[&n].1
    }

    pub(crate) fn class(&self, n: u64) -> &str {
        &self.0[&n].0
    }

    /// The relations of `class` whose attribute `at` names `n` (as one reference or in a list).
    pub(crate) fn relating(&self, class: &str, at: usize, n: u64) -> Vec<u64> {
        self.of(class).into_iter().filter(|r| refs(&self.args(*r)[at]).contains(&n)).collect()
    }

    /// The representation items of product `n`'s body.
    pub(crate) fn items(&self, n: u64) -> Vec<u64> {
        let shape = reference(&self.args(n)[6]);
        refs(&self.args(shape)[2]).into_iter().filter(|r| self.args(*r)[1] == "'Body'").flat_map(|r| refs(&self.args(r)[3])).collect()
    }

    /// The points of face set (or faceted B-rep) `n`, placed in the model by the placements over it from `product`'s up.
    pub(crate) fn points(&self, product: u64, n: u64) -> Vec<[f64; 3]> {
        let local: Vec<[f64; 3]> = match self.class(n) {
            "IFCTRIANGULATEDFACESET" => {
                let list = reference(&self.args(n)[0]);
                tuples(&self.args(list)[0])
            }
            "IFCFACETEDBREP" => {
                let mut pts = Vec::new();
                let shell = reference(&self.args(n)[0]);
                for face in refs(&self.args(shell)[0]) {
                    for bound in refs(&self.args(face)[0]) {
                        let lp = reference(&self.args(bound)[0]);
                        for p in refs(&self.args(lp)[0]) {
                            pts.extend(tuples(&format!("({})", self.args(p)[0])));
                        }
                    }
                }
                pts
            }
            other => panic!("#{n} is a {other}"),
        };
        let mut at = reference(&self.args(product)[5]);
        let mut placements = Vec::new();
        loop {
            let rel = reference(&self.args(at)[1]);
            placements.push(rel);
            match self.args(at)[0].as_str() {
                "$" => break,
                up => at = reference(up),
            }
        }
        local
            .into_iter()
            .map(|mut p| {
                for a in &placements {
                    let o = tuples(&format!("({})", self.args(reference(&self.args(*a)[0]))[0]))[0];
                    let z = self.direction(&self.args(*a)[1], [0.0, 0.0, 1.0]);
                    let x = self.direction(&self.args(*a)[2], [1.0, 0.0, 0.0]);
                    let y = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
                    p = [0, 1, 2].map(|k| o[k] + x[k] * p[0] + y[k] * p[1] + z[k] * p[2]);
                }
                p
            })
            .collect()
    }

    fn direction(&self, arg: &str, none: [f64; 3]) -> [f64; 3] {
        if arg == "$" {
            return none;
        }
        tuples(&format!("({})", self.args(reference(arg))[0]))[0]
    }

    /// The properties of set `name` on `n`: name to value as written.
    pub(crate) fn set(&self, n: u64, name: &str) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for rel in self.relating("IFCRELDEFINESBYPROPERTIES", 4, n) {
            let set = reference(&self.args(rel)[5]);
            if self.args(set)[2] != format!("'{name}'") {
                continue;
            }
            let at = if self.class(set) == "IFCELEMENTQUANTITY" { 5 } else { 4 };
            for p in refs(&self.args(set)[at]) {
                let a = self.args(p);
                let value = if self.class(p) == "IFCPROPERTYSINGLEVALUE" { a[2].clone() } else { a[3].clone() };
                out.insert(a[0].trim_matches('\'').to_string(), value);
            }
        }
        out
    }
}

/// STEP attributes split at their own commas.
fn split(inner: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth, mut quoted) = (Vec::new(), String::new(), 0, false);
    for c in inner.chars() {
        match c {
            '\'' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out
}

pub(crate) fn reference(a: &str) -> u64 {
    a.trim_start_matches('#').parse().unwrap_or_else(|_| panic!("{a} isn't a reference"))
}

pub(crate) fn refs(a: &str) -> Vec<u64> {
    a.split('#').skip(1).map(|r| r.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap()).collect()
}

/// `((1.,2.,3.),(4.,5.,6.))` or `((1.,2.,3.))` as points.
fn tuples(a: &str) -> Vec<[f64; 3]> {
    a.trim_start_matches('(')
        .trim_end_matches(')')
        .split("),(")
        .map(|t| {
            let v: Vec<f64> = t.split(',').map(|x| x.parse().unwrap()).collect();
            [v[0], v[1], *v.get(2).unwrap_or(&0.0)]
        })
        .collect()
}

fn export(s: &Session) -> File {
    File::read(&ifc::export(&s.model))
}

fn export_as(s: &Session, schema: Schema) -> File {
    File::read(&ifc::export_as(&s.model, Origin::default(), schema))
}

/// The bounds of points.
pub(crate) fn bounds(pts: impl IntoIterator<Item = [f64; 3]>) -> [[f64; 3]; 2] {
    pts.into_iter()
        .fold([[f64::MAX; 3], [f64::MIN; 3]], |[lo, hi], p| [[0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k]))])
}

pub(crate) fn near(a: [[f64; 3]; 2], b: [[f64; 3]; 2]) -> bool {
    (0..2).all(|i| (0..3).all(|k| (a[i][k] - b[i][k]).abs() < 0.01))
}

/// Wall `id`'s sweep `i`'s GUID as an IFC GlobalId.
fn sweep_guid(s: &Session, id: Id, i: usize) -> crate::ids::Guid {
    s.model.wall(id).unwrap().sweeps[i].guid
}

#[test]
fn a_wall_sweep_is_a_molding_covering_of_its_wall_in_the_walls_storey() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": 1000}));
    let f = export(&s);
    let coverings = f.of("IFCCOVERING");
    assert_eq!(coverings.len(), 4, "one covering for each wall's sweep");
    for c in &coverings {
        assert_eq!(f.args(*c)[8], ".MOLDING.");
        // Each covers one wall, once, and stands in that wall's storey.
        let covers = f.relating("IFCRELCOVERSBLDGELEMENTS", 5, *c);
        assert_eq!(covers.len(), 1, "covered once");
        let wall = reference(&f.args(covers[0])[4]);
        assert_eq!(f.class(wall), "IFCWALL");
        let held = |p: u64| -> Vec<u64> {
            f.relating("IFCRELCONTAINEDINSPATIALSTRUCTURE", 4, p).iter().map(|r| reference(&f.args(*r)[5])).collect()
        };
        assert_eq!(held(*c).len(), 1);
        assert_eq!(held(*c), held(wall), "in its wall's storey");
    }
    // Each wall is covered by one relation naming its covering.
    let walls = f.of("IFCWALL");
    for w in &walls {
        let covers = f.relating("IFCRELCOVERSBLDGELEMENTS", 4, *w);
        assert_eq!(covers.len(), 1);
        assert_eq!(refs(&f.args(covers[0])[5]).len(), 1);
    }
}

#[test]
fn a_sweeps_body_is_its_pieces_in_the_model_where_the_3d_view_draws_them() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": 1000}));
    // A door at the sweep's height cuts the first wall's in two: one product, two items.
    run(&mut s, "door", json!({"wall": ids[0], "offset": 2000}));
    let f = export(&s);
    let by_guid: BTreeMap<String, u64> = f.of("IFCCOVERING").into_iter().map(|c| (f.args(c)[0].clone(), c)).collect();
    for id in &ids {
        let built = crate::walls::sweeps::built(&s.model, *id, None);
        let g = format!("'{}'", ifc::compress(sweep_guid(&s, *id, 0).as_u128()));
        let c = *by_guid.get(&g).unwrap_or_else(|| panic!("no covering of GlobalId {g}: {:?}", by_guid.keys()));
        let items = f.items(c);
        assert_eq!(items.len(), built.len(), "one item for each piece");
        for (item, piece) in items.iter().zip(&built) {
            assert_eq!(f.class(*item), "IFCTRIANGULATEDFACESET");
            assert_eq!(f.args(*item)[2], ".T.", "closed");
            let want = bounds(piece.tris.iter().flatten().copied());
            let got = bounds(f.points(c, *item));
            assert!(near(got, want), "{got:?} against {want:?}");
        }
    }
    assert_eq!(crate::walls::sweeps::built(&s.model, ids[0], None).len(), 2);
}

#[test]
fn a_sweeps_global_id_is_its_own_and_stays_when_another_is_taken_off() {
    let (mut s, id) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 500}));
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 2000}));
    let second = format!("'{}'", ifc::compress(sweep_guid(&s, id, 1).as_u128()));
    let a = export(&s);
    let ids: Vec<String> = a.of("IFCCOVERING").into_iter().map(|c| a.args(c)[0].clone()).collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&second));
    let again = export(&s);
    assert_eq!(again.of("IFCCOVERING").into_iter().map(|c| again.args(c)[0].clone()).collect::<Vec<_>>(), ids, "the same on every export");
    run(&mut s, "wall_sweep_remove", json!({"wall": id, "sweep": 0}));
    let b = export(&s);
    let left: Vec<String> = b.of("IFCCOVERING").into_iter().map(|c| b.args(c)[0].clone()).collect();
    assert_eq!(left, [second], "the one left keeps its GlobalId");
}

#[test]
fn a_sweep_leaves_its_walls_own_body_as_it_was() {
    let (mut s, id) = one_wall();
    let body = |f: &File| -> Vec<String> {
        let wall = f.of("IFCWALL")[0];
        f.items(wall).iter().map(|i| f.class(*i).to_string()).collect()
    };
    let before = export(&s);
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 500}));
    let after = export(&s);
    assert_eq!(body(&before), body(&after));
    let solid = |f: &File| f.args(f.of("IFCEXTRUDEDAREASOLID")[0])[3].clone();
    assert_eq!(solid(&before), solid(&after), "the wall's depth");
    assert!(before.of("IFCCOVERING").is_empty());
}

#[test]
fn a_sweep_that_cant_be_built_writes_nothing() {
    let (mut s, id) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 500}));
    // Its profile family gone from under it, as a file from elsewhere may hold it.
    s.model_mut().families.remove("Band");
    let f = export(&s);
    assert!(f.of("IFCCOVERING").is_empty());
    assert!(f.of("IFCRELCOVERSBLDGELEMENTS").is_empty());
}

#[test]
fn a_sweep_at_a_shared_origin_moves_with_its_wall() {
    let (mut s, id) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 500}));
    let f = export(&s);
    let c = f.of("IFCCOVERING")[0];
    let wall = f.of("IFCWALL")[0];
    let sweep = bounds(f.items(c).iter().flat_map(|i| f.points(c, *i)));
    let built = bounds(crate::walls::sweeps::built(&s.model, id, None).iter().flat_map(|b| b.tris.iter().flatten().copied()));
    assert!(near(sweep, built));
    // Every placement goes up to the site's, which a shared origin moves: the covering and the wall share it.
    let top = |f: &File, p: u64| {
        let mut at = reference(&f.args(p)[5]);
        while f.args(at)[0] != "$" {
            at = reference(&f.args(at)[0]);
        }
        at
    };
    assert_eq!(top(&f, c), top(&f, wall));
}

#[test]
fn sweeps_of_one_profile_type_share_one_covering_type() {
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": 1000}));
    run(&mut s, "wall_sweep", json!({"walls": [ids[0]], "profile": "Band", "type": "Large", "height": 2000}));
    let f = export(&s);
    let types = f.of("IFCCOVERINGTYPE");
    let names: Vec<&str> = types.iter().map(|t| f.args(*t)[2].as_str()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.contains(&"'Band : Small'") && names.contains(&"'Band : Large'"), "{names:?}");
    for t in &types {
        assert_eq!(f.args(*t)[9], ".MOLDING.");
        let rels = f.relating("IFCRELDEFINESBYTYPE", 5, *t);
        assert_eq!(rels.len(), 1, "related once");
        let n = refs(&f.args(rels[0])[4]).len();
        assert_eq!(n, if f.args(*t)[2] == "'Band : Small'" { 4 } else { 1 });
    }
}

#[test]
fn a_sweep_is_of_its_material_else_its_walls_look() {
    let (mut s, id) = one_wall();
    run(&mut s, "material", json!({"name": "Painted Wood", "color": [240, 240, 230]}));
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 500, "material": "Painted Wood"}));
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 2000}));
    let f = export(&s);
    let built = crate::walls::sweeps::built(&s.model, id, None);
    let looks: Vec<String> = built.iter().map(|b| b.material.clone()).collect();
    assert_eq!(looks[0], "Painted Wood");
    let coverings = f.of("IFCCOVERING");
    assert_eq!(coverings.len(), 2);
    for c in coverings {
        let rels = f.relating("IFCRELASSOCIATESMATERIAL", 4, c);
        let names: Vec<String> = rels.iter().map(|r| f.args(reference(&f.args(*r)[5]))[0].clone()).collect();
        let h: f64 =
            f.set(c, "BIMCraft_WallSweep")["Height"].trim_start_matches("IFCLENGTHMEASURE(").trim_end_matches(')').parse().unwrap();
        let want = if h < 1000.0 { "Painted Wood".to_string() } else { looks[1].clone() };
        if want.is_empty() {
            assert!(names.is_empty(), "{names:?}");
        } else {
            assert_eq!(names, [format!("'{want}'")]);
        }
    }
}

#[test]
fn a_sweep_carries_its_common_set_its_own_values_and_its_quantities() {
    let (mut s, id) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 0, "offset": 10}));
    let door = run(&mut s, "door", json!({"wall": id, "offset": 2000}))["id"].as_u64().unwrap();
    let f = export(&s);
    let c = f.of("IFCCOVERING")[0];
    let common = f.set(c, "Pset_CoveringCommon");
    assert_eq!(common["Reference"], "IFCIDENTIFIER('Band : Small')");
    let own = f.set(c, "BIMCraft_WallSweep");
    assert_eq!(own["Profile"], "IFCLABEL('Band')");
    assert_eq!(own["Type"], "IFCLABEL('Small')");
    assert_eq!(own["Face"], "IFCLABEL('exterior')");
    assert_eq!(own["Offset"], "IFCLENGTHMEASURE(10.)");
    let wall = f.of("IFCWALL")[0];
    assert_eq!(own["Host"], format!("IFCIDENTIFIER({})", f.args(wall)[0]));
    // Its length is the wall's run less the door it stops at: its volume over its section.
    let q = f.set(c, "BIMCraft_CoveringQuantities");
    let number = |k: &str| q[k].parse::<f64>().unwrap();
    let hole = {
        let m = &s.model;
        let (Some(e @ crate::model::Element::Door(o)), Some(w)) = (m.elements.get(door as Id), m.wall(id)) else { panic!("no door") };
        crate::walls::hole(m, w, e, o).unwrap()
    };
    let run_length = crate::walls::sweeps::run_length(&s.model, id, 0).unwrap();
    let want = run_length - (hole.s1 - hole.s0);
    assert!((number("Length") - want).abs() < 0.5, "{} against {want}", number("Length"));
    assert!((number("CrossSectionArea") - 0.02).abs() < 1e-9, "100 by 200 mm in m²");
    assert!((number("NetVolume") - 0.02 * want / 1000.0).abs() < 1e-6);
}

#[test]
fn a_profile_family_exported_as_another_class_makes_its_sweeps_that_class() {
    let (mut s, id) = one_wall();
    run(&mut s, "family", json!({"name": "Band", "ifc": {"class": "IFCBUILDINGELEMENTPROXY", "predefined": "ELEMENT"}}));
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 500}));
    let f = export(&s);
    assert!(f.of("IFCCOVERING").is_empty());
    assert!(f.of("IFCRELCOVERSBLDGELEMENTS").is_empty(), "only a covering covers");
    let proxies: Vec<u64> = f.of("IFCBUILDINGELEMENTPROXY").into_iter().filter(|p| !f.items(*p).is_empty()).collect();
    assert_eq!(proxies.len(), 1);
    assert_eq!(f.args(proxies[0])[8], ".ELEMENT.");
    assert!(f.set(proxies[0], "Pset_CoveringCommon").is_empty());
    assert_eq!(f.set(proxies[0], "BIMCraft_WallSweep")["Profile"], "IFCLABEL('Band')");
    let held = f.relating("IFCRELCONTAINEDINSPATIALSTRUCTURE", 4, proxies[0]);
    assert_eq!(held.len(), 1, "still in its storey");
}

#[test]
fn ifc2x3_writes_a_sweep_as_a_user_defined_molding_of_b_reps() {
    let (mut s, id) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 500}));
    let f = export_as(&s, Schema::Ifc2x3);
    let c = f.of("IFCCOVERING");
    assert_eq!(c.len(), 1);
    assert_eq!(f.args(c[0])[8], ".USERDEFINED.");
    assert_eq!(f.args(c[0])[4], "'MOLDING'", "the object type says what IFC2x3 has no value for");
    let items = f.items(c[0]);
    assert!(!items.is_empty() && items.iter().all(|i| f.class(*i) == "IFCFACETEDBREP"));
    let t = f.of("IFCCOVERINGTYPE");
    assert_eq!(t.len(), 1);
    assert_eq!(f.args(t[0])[9], ".USERDEFINED.");
    assert_eq!(f.args(t[0])[8], "'MOLDING'");
    let covers = f.relating("IFCRELCOVERSBLDGELEMENTS", 5, c[0]);
    assert_eq!(covers.len(), 1);
    // Every relation there has an owner history, which IFC2x3 requires.
    assert_eq!(f.class(reference(&f.args(covers[0])[1])), "IFCOWNERHISTORY");
}

#[test]
fn ifc4x3_writes_a_molding_aggregated_into_its_wall_as_its_covers_relation_is_deprecated_there() {
    let (mut s, id) = one_wall();
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 500}));
    let f = export_as(&s, Schema::Ifc4x3);
    let c = f.of("IFCCOVERING");
    assert_eq!(c.len(), 1);
    assert_eq!(f.args(c[0])[8], ".MOLDING.");
    assert!(f.of("IFCRELCOVERSBLDGELEMENTS").is_empty());
    let whole = f.relating("IFCRELAGGREGATES", 5, c[0]);
    assert_eq!(whole.len(), 1);
    assert_eq!(f.class(reference(&f.args(whole[0])[4])), "IFCWALL");
    // An aggregated part stands in no storey of its own: its whole does.
    assert!(f.relating("IFCRELCONTAINEDINSPATIALSTRUCTURE", 4, c[0]).is_empty());
}

#[test]
fn ifc4x3_puts_a_framed_walls_sweeps_and_members_in_its_one_parts_relation() {
    let mut s = Session::new();
    band(&mut s);
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "2x4", "layers": [{"function": "structure", "material": "Timber", "thickness": 89}]}),
    );
    run(&mut s, "type", json!({"category": "framing", "name": "Cabin", "spacing": 406}));
    let id = run(&mut s, "wall", json!({"points": [[0, 0], [4000, 0]], "type": "2x4", "height": 2448}))["ids"][0].as_u64().unwrap() as Id;
    run(&mut s, "frame", json!({"id": id, "type": "Cabin"}));
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 500}));
    let f = export_as(&s, Schema::Ifc4x3);
    let wall = f.of("IFCWALL")[0];
    let wholes = f.relating("IFCRELAGGREGATES", 4, wall);
    assert_eq!(wholes.len(), 1, "one decomposition of the wall");
    let parts = refs(&f.args(wholes[0])[5]);
    let covering = f.of("IFCCOVERING");
    assert_eq!(covering.len(), 1);
    assert!(parts.contains(&covering[0]));
    assert!(parts.iter().any(|p| f.class(*p) == "IFCMEMBER"), "its studs are its parts too");
}

#[test]
fn a_house_with_sweeps_comes_back_from_its_ifc_with_its_walls_and_no_ceilings_made_of_them() {
    for schema in [Schema::Ifc4, Schema::Ifc4x3, Schema::Ifc2x3] {
        round_trip(schema);
    }
}

fn round_trip(schema: Schema) {
    use crate::model::Element;
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": 1000}));
    let text = ifc::export_as(&s.model, Origin::default(), schema);
    let i = crate::import::ifc(text.as_bytes(), "sweeps").unwrap();
    let m = &i.model;
    let count = |f: fn(&Element) -> bool| m.elements.values().filter(|e| f(e)).count();
    assert_eq!(count(|e| matches!(e, Element::Wall(_))), 4);
    assert_eq!(count(|e| matches!(e, Element::Ceiling(_))), 0, "a molding is no ceiling");
    // Each sweep is back as a component of a generic family, where it was.
    let parts: Vec<&crate::model::Component> =
        m.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c) } else { None }).collect();
    assert_eq!(parts.len(), 4, "{schema:?}: {:?}", i.skipped);
    let want: Vec<[[f64; 3]; 2]> = ids
        .iter()
        .map(|id| bounds(crate::walls::sweeps::built(&s.model, *id, None).iter().flat_map(|b| b.tris.iter().flatten().copied())))
        .collect();
    for (id, c) in m.elements.iter().filter(|(_, e)| matches!(e, Element::Component(_))) {
        let tris: Vec<[f64; 3]> = crate::view3d::solids(m)
            .into_iter()
            .filter(|x| x.owner() == *id)
            .flat_map(|x| match x {
                crate::view3d::Solid::Mesh { tris, .. } => tris.into_iter().flatten().collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect();
        let got = bounds(tris);
        assert!(want.iter().any(|w| near(*w, got)), "{got:?} isn't a sweep's {want:?} ({c:?})");
    }
}

/// With `BIMCRAFT_IFC_OUT` set to a folder, writes a room with sweeps (one cut by a door, one of a second type, one
/// vertical) in each schema there, to open in IfcOpenShell or a viewer ([looking at the result](../../../docs/areas/looking-at-results.md)).
#[test]
fn sweeps_written_for_a_look() {
    let Ok(dir) = std::env::var("BIMCRAFT_IFC_OUT") else { return };
    let (mut s, ids) = room();
    run(&mut s, "wall_sweep", json!({"walls": ids, "profile": "Band", "type": "Small", "height": 1000}));
    run(&mut s, "wall_sweep", json!({"walls": [ids[1]], "profile": "Band", "type": "Large", "height": 2500}));
    run(&mut s, "wall_sweep", json!({"walls": [ids[2]], "profile": "Band", "type": "Small", "vertical": true, "along": 2000}));
    run(&mut s, "door", json!({"wall": ids[0], "offset": 2000}));
    for (schema, name) in [(Schema::Ifc4, "ifc4"), (Schema::Ifc4x3, "ifc4x3"), (Schema::Ifc2x3, "ifc2x3")] {
        let path = std::path::Path::new(&dir).join(format!("sweeps-{name}.ifc"));
        std::fs::write(path, ifc::export_as(&s.model, Origin::default(), schema)).unwrap();
    }
}

#[test]
fn a_sweep_on_a_curved_wall_is_a_molding_covering_of_it_too() {
    let mut s = Session::new();
    band(&mut s);
    let id = run(&mut s, "wall", json!({"points": [[4000, 0], [0, 4000]], "arc": 90, "height": 3000}))["ids"][0].as_u64().unwrap();
    run(&mut s, "wall_sweep", json!({"walls": [id], "profile": "Band", "type": "Small", "height": 1000}));
    let f = export(&s);
    let [c] = f.of("IFCCOVERING")[..] else { panic!("one covering") };
    assert_eq!(f.args(c)[8], ".MOLDING.");
    let covers = f.relating("IFCRELCOVERSBLDGELEMENTS", 5, c);
    assert_eq!(covers.len(), 1);
    assert_eq!(f.class(reference(&f.args(covers[0])[4])), "IFCWALL");
}

/// A sweep of a profile a new project starts with comes back as a family of its own name: the profile, which the project's
/// fascia types are made of, stays a profile, and the file opens.
#[test]
fn a_sweep_of_a_starter_profile_comes_back_beside_the_profile() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]]}))["ids"][0].clone();
    run(&mut s, "wall_sweep", json!({"walls": [w], "profile": "Fascia Board", "type": "1x6", "height": 2500}));
    let path = std::env::temp_dir().join(format!("bimcraft-starter-sweep-{}.ifc", std::process::id()));
    std::fs::write(&path, ifc::export(&s.model)).unwrap();
    let mut back = Session::new();
    run(&mut back, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    assert!(back.model.families["Fascia Board"].is_profile());
    let made = back
        .model
        .elements
        .values()
        .filter_map(|e| if let crate::model::Element::Component(c) = e { Some(c.family.as_str()) } else { None });
    assert_eq!(made.collect::<Vec<_>>(), ["Fascia Board (2)"]);
    assert_eq!(back.model.check(), Ok(()));
}
