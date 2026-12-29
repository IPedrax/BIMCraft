//! A railing type tried on a stair with a landing, before the type is in the project: what Edit Railing draws its side view
//! from. The stair is a plain one of two flights with a landing between them, straight on, added to a copy of the project
//! (never the project itself), so the type's profiles, families and materials are all there and the railing is built by
//! [`parts`], as one drawn on a real stair is.

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Model, Railing, RailingType, Side, Stair};
use serde_json::json;

use super::Part;

/// The name the tried type has in the copy: none of a project's, which a name never starts with a control character.
const NAME: &str = "\u{1}tried";
/// The stair: risers in each flight, how high and deep its steps are, how long its landing is and how wide it is, mm.
const RISERS: u32 = 4;
const RISER: f64 = 175.0;
const TREAD: f64 = 280.0;
const LANDING: f64 = 1000.0;
const WIDTH: f64 = 1000.0;

/// A copy of a project with the stair in it, and a railing up its left side.
pub struct Sample {
    model: Model,
    railing: Railing,
    /// The stair's top in side view: how far along it, how high above its foot.
    pub steps: Vec<(f64, f64)>,
    /// Where its first riser is, the way it climbs, and how high its foot is.
    origin: P2,
    along: P2,
    base: f64,
}

impl Sample {
    /// The stair in a copy of `project`; none for a project with no level to stand it on.
    pub fn new(project: &Model) -> Option<Sample> {
        // The stair as the command makes it, in a project of its own: no rule of this project's is asked about it.
        let mut own = Session::new();
        let made = own
            .execute(
                "stair",
                &json!({"start": [0, 0], "angle": 0, "height": f64::from(2 * RISERS) * RISER, "width": WIDTH, "riser": RISER, "tread": TREAD,
                    "landings": [{"at": RISERS, "turn": 0, "length": LANDING}], "railings": false}),
            )
            .ok()?;
        let id = made.get("id").and_then(serde_json::Value::as_u64)?;
        let Some(Element::Stair(st)) = own.model.elements.get(id) else { return None };
        let (level, _) = project.levels().into_iter().next()?;
        let mut model = project.clone();
        let level = model.guid(level);
        let stair = model.insert(Element::Stair(Stair { level, top_level: None, type_name: String::new(), ..st.clone() }));
        let host = model.guid(stair);
        let l = crate::stairs::layout(&model, model.elements.get(stair)?)?;
        let first = l.runs.first()?;
        let (origin, along, base) = (first.start, first.u, first.z.0);
        let mut steps = vec![(0.0, 0.0)];
        for run in &l.runs {
            let (at, rise) = ((run.start - origin).dot(along), (run.z.1 - run.z.0) / f64::from(run.risers.max(1)));
            for i in 0..run.risers {
                let s = at + run.going() * f64::from(i);
                steps.extend([(s, run.z.0 - base + rise * f64::from(i)), (s, run.z.0 - base + rise * f64::from(i + 1))]);
            }
        }
        let railing = Railing {
            params: Default::default(),
            type_name: NAME.into(),
            level,
            path: Vec::new(),
            base_offset: 0.0,
            host: Some(host),
            side: Some(Side::Left),
            hosts: Vec::new(),
            flip: false,
            over_stringer: false,
            newel_seat: Default::default(),
            landing_drop: 0.0,
            junctions: Vec::new(),
            middle: None,
            storey: None,
            close_top: false,
            parts: Vec::new(),
        };
        Some(Sample { model, railing, steps, origin, along, base })
    }

    /// The parts of a railing of type `t` up the stair's side, as the project's own would be built.
    pub fn parts(&mut self, t: &RailingType) -> Vec<Part> {
        self.model.types.railing.insert(NAME.into(), t.clone());
        // A handrail stands off its guard into the stair, as the Railing tool flips one on that side.
        super::parts(&self.model, &self.railing)
    }

    /// A point of the model in the side view: how far along the stair, how far to the railing's left of it, how high above its
    /// foot.
    pub fn seen(&self, q: [f64; 3]) -> [f64; 3] {
        let d = P2(q[0], q[1]) - self.origin;
        [d.dot(self.along), d.dot(self.along.perp()), q[2] - self.base]
    }

    /// How long the stair is, landing and all, and how high it climbs.
    pub fn size(&self) -> (f64, f64) {
        self.steps.last().copied().unwrap_or((0.0, 0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::railings::{Piece, Which};

    #[test]
    fn a_type_is_tried_on_a_stair_with_a_landing_without_touching_the_project() {
        let s = Session::new();
        let before = (*s.model).clone();
        let mut sample = Sample::new(&s.model).unwrap();
        let (long, high) = sample.size();
        assert!((high - 1400.0).abs() < 1e-6 && long > 2000.0, "{long} {high}");
        let t = s.model.types.railing["Railing - 1000mm"].clone();
        let parts = sample.parts(&t);
        // Its rail climbs with the stair, level over the landing; its balusters stand on steps of different heights.
        let rail_top = parts
            .iter()
            .filter(|p| matches!(p.which, Which::Rail(_)))
            .filter_map(|p| match &p.piece {
                Piece::Sweep { path, .. } => path.iter().map(|q| sample.seen(*q)[2]).reduce(f64::max),
                Piece::Tube(g) => Some(sample.seen(g.a)[2].max(sample.seen(g.b)[2])),
                _ => None,
            })
            .fold(0.0, f64::max);
        assert!(rail_top > 1400.0 + 800.0, "the rail ends a railing's height over the top step: {rail_top}");
        assert!(parts.iter().filter(|p| matches!(p.which, Which::Post(_))).count() > 10);
        assert_eq!(*s.model, before, "the project is as it was");
        // A second type on the same stair: nothing of the first is left.
        let lower = RailingType { height: 600.0, ..t };
        let again = sample.parts(&lower);
        assert!(again.len() == parts.len());
    }
}
