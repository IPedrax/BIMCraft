//! What a view asks of each roof every time it is drawn, worked out once and kept until something it is made of changes: the
//! roof itself, the roofs along its chain of joins, their levels, or the types. An edit of anything else (a text note, a
//! wall) keeps it, and so does a pan: the model's copies share what is kept, so the copy an edit makes finds it there.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use crate::geom::P2;
use crate::ids::{Id, Revision};
use crate::model::{Element, Model, Roof, Types};
use crate::shared::Identity;
use crate::walls::Plane;

/// The roof and its level, followed by each host and its level. A revision is never given twice, so an undo finds
/// none of another state's. A roof with no join needs no allocation for its hosts.
type Of = (Revision, Option<Revision>, Vec<(Option<Revision>, Option<Revision>)>);

/// The most roofs kept with a model's copies; past that they are let go, all at once.
const ROOFS: usize = 8192;

/// The roofs kept, by id.
pub(super) type Kept = HashMap<Id, (Of, Identity<Types>, Arc<KeptRoof>)>;

/// A piece of a roof's slab: its ring in plan, the plane of its underside and that of its top.
pub type RoofPrism = (Vec<P2>, Plane, Plane);

/// What is kept of a roof, each part made when it is first asked for.
#[derive(Default)]
pub(super) struct KeptRoof {
    heights: OnceLock<(f64, f64)>,
    prisms: OnceLock<Arc<Vec<RoofPrism>>>,
    slopes: OnceLock<Arc<Vec<crate::fills::slope::Slope>>>,
}

impl super::Derived {
    /// What is kept of roof `id`, `r` of `m`: another's place where it is made of something else now.
    fn roof(&self, m: &Model, id: Id, r: &Roof) -> Arc<KeptRoof> {
        // One of no revision can't be told from another.
        let Some(own) = m.elements.revision(id) else { return Arc::default() };
        let Ok(hosts) = m.roof_hosts(r.join) else { return Arc::default() };
        let revisions = hosts.into_iter().map(|(g, h)| (m.elements.revision(g), m.elements.revision(h.level))).collect();
        let of = (own, m.elements.revision(r.level), revisions);
        let Ok(mut kept) = self.roofs.lock() else { return Arc::default() };
        if let Some((was, types, roof)) = kept.get(&id)
            && *was == of
            && types.is_of(&m.types)
        {
            return Arc::clone(roof);
        }
        if kept.len() >= ROOFS && !kept.contains_key(&id) {
            kept.clear();
        }
        let roof = Arc::<KeptRoof>::default();
        kept.insert(id, (of, m.types.identity(), Arc::clone(&roof)));
        roof
    }
}

impl Model {
    fn kept_roof(&self, id: Id) -> Option<(&Roof, Arc<KeptRoof>)> {
        match self.elements.get(id) {
            Some(Element::Roof(r)) => Some((r, self.derived.roof(self, id, r))),
            _ => None,
        }
    }

    /// The heights of roof `id`'s eave and its ridge, the lowest and the highest of its underside, kept until it changes: infinite,
    /// the lowest over the highest, where its slopes can't be found or it is no roof.
    pub fn roof_heights(&self, id: Id) -> (f64, f64) {
        let none = (f64::INFINITY, f64::NEG_INFINITY);
        let Some((r, kept)) = self.kept_roof(id) else { return none };
        let make = || {
            (self.roof_faces(r).into_iter().flatten())
                .flat_map(|(loops, p)| loops.into_iter().flatten().map(move |q| p.at(q)))
                .fold(none, |(lo, hi), z| (lo.min(z), hi.max(z)))
        };
        let heights = *kept.heights.get_or_init(make);
        // Its twin, which tests hold it to: a roof made of something `Of` doesn't name fails whatever test changes that.
        #[cfg(test)]
        assert_eq!(heights, make(), "roof {id} kept isn't the roof worked out again: what it is made of (`Of`) misses something");
        heights
    }

