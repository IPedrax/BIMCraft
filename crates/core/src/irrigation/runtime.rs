//! How long each zone waters: the depth its plants need in a week over the depth an hour of it gives
//! (`irrigation_schedule`, and the zone schedule), worked out and never stored.
//!
//! **What a zone wets** is the ground its sprinklers throw over, once where throws overlap, and the planting areas its drip lines
//! run through, read on a grid. **What it needs** is, for each plant standing there, its own millimetres a week, or its water
//! need's share of the reference evapotranspiration, weighed by the ground it takes; with no such plant, a lawn's.
//! **Cycles**: ground takes in water no faster than its soil lets it, so a zone that gives more waters part of each hour.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::head::Sector;
use super::zones::Zone;
use crate::geom::{self, P2};
use crate::model::{Element, Id, Model};

/// The irrigation code's water needs (`plumbing.irrigation_water`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaterNeeds {
    /// The reference evapotranspiration a week, mm: the climate's, the project's own to set.
    pub eto_mm_week: f64,
    /// A lawn's share of it.
    pub lawn: f64,
    /// A plant's share of it, by its water need ([`crate::plants::WATER`]).
    pub plants: BTreeMap<String, f64>,
    /// How fast each soil takes water in, mm an hour.
    pub soils: BTreeMap<String, f64>,
}

impl crate::codes::Section for WaterNeeds {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Plumbing;
    const KEY: &'static str = "irrigation_water";
    fn check(&self) -> Result<(), String> {
        let within = |x: f64, lo: f64, hi: f64| x.is_finite() && (lo..=hi).contains(&x);
        if !within(self.eto_mm_week, 0.0, 200.0) {
            return Err("irrigation water: `eto_mm_week` is 0 to 200 mm".into());
        }
        if !within(self.lawn, 0.0, 2.0) || self.plants.values().any(|x| !within(*x, 0.0, 2.0)) {
            return Err("irrigation water: `lawn` and each of `plants` are 0 to 2, a share of the evapotranspiration".into());
        }
        if let Some(k) = self.plants.keys().find(|k| !crate::plants::WATER.contains(&k.as_str())) {
            return Err(format!("irrigation water: `{k}` is no water need; there are {}", crate::plants::WATER.join(", ")));
        }
        if self.soils.len() > 100 || self.soils.values().any(|x| !within(*x, 0.1, 1000.0)) {
            return Err("irrigation water: a soil takes in 0.1 to 1000 mm an hour, and there are up to 100".into());
        }
        Ok(())
    }
}

/// What run times are asked for with; none, the code's.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    /// The depth every zone needs a week, mm, whatever grows there.
    pub weekly_mm: Option<f64>,
    pub eto_mm_week: Option<f64>,
    /// The soil's intake, mm an hour.
    pub intake: Option<f64>,
    pub days: u32,
}

/// The run time of a zone. What can't be worked out is none, and `why` says why.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Runtime {
    pub valve: Id,
    pub area_m2: Option<f64>,
    pub precip_mm_h: Option<f64>,
    pub need_mm_week: f64,
    /// `given`, `plants` or `lawn`.
    pub by: &'static str,
    pub plants: usize,
    pub minutes_week: Option<f64>,
    pub litres_week: Option<f64>,
    /// How often a day's watering is broken, and how long each part lasts, minutes, where the soil is known.
    pub cycles: Option<(u32, f64)>,
    pub why: Option<&'static str>,
}

/// The most points a zone's ground is read at, and the finest they are set, mm.
const POINTS: f64 = 40_000.0;
const FINEST: f64 = 50.0;
/// The most cycles a day's watering is broken into.
const CYCLES: f64 = 1000.0;

/// What wets ground: a throw, or a planting area with a drip line in it.
enum Wet {
    Throw(Sector),
    Bed(Vec<P2>),
}

impl Wet {
    fn covers(&self, p: P2) -> bool {
        match self {
            Wet::Throw(s) => s.covers(p),
            Wet::Bed(ring) => geom::contains(ring, p),
        }
    }

    fn bounds(&self) -> (P2, P2) {
        let round = |pts: &[P2]| {
            pts.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), p| {
                (P2(a.0.min(p.0), a.1.min(p.1)), P2(b.0.max(p.0), b.1.max(p.1)))
            })
        };
        match self {
            Wet::Throw(s) => (P2(s.at.0 - s.radius, s.at.1 - s.radius), P2(s.at.0 + s.radius, s.at.1 + s.radius)),
            Wet::Bed(ring) => round(ring),
        }
    }
}

