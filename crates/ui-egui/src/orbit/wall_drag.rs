//! Screen-space detents for the 3D wall-end grip.

use bimcraft_core::geom::P2;
use bimcraft_core::handles::wall_drag::{Options, Reference, Stretch};
use bimcraft_core::model::Id;

#[derive(Clone, Copy, Debug)]
pub(super) enum Lock {
    Reference(Reference),
    Length { mm: f64, major: bool },
}

impl Lock {
    pub(super) fn update(
        held: &mut Option<Self>,
        stretch: &Stretch<'_>,
        raw: P2,
        options: Options,
        reach: f32,
        visible: impl Fn(Id) -> bool,
        distance: impl Fn(P2) -> f32,
    ) -> Option<P2> {
        let nearby = stretch.references(raw, options.clearance, visible);
        if let Some(Self::Reference(r)) = *held
            && distance(r.at) <= reach + 4.0
            && nearby.contains(&r)
        {
            return Some(r.at);
        }
        let nearest = nearby
            .into_iter()
            .filter_map(|r| {
                let gap = distance(r.at);
                (gap <= reach).then_some((r, gap))
            })
            .min_by(|(a, a_gap), (b, b_gap)| {
                a_gap.total_cmp(b_gap).then_with(|| a.guide[0].dist(a.guide[1]).total_cmp(&b.guide[0].dist(b.guide[1])))
            });
        if let Some((r, _)) = nearest {
            *held = Some(Self::Reference(r));
            return Some(r.at);
        }
        let length = stretch.length(raw);
        let check = |mm: f64, major: bool, staying: bool| {
            let at = stretch.at_length(raw, mm)?;
            // A model-space cap keeps adjacent detents distinct when zoomed out.
            let (screen, model) = match (major, staying) {
                (true, true) => (22.0, 90.0),
                (true, false) => (14.0, 55.0),
                (false, true) => (12.0, 32.0),
                (false, false) => (7.0, 20.0),
            };
            ((length - mm).abs() <= model && distance(at) <= screen).then_some(at)
        };
        if let Some(Self::Length { mm, major }) = *held
            && let Some(at) = check(mm, major, true)
        {
            return Some(at);
        }
        for (spacing, major) in [(1000.0, true), (100.0, false)] {
            let mm = (length / spacing).round() * spacing;
            if let Some(at) = check(mm, major, false) {
                *held = Some(Self::Length { mm, major });
                return Some(at);
            }
        }
        *held = None;
        stretch.free(raw, options.step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::engine::Session;
    use bimcraft_core::handles::Handle;

    #[test]
    fn wall_end_length_detents_have_distinct_capture_and_release_bands() {
        let mut s = Session::new();
        s.script(r#"wall {"points": [[0, 0], [2200, 0]]}"#).unwrap();
        let id = s.model.lookup().walls().next().unwrap();
        let stretch = Stretch::of(&s.model, id, Handle::End).unwrap();
        let mut held = None;
        let mut land = |raw: f64| {
            Lock::update(&mut held, &stretch, P2(raw, 0.0), Options::default(), 8.0, |_| true, |at| ((raw - at.0).abs() * 0.2) as f32)
                .unwrap()
                .0
        };

        for (raw, expected) in [
            (2876.0, 2880.0), // Free motion rounds to the step.
            (2885.0, 2900.0), // A hundred captures.
            (2928.0, 2900.0), // A little overshoot keeps it.
            (2938.0, 2940.0), // Beyond the release band, free motion returns.
            (2952.0, 3000.0), // A thousand captures from farther away.
            (3076.0, 3000.0), // A thousand holds through a bigger overshoot.
            (3094.0, 3100.0), // A thousand releases to the next detent.
        ] {
            let actual = land(raw);
            assert!((actual - expected).abs() < 1e-6, "at {raw} mm expected {expected} mm, landed on {actual} mm");
        }
    }
}
