//! Sizes as window and door tags letter them: feet and inches run together, 3'-0" x 5'-0" as 3⁰5⁰, the inches small and raised
//! so the two never read as one number. A schedule's field asks for it (`FieldFormat::feet_inches`).

/// The finest fraction of an inch a size shows, 1/64.
const FINEST: i64 = 64;

/// A length, mm, as feet and raised inches: 3⁰, 2¹⁰, and 3⁰⁻³⁄⁴ for 3'-0 3/4", to 1/64", so a size between two whole inches is
/// never said to be one of them. `?` for what is no size.
pub fn feet_inches(mm: f64) -> String {
    let parts = mm / 25.4 * FINEST as f64;
    if !(parts.is_finite() && parts > 0.0 && parts < 1e12) {
        return "?".into();
    }
    let parts = parts.round() as i64;
    let (feet, rest) = (parts / (12 * FINEST), parts % (12 * FINEST));
    let (inches, mut top) = (rest / FINEST, rest % FINEST);
    let mut out = format!("{feet}{}", raised(&inches.to_string()));
    if top > 0 {
        let mut bottom = FINEST;
        while top % 2 == 0 {
            (top, bottom) = (top / 2, bottom / 2);
        }
        out.push_str(&raised(&format!("-{top}/{bottom}")));
    }
    out
}

/// A length, mm, to the finest fraction of an inch a size shows: what a person reads off [`feet_inches`].
pub(crate) fn to_finest(mm: f64) -> f64 {
    let per = 25.4 / FINEST as f64;
    (mm / per).round() * per
}

/// [`feet_inches`] of a height, which may be nothing (0⁰, a sill on the floor) or below (-1⁶).
pub fn signed_feet_inches(mm: f64) -> String {
    // Under half the finest fraction rounds to nothing, whichever its sign.
    if mm.abs() / 25.4 * (FINEST as f64) < 0.5 {
        return format!("0{}", raised("0"));
    }
    format!("{}{}", if mm < 0.0 { "-" } else { "" }, feet_inches(mm.abs()))
}

/// The small raised characters, beside what each is lettered as.
const RAISED: [(char, char); 12] = [
    ('⁰', '0'),
    ('¹', '1'),
    ('²', '2'),
    ('³', '3'),
    ('⁴', '4'),
    ('⁵', '5'),
    ('⁶', '6'),
    ('⁷', '7'),
    ('⁸', '8'),
    ('⁹', '9'),
    ('⁻', '-'),
    ('⁄', '/'),
];

fn raised(text: &str) -> String {
    text.chars().map(|c| RAISED.iter().find(|(_, plain)| *plain == c).map_or(c, |(r, _)| *r)).collect()
}