/// The ground `wets` wet together, m².
fn area(wets: &[Wet]) -> f64 {
    let bounds = wets.iter().map(Wet::bounds);
    let Some((lo, hi)) = bounds.reduce(|(a, b), (c, d)| (P2(a.0.min(c.0), a.1.min(c.1)), P2(b.0.max(d.0), b.1.max(d.1)))) else {
        return 0.0;
    };
    let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    let step = (w * h / POINTS).sqrt().max(FINEST).max(w.max(h) / POINTS);
    let (nx, ny) = ((w / step).ceil().max(1.0) as usize, (h / step).ceil().max(1.0) as usize);
    // A cell's own size, so that whole cells fill the bounds.
    let (dx, dy) = (w / nx as f64, h / ny as f64);
    let mut wet = 0usize;
    for j in 0..ny {
        for i in 0..nx {
            let p = P2(lo.0 + (i as f64 + 0.5) * dx, lo.1 + (j as f64 + 0.5) * dy);
            wet += usize::from(wets.iter().any(|x| x.covers(p)));
        }
    }
    wet as f64 * dx * dy / 1e6
}

/// A plant, or the share of a planting area of one type: where it stands, the ground it takes, m², and what it needs a week, mm.
struct Planted {
    at: Vec<P2>,
    ring: Option<Vec<P2>>,
    m2: f64,
    mm: f64,
    count: usize,
}

/// What is planted, with what each needs at `eto` mm a week. One whose plant says nothing of water is left out.
fn planted(m: &Model, needs: &WaterNeeds, eto: f64) -> Vec<Planted> {
    let need = |plant: &Value| {
        let own = plant.get("water_mm_week").and_then(Value::as_f64);
        own.or_else(|| Some(needs.plants.get(plant.get("water_need")?.as_str()?)? * eto)).filter(|x| x.is_finite())
    };
    let mut out = Vec::new();
    for (id, e, row) in crate::plants::schedule::rows(m) {
        let mm = match e {
            Element::Component(_) => row.get("plant").and_then(need),
            Element::PlantingArea(_) => {
                let family = row.get("family").and_then(Value::as_str).and_then(|f| m.families.get(f));
                let told = family.zip(row.get("type").and_then(Value::as_str)).and_then(|(f, t)| crate::plants::params::told(m, f, t));
                told.as_ref().and_then(need)
            }
            _ => None,
        };
        let Some(mm) = mm else { continue };
        let number = |k: &str| row.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        match m.elements.get(id) {
            Some(Element::Component(c)) => {
                let spread = Some(number("shown_spread")).filter(|x| *x > 0.0).unwrap_or_else(|| number("mature_spread"));
                let m2 = std::f64::consts::PI * (spread / 2000.0).powi(2);
                out.push(Planted { at: vec![c.at], ring: None, m2, mm, count: 1 });
            }
            Some(Element::PlantingArea(a)) => {
                let count = number(crate::plants::schedule::ROW_COUNT) as usize;
                out.push(Planted { at: a.boundary.clone(), ring: Some(a.boundary.clone()), m2: number("area_m2"), mm, count });
            }
            _ => {}
        }
    }
    out
}

/// Whether what is planted there stands in what `wets` wet: a plant's own place, an area by its corners or a throw's middle in it.
fn watered(p: &Planted, wets: &[Wet]) -> bool {
    let inside = |w: &Wet| match (w, &p.ring) {
        (Wet::Throw(s), Some(ring)) => geom::contains(ring, s.at),
        (Wet::Bed(bed), Some(ring)) => bed == ring,
        _ => false,
    };
    wets.iter().any(|w| inside(w) || p.at.iter().any(|q| w.covers(*q)))
}

/// Each of `zones` with its run time.
pub fn runtimes(m: &Model, zones: &[Zone], asked: &Asked) -> Vec<Runtime> {
    let needs = m.rules::<WaterNeeds>();
    let eto = asked.eto_mm_week.unwrap_or(needs.eto_mm_week);
    let plants = if asked.weekly_mm.is_some() || zones.is_empty() { Vec::new() } else { planted(m, &needs, eto) };
    let beds: Vec<&Vec<P2>> =
        m.elements.values().filter_map(|e| if let Element::PlantingArea(a) = e { Some(&a.boundary) } else { None }).collect();
    zones.iter().map(|z| runtime(m, z, &needs, eto, &plants, &beds, asked)).collect()
}