    /// [`Model::roof_prisms`] of roof `id`, kept until it changes; none of what is no roof.
    pub fn roof_prisms_kept(&self, id: Id) -> Arc<Vec<RoofPrism>> {
        let Some((r, kept)) = self.kept_roof(id) else { return Arc::default() };
        let prisms = kept.prisms.get_or_init(|| Arc::new(self.roof_prisms(r)));
        #[cfg(test)]
        assert_eq!(
            format!("{prisms:?}"),
            crate::model::roofs_uncounted(|| format!("{:?}", self.roof_prisms(r))),
            "roof {id}'s kept slab isn't the one worked out again: `Of` misses something"
        );
        Arc::clone(prisms)
    }

    /// [`crate::fills::slope::slopes`] of roof `id`, kept until it changes; none of what is no roof.
    pub fn roof_slopes_kept(&self, id: Id) -> Arc<Vec<crate::fills::slope::Slope>> {
        let Some((r, kept)) = self.kept_roof(id) else { return Arc::default() };
        let slopes = kept.slopes.get_or_init(|| Arc::new(crate::fills::slope::slopes(self, r)));
        #[cfg(test)]
        assert_eq!(
            format!("{slopes:?}"),
            crate::model::roofs_uncounted(|| format!("{:?}", crate::fills::slope::slopes(self, r))),
            "roof {id}'s kept slopes aren't those found again: `Of` misses something"
        );
        Arc::clone(slopes)
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::Session;
    use crate::model::roof_prisms_made;
    use serde_json::json;

    /// Two pitched roofs, the second joined to the first, and a third on its own.
    fn roofs(s: &mut Session) -> [u64; 3] {
        let mut roof = |ring: serde_json::Value, more: serde_json::Value| {
            let mut p = json!({"boundary": ring, "slope": 30, "level": "Level 2"});
            for (k, v) in more.as_object().unwrap() {
                p[k] = v.clone();
            }
            s.execute("roof", &p).unwrap()["id"].as_u64().unwrap()
        };
        let main = roof(json!([[0, 0], [10000, 0], [10000, 8000], [0, 8000]]), json!({}));
        let wing = roof(json!([[3000, -4000], [7000, -4000], [7000, 3000], [3000, 3000]]), json!({"gables": [0, 2]}));
        let far = roof(json!([[20000, 0], [26000, 0], [26000, 5000], [20000, 5000]]), json!({}));
        s.execute("modify", &json!({"id": wing, "join": main})).unwrap();
        [main, wing, far]
    }

    /// Every kept part against itself worked out again.
    fn hold(s: &Session, ids: &[u64]) {
        let m = &s.model;
        for id in ids {
            let id = *id as crate::model::Id;
            let Some(crate::model::Element::Roof(r)) = m.elements.get(id) else { panic!("no roof {id}") };
            assert_eq!(format!("{:?}", m.roof_prisms_kept(id)), format!("{:?}", m.roof_prisms(r)), "the prisms of {id}");
            assert_eq!(format!("{:?}", m.roof_slopes_kept(id)), format!("{:?}", crate::fills::slope::slopes(m, r)), "the slopes of {id}");
            let zs = || m.roof_faces(r).unwrap().into_iter().flat_map(|(loops, p)| loops.into_iter().flatten().map(move |q| p.at(q)));
            assert_eq!(m.roof_heights(id), (zs().fold(f64::INFINITY, f64::min), zs().fold(f64::NEG_INFINITY, f64::max)));
        }
    }

    #[test]
    fn what_is_kept_of_a_roof_goes_when_anything_it_is_made_of_changes() {
        let mut s = Session::new();
        let ids = roofs(&mut s);
        let [main, wing, far] = ids;
        hold(&s, &ids);
        let level = 100001u64;
        let thick = |t: f64| json!({"category": "roof", "name": "Thick", "layers": [{"function": "structure", "thickness": t}]});
        for (command, p, of) in [
            ("modify", json!({"id": far, "slope": 45}), far),
            // The wing ends on the roof it joins, and moves with that one's top.
            ("modify", json!({"id": main, "slope": 20}), wing),
            ("modify", json!({"id": level, "elevation": 3300}), wing),
            ("type", thick(400.0), 0),
            ("modify", json!({"ids": [main, wing], "type": "Thick"}), wing),
            ("type", thick(150.0), wing),
            ("move", json!({"ids": [far], "by": [500, 0]}), far),
        ] {
            let shape = |s: &Session| format!("{:?}", s.model.roof_prisms_kept(of as crate::model::Id));
            let before = shape(&s);
            s.execute(command, &p).unwrap_or_else(|e| panic!("{command} {p}: {e}"));
            hold(&s, &ids);
            assert!(of == 0 || shape(&s) != before, "{command} {p} changed nothing");
        }
        for _ in 0..7 {
            s.execute("undo", &json!({})).unwrap();
            hold(&s, &ids);
        }
    }

    #[test]
    fn a_roof_is_trimmed_to_the_remaining_part_of_its_host_as_that_hosts_host_moves() {
        let mut s = Session::new();
        let mut roof = |x, z, level, host: Option<u64>| {
            let p = json!({"boundary":[[x,0],[x+3000,0],[x+3000,2000],[x,2000]],"level":level,"offset":z,"slope":0,"join":host});
            s.execute("roof", &p).unwrap()["id"].as_u64().unwrap()
        };
        let main = roof(2000, 0, 100001, None);
        let wing = roof(1000, 1500, 100000, Some(main));
        let canopy = roof(0, 0, 100000, Some(wing));
        let area = |s: &Session| s.model.roof_prisms_kept(canopy).iter().map(|(p, ..)| crate::geom::area(p).abs()).sum::<f64>();
        assert_eq!(area(&s), 4e6);
        for (id, change) in [(main, json!({"offset":-2000})), (100001, json!({"elevation":1000}))] {
            let mut p = change;
            p["id"] = json!(id);
            s.execute("modify", &p).unwrap();
            hold(&s, &[main, wing, canopy]);
            assert_eq!(area(&s), 2e6);
            s.execute("undo", &json!({})).unwrap();
            assert_eq!(area(&s), 4e6);
        }
    }

    #[test]
    fn how_a_slope_s_pattern_lies_goes_with_the_roof_that_says_it() {
        let mut s = Session::new();
        let ids = roofs(&mut s);
        hold(&s, &ids);
        let lie = |s: &Session| format!("{:?}", s.model.roof_slopes_kept(ids[0] as crate::model::Id));
        let mut was = vec![lie(&s)];
        for (command, p) in [
            ("move_pattern", json!({"id": ids[0], "edge": 0, "by": [130, 40]})),
            ("rotate_pattern", json!({"id": ids[0], "edge": 0, "about": [8000, 1000], "angle": 30})),
            ("modify", json!({"id": ids[0], "surface_patterns": [{"edge": 1, "start": [50, 20], "angle": 10}]})),
        ] {
            s.execute(command, &p).unwrap_or_else(|e| panic!("{command} {p}: {e}"));
            hold(&s, &ids);
            assert_ne!(was.last(), Some(&lie(&s)), "{command} {p} changed nothing");
            was.push(lie(&s));
        }
        while was.pop().is_some() && !was.is_empty() {
            s.execute("undo", &json!({})).unwrap();
            hold(&s, &ids);
            assert_eq!(was.last(), Some(&lie(&s)), "undone");
        }
    }

    #[test]
    fn a_plan_drawn_after_an_edit_of_something_else_works_no_roof_out_again() {
        let mut s = Session::new();
        let [_, _, far] = roofs(&mut s);
        let view = crate::render::View { cx: 12000.0, cy: 1000.0, scale: 0.02, width: 900, height: 700, angle: 0.0 };
        let draw = |s: &Session| crate::render::draw(&s.model, 100001, view);
        draw(&s);
        let made = roof_prisms_made();
        draw(&s);
        assert_eq!(roof_prisms_made(), made, "drawn again as it was");
        s.execute("text", &json!({"view": "Level 2", "at": [1000, -6000], "text": "A note"})).unwrap();
        let made = roof_prisms_made();
        draw(&s);
        assert_eq!(roof_prisms_made(), made, "drawn after a note");
        s.execute("modify", &json!({"id": far, "slope": 40})).unwrap();
        let made = roof_prisms_made();
        draw(&s);
        assert_eq!(roof_prisms_made(), made + 1, "the roof that changed, alone");
    }
}
