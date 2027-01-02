//! How members stand side by side between two limits, as numbers along one line: what systems of beams ([`super::beams`]) and
//! rows of trusses ([`crate::truss::Truss::stations`]) have in common. Whether one stands at each limit, what happens to one
//! too near it, and what is cut or fitted where each stands are the caller's.

use super::Layout;

/// How near a limit a member is the one at the limit, mm.
pub const AT_LIMIT: f64 = 0.01;

/// How to use the spacing across a bay. Fixed centres start at the chosen reference. A maximum divides the
/// distance between the two limits into equal spaces, including the spaces next to those limits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpacingRule {
    #[default]
    Fixed,
    Maximum,
}

impl SpacingRule {
    /// How far apart members asked to stand `spacing` apart stand across `span`, mm.
    pub fn pitch(self, span: f64, spacing: f64) -> f64 {
        match self {
            Self::Fixed => spacing,
            Self::Maximum => span / whole(span / spacing, f64::ceil).max(1.0),
        }
    }
}

/// `spaces` made whole by `round`, one that is whole but for what a rotation or a conversion of units leaves staying as it is.
fn whole(spaces: f64, round: fn(f64) -> f64) -> f64 {
    if (spaces.round() - spaces).abs() < 1e-9 { spaces.round() } else { round(spaces) }
}

/// How far apart members stand and what that is measured from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    /// Middle to middle, mm, above zero.
    pub each: f64,
    pub rule: SpacingRule,
    /// Where fixed centres are measured from; of equal spaces it changes nothing.
    pub layout: Layout,
}

impl Spacing {
    /// How many spaces it makes of `span`, mm, the part of one left over counted as a part: for a caller's own limit, asked
    /// before [`Spacing::between`].
    pub fn spaces(&self, span: f64) -> f64 {
        span / self.rule.pitch(span, self.each)
    }

    /// Where its members stand strictly between `first` and `last`, in order from `first`. None stands at either limit.
    pub fn between(&self, first: f64, last: f64) -> impl Iterator<Item = f64> + use<> {
        let span = last - first;
        let pitch = self.rule.pitch(span, self.each);
        let fits = span > AT_LIMIT && span.is_finite() && pitch > 0.0;
        let spaces = if fits { whole(span / pitch, f64::floor) } else { 0.0 };
        let rest = span - spaces * pitch;
        let lead = match self.layout {
            Layout::Start => 0.0,
            Layout::End => rest,
            Layout::Centre => rest / 2.0,
        };
        let most = if fits { (spaces as usize).saturating_add(1) } else { 0 };
        (0..most).map(move |k| first + lead + k as f64 * pitch).filter(move |s| *s > first + AT_LIMIT && *s < last - AT_LIMIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(each: f64, rule: SpacingRule, layout: Layout, first: f64, last: f64) -> Vec<f64> {
        Spacing { each, rule, layout }.between(first, last).collect()
    }

    #[test]
    fn fixed_centres_are_measured_from_the_start_the_end_or_the_middle() {
        let fixed = |layout| at(600.0, SpacingRule::Fixed, layout, 100.0, 1600.0);
        assert_eq!(fixed(Layout::Start), [700.0, 1300.0]);
        assert_eq!(fixed(Layout::End), [400.0, 1000.0]);
        assert_eq!(fixed(Layout::Centre), [250.0, 850.0, 1450.0]);
        // A whole number of spaces is the same from all three, and none stands at a limit.
        for layout in [Layout::Start, Layout::End, Layout::Centre] {
            assert_eq!(at(600.0, SpacingRule::Fixed, layout, 0.0, 1800.0), [600.0, 1200.0]);
        }
    }

    #[test]
    fn a_maximum_makes_the_fewest_equal_spaces_no_wider_than_it() {
        let most = |last| at(1500.0, SpacingRule::Maximum, Layout::End, 0.0, last);
        assert_eq!(most(7200.0), [1440.0, 2880.0, 4320.0, 5760.0]);
        assert_eq!(most(3000.0), [1500.0]);
        assert_eq!(most(1400.0), [0.0; 0]);
        // What a conversion of units leaves over makes no space more.
        assert_eq!(at(609.6, SpacingRule::Maximum, Layout::Start, 0.0, 609.6 * 3.0 + 1e-10).len(), 2);
    }

    #[test]
    fn a_span_with_no_room_or_no_end_has_none_and_a_vast_one_is_never_written_out() {
        for (first, last) in [(0.0, 0.0), (5.0, -5.0), (0.0, 0.005), (0.0, f64::INFINITY), (f64::NAN, 10.0)] {
            for rule in [SpacingRule::Fixed, SpacingRule::Maximum] {
                assert_eq!(at(600.0, rule, Layout::Centre, first, last), [0.0; 0], "{first} to {last}");
            }
        }
        for each in [0.0, -600.0, f64::NAN] {
            assert_eq!(at(each, SpacingRule::Fixed, Layout::Start, 0.0, 5000.0), [0.0; 0], "{each} apart");
        }
        let one = Spacing { each: 1.0, rule: SpacingRule::Fixed, layout: Layout::Start };
        assert_eq!(one.between(0.0, 1e300).take(3).collect::<Vec<_>>(), [1.0, 2.0, 3.0]);
        assert_eq!(one.spaces(250.5), 250.5);
    }
}
