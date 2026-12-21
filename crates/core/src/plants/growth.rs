//! How big a plant stands at an age ([planting](../../../../docs/areas/planting.md#growth)): its mature height and
//! spread times the share of them it has reached, `size(age) = mature · s(age / years to maturity)`.
//!
//! `s` is a logistic curve, the usual model of a plant's growth: slow while it roots, fastest in its middle years,
//! slowing as it nears its full size. It is cut to the years from planting to maturity and stretched to run from a
//! sapling's share to 1. Its three numbers are modelling choices, the drawing's and no standard's: how steep the curve
//! is for a slow, a moderate and a fast grower ([`STEEPNESS`]). A fast grower's years to maturity are fewer, which its
//! database entry says; the steepness only says how the growth is spread over those years: a slow grower's nearly
//! evenly, a fast one's in a spurt in the middle. A plant is never drawn smaller than [`SAPLING`] of its mature size, so
//! one just planted is still there to see and to pick.

/// How steep the curve is for a slow, a moderate and a fast grower: the logistic's rate over the years to maturity.
pub const STEEPNESS: [(&str, f64); 3] = [("slow", 4.0), ("moderate", 6.0), ("fast", 9.0)];
/// The share of its mature size a plant has when planted, at age 0.
pub const SAPLING: f64 = 0.08;
/// The oldest a plant is taken to be, years.
pub const MAX_AGE: f64 = 5_000.0;

/// How much taller a plant grows in a year by its growth rate, as `data/plants/growth.json` says, with its source: what
/// the years a plant takes to mature are estimated from where its entry does not say them.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rates {
    pub about: String,
    pub source: String,
    pub height_per_year_mm: std::collections::BTreeMap<String, f64>,
    pub least_years: f64,
}

/// The rates shipped; none if the file they were built from is not one.
pub fn rates() -> Option<&'static Rates> {
    static RATES: std::sync::OnceLock<Option<Rates>> = std::sync::OnceLock::new();
    RATES
        .get_or_init(|| {
            let r: Rates = serde_json::from_str(include_str!("../../data/plants/growth.json")).ok()?;
            let sound =
                r.least_years.is_finite() && r.least_years > 0.0 && r.height_per_year_mm.values().all(|x| x.is_finite() && *x > 0.0);
            sound.then_some(r)
        })
        .as_ref()
}

/// The years a plant `mature_height` mm tall takes to mature, estimated from its growth `rate` (none, or one the rates do
/// not name: moderate): its height over what it grows in a year. None with no rates to estimate from.
pub fn years(mature_height: f64, rate: Option<&str>) -> Option<f64> {
    if !(mature_height.is_finite() && mature_height > 0.0) {
        return None;
    }
    let r = rates()?;
    let a_year = rate.and_then(|n| r.height_per_year_mm.get(n)).or_else(|| r.height_per_year_mm.get("moderate"))?;
    Some((mature_height / a_year).max(r.least_years)).filter(|y| y.is_finite() && *y <= MAX_AGE)
}

/// What a plant's shown size was worked out from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Neither an age nor a planted height: its mature size.
    Mature,
    /// Its age, on the growth curve.
    Age,
    /// Its Planted Height, its spread in the proportion its mature size has.
    PlantedHeight,
    /// An age, but its plant does not say how many years it takes to mature: its mature size.
    NoYears,
}

impl By {
    pub fn word(self) -> &'static str {
        match self {
            By::Mature => "mature",
            By::Age => "age",
            By::PlantedHeight => "planted_height",
            By::NoYears => "mature_no_years",
        }
    }
}

/// A plant's shown size, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grown {
    pub height: f64,
    pub spread: f64,
    pub by: By,
}

/// The share of its mature size a plant has at `age` years of the `years` it takes to mature, growing at `rate`
/// (`slow`, `moderate` or `fast`; anything else, moderate): from [`SAPLING`] at 0 to 1 at maturity and after.
pub fn share(age: f64, years: f64, rate: Option<&str>) -> f64 {
    if !(age.is_finite() && years.is_finite()) || years <= 0.0 || age >= years {
        return 1.0;
    }
    let k = STEEPNESS.iter().find(|(name, _)| Some(*name) == rate).map_or(STEEPNESS[1].1, |(_, k)| *k);
    let logistic = |x: f64| 1.0 / (1.0 + (-k * (x - 0.5)).exp());
    let (from, to) = (logistic(0.0), logistic(1.0));
    let grown = (logistic((age / years).max(0.0)) - from) / (to - from);
    (SAPLING + (1.0 - SAPLING) * grown).clamp(SAPLING, 1.0)
}