fn runtime(m: &Model, z: &Zone, needs: &WaterNeeds, eto: f64, plants: &[Planted], beds: &[&Vec<P2>], asked: &Asked) -> Runtime {
    let throw = |id: &Id| match m.elements.get(*id) {
        Some(Element::Component(c)) => Sector::of(m, c).map(Wet::Throw),
        _ => None,
    };
    let mut wets: Vec<Wet> = z.heads.iter().filter_map(throw).collect();
    // A drip line waters the bed it runs through: one with the middle of any of its thirds in it.
    let mut loose = false;
    for id in &z.drip {
        let Some(r) = m.elements.get(*id).and_then(Element::run) else { continue };
        let at = |t: f64| r.start + (r.end - r.start) * t;
        let mut found = false;
        for bed in beds.iter().filter(|b| [1.0, 3.0, 5.0].iter().any(|k| geom::contains(b, at(k / 6.0)))) {
            found = true;
            if !wets.iter().any(|w| matches!(w, Wet::Bed(b) if b == *bed)) {
                wets.push(Wet::Bed((*bed).clone()));
            }
        }
        loose |= !found;
    }
    let here: Vec<&Planted> = plants.iter().filter(|p| watered(p, &wets)).collect();
    let ground: f64 = here.iter().map(|p| p.m2).sum();
    let (need, by) = match asked.weekly_mm {
        Some(mm) => (mm, "given"),
        None if ground > 0.0 => (here.iter().map(|p| p.mm * p.m2).sum::<f64>() / ground, "plants"),
        None => (needs.lawn * eto, "lawn"),
    };
    let mut out = Runtime { valve: z.valve, need_mm_week: need, by, plants: here.iter().map(|p| p.count).sum(), ..Runtime::default() };
    if loose {
        out.why = Some("a drip line of it runs through no planting area, so the ground it wets isn't known");
        return out;
    }
    let m2 = area(&wets);
    if m2 <= 0.0 || z.flow_l_min <= 0.0 {
        out.why = Some("nothing after its valve gives water");
        return out;
    }
    // A litre on a square metre is a millimetre.
    let precip = z.flow_l_min * 60.0 / m2;
    let minutes = need / precip * 60.0;
    (out.area_m2, out.precip_mm_h) = (Some(m2), Some(precip));
    (out.minutes_week, out.litres_week) = (Some(minutes), Some(minutes * z.flow_l_min));
    out.cycles = asked.intake.filter(|x| *x > 0.0).map(|intake| {
        let day = minutes / f64::from(asked.days.max(1));
        // In each hour, as long as gives what the soil takes in in it.
        let most = (60.0 * intake / precip).min(60.0);
        let n = if intake >= precip { 1.0 } else { (day / most - 1e-9).ceil().clamp(1.0, CYCLES) };
        (n as u32, day / n)
    });
    out
}

impl Runtime {
    pub fn json(&self, name: &str, days: u32) -> Value {
        let tenth = |x: Option<f64>| x.map(|x| (x * 10.0).round() / 10.0);
        let mut out = json!({
            "zone": name, "valve": self.valve, "area_m2": tenth(self.area_m2), "precip_mm_h": tenth(self.precip_mm_h),
            "need_mm_week": tenth(Some(self.need_mm_week)), "need_by": self.by, "plants": self.plants,
            "minutes_week": tenth(self.minutes_week), "litres_week": self.litres_week.map(f64::round),
            "minutes_day": tenth(self.minutes_week.map(|x| x / f64::from(days.max(1))))
        });
        if let Some((n, each)) = self.cycles {
            out["cycles"] = json!({"a_day": n, "minutes_each": tenth(Some(each))});
        }
        if let Some(why) = self.why {
            out["why"] = json!(why);
        }
        out
    }
}

/// The rows of a zone schedule, one for each zone valve: what `irrigation_check` and `irrigation_schedule` say of its zone.
pub fn rows(m: &Model) -> Vec<(Id, &Element, Value)> {
    let Ok(w) = m.irrigation() else { return Vec::new() };
    let times = runtimes(m, &w.zones, &Asked { days: 1, ..Asked::default() });
    let mut out = Vec::new();
    for (z, t) in w.zones.iter().zip(times) {
        let Some(e) = m.elements.get(z.valve) else { continue };
        let level = if let Element::Component(c) = e { Some(c.level) } else { None };
        let mut row = t.json(&z.name, 1);
        if let Some(o) = row.as_object_mut() {
            o.extend([
                ("id".to_string(), json!(z.valve)),
                ("level".to_string(), json!(level)),
                ("box".to_string(), json!(z.valve_box)),
                ("master".to_string(), json!(z.master)),
                ("source".to_string(), json!(z.source)),
                ("sprinklers".to_string(), json!(z.heads.len())),
                ("drip_mm".to_string(), json!((z.drip_m * 1000.0).round())),
                ("flow_l_min".to_string(), json!((z.flow_l_min * 100.0).round() / 100.0)),
            ]);
        }
        out.push((z.valve, e, row));
    }
    out
}