/// How big a plant of `mature` height and spread (mm) is shown: at `planted_height` when one is given (its spread in
/// proportion, neither over its mature size), else at `age` years on the curve where its plant says the `years` it
/// takes to mature, else mature.
pub fn grown(mature: (f64, f64), years: Option<f64>, rate: Option<&str>, age: Option<f64>, planted_height: Option<f64>) -> Grown {
    let (height, spread) = mature;
    if let Some(h) = planted_height.filter(|h| h.is_finite() && *h > 0.0) {
        let part = if height > 0.0 { (h / height).min(1.0) } else { 1.0 };
        return Grown { height: h, spread: spread * part, by: By::PlantedHeight };
    }
    match (age.filter(|a| a.is_finite() && *a >= 0.0), years.filter(|y| y.is_finite() && *y > 0.0)) {
        (Some(age), Some(years)) => {
            let part = share(age.min(MAX_AGE), years, rate);
            Grown { height: height * part, spread: spread * part, by: By::Age }
        }
        (Some(_), None) => Grown { height, spread, by: By::NoYears },
        (None, _) => Grown { height, spread, by: By::Mature },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_grows_with_age_and_reaches_mature_size() {
        // From a sapling's share at planting to all of it at maturity, never shrinking on the way.
        for rate in [Some("slow"), Some("moderate"), Some("fast"), None, Some("unknown")] {
            assert!((share(0.0, 20.0, rate) - SAPLING).abs() < 1e-12);
            assert_eq!(share(20.0, 20.0, rate), 1.0);
            assert_eq!(share(300.0, 20.0, rate), 1.0);
            let steps: Vec<f64> = (0..=40).map(|i| share(f64::from(i) * 0.5, 20.0, rate)).collect();
            assert!(steps.windows(2).all(|w| w[1] >= w[0]), "{rate:?}: {steps:?}");
        }
        // Half way through its years a plant is half way from a sapling to its full size, whatever its rate.
        for rate in ["slow", "moderate", "fast"] {
            assert!((share(10.0, 20.0, Some(rate)) - (SAPLING + (1.0 - SAPLING) * 0.5)).abs() < 1e-9);
        }
        // A fast grower's growth comes in a spurt in the middle: less of it early, more of it late, than a slow one's.
        assert!(share(4.0, 20.0, Some("fast")) < share(4.0, 20.0, Some("slow")));
        assert!(share(16.0, 20.0, Some("fast")) > share(16.0, 20.0, Some("slow")));
        // No years, a negative or a broken age: its full size.
        assert_eq!(share(5.0, 0.0, None), 1.0);
        assert_eq!(share(f64::NAN, 20.0, None), 1.0);
        assert!((share(-3.0, 20.0, None) - SAPLING).abs() < 1e-12);
    }

    #[test]
    fn years_to_mature_are_estimated_from_the_growth_rate_where_no_entry_says_them() {
        let r = rates().expect("data/plants/growth.json");
        assert!(r.source.contains("Arbor Day") && !r.about.is_empty());
        // Each class's value is inside the class its source gives, mm a year.
        let of = |n: &str| r.height_per_year_mm[n];
        assert!(of("slow") <= 305.0 && (330.0..=610.0).contains(&of("moderate")) && of("fast") >= 635.0);
        // A faster grower matures sooner; no rate, or one not known, is moderate; a small plant takes a year at least.
        let (slow, moderate, fast) =
            (years(9_000.0, Some("slow")).unwrap(), years(9_000.0, Some("moderate")).unwrap(), years(9_000.0, Some("fast")).unwrap());
        assert!(slow > moderate && moderate > fast && (moderate - 20.0).abs() < 1e-9, "{slow} {moderate} {fast}");
        assert_eq!(years(9_000.0, None), Some(moderate));
        assert_eq!(years(9_000.0, Some("rapid")), Some(moderate));
        assert_eq!(years(100.0, Some("fast")), Some(r.least_years));
        assert_eq!(years(f64::NAN, None), None);
    }

    #[test]
    fn a_planted_height_wins_over_an_age_and_keeps_the_plants_proportion() {
        let mature = (12_000.0, 8_000.0);
        // Neither: mature.
        assert_eq!(grown(mature, Some(30.0), Some("moderate"), None, None), Grown { height: 12_000.0, spread: 8_000.0, by: By::Mature });
        // An age: both by the same share.
        let g = grown(mature, Some(30.0), Some("moderate"), Some(15.0), None);
        assert_eq!(g.by, By::Age);
        assert!((g.height / 12_000.0 - g.spread / 8_000.0).abs() < 1e-12 && g.height < 12_000.0 && g.height > 1_000.0, "{g:?}");
        // A planted height: that height, the spread in proportion, whatever the age says.
        let g = grown(mature, Some(30.0), Some("moderate"), Some(15.0), Some(3_000.0));
        assert_eq!(g, Grown { height: 3_000.0, spread: 2_000.0, by: By::PlantedHeight });
        // One over its mature height is no wider than mature.
        assert_eq!(grown(mature, None, None, None, Some(24_000.0)).spread, 8_000.0);
        // An age with no years to maturity known: mature, and said to be.
        assert_eq!(grown(mature, None, Some("fast"), Some(3.0), None).by, By::NoYears);
        // Hostile numbers change nothing.
        assert_eq!(grown(mature, Some(f64::NAN), None, Some(f64::INFINITY), Some(-5.0)).by, By::Mature);
    }
}
