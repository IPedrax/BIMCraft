//! Our own single-stroke lettering for plan annotation: capitals and lower case, Latin and Cyrillic (Russian, and
//! Ukrainian's Ґ, Є, І and Ї), digits, a few marks and the accents of Latin languages (acute, grave, circumflex, tilde,
//! diaeresis, double acute, caron, ring, macron, breve, dot, cedilla, ogonek and the stroke of Ł, Ø and Đ), and
//! Vietnamese's horn (Ơ, Ư) and tones (a hook above and a dot below besides acute, grave and tilde, a tone over the
//! vowel's own mark in Ấ or Ằ), drawn on an 8 x 12 grid (y up). Lower case is drawn as its own letters at x-height
//! (8 high), with ascenders to 12 and descenders below the baseline. What it has no letter for, a text type in it
//! letters from IBM Plex ([`crate::text`]).

type Glyph = &'static [&'static [(i8, i8)]];

const ACUTE: Glyph = &[&[(3, 13), (5, 15)]];
const GRAVE: Glyph = &[&[(3, 15), (5, 13)]];
const TILDE: Glyph = &[&[(1, 13), (3, 15), (5, 13), (7, 15)]];
/// Vietnamese's hook above (dấu hỏi): a small question mark without its dot, open at the bottom left so that it doesn't
/// read as a dot.
const HOOK: Glyph = &[&[(2, 14), (3, 15), (5, 15), (6, 14), (4, 13)]];
/// Vietnamese's dot below (dấu nặng).
const DOT_BELOW: Glyph = &[&[(4, -2), (4, -1)]];

const O: &[(i8, i8)] = &[(2, 0), (0, 2), (0, 10), (2, 12), (6, 12), (8, 10), (8, 2), (6, 0), (2, 0)];
const P: &[(i8, i8)] = &[(0, 0), (0, 12), (6, 12), (8, 10), (8, 8), (6, 6), (0, 6)];
const QUESTION: Glyph = &[&[(0, 10), (2, 12), (6, 12), (8, 10), (8, 8), (4, 5), (4, 3)], &[(4, 1), (4, 0)]];

fn glyph(c: char) -> Glyph {
    known(c).unwrap_or(QUESTION)
}

/// Its letter for capital `c`, if it has one.
fn known(c: char) -> Option<Glyph> {
    Some(match c {
        'A' => &[&[(0, 0), (4, 12), (8, 0)], &[(1, 3), (7, 3)]],
        'B' => &[&[(0, 0), (0, 12), (6, 12), (8, 10), (8, 8), (6, 6), (0, 6)], &[(6, 6), (8, 4), (8, 2), (6, 0), (0, 0)]],
        'C' => &[&[(8, 10), (6, 12), (2, 12), (0, 10), (0, 2), (2, 0), (6, 0), (8, 2)]],
        'D' => &[&[(0, 0), (0, 12), (5, 12), (8, 9), (8, 3), (5, 0), (0, 0)]],
        'E' => &[&[(8, 12), (0, 12), (0, 0), (8, 0)], &[(0, 6), (6, 6)]],
        'F' => &[&[(8, 12), (0, 12), (0, 0)], &[(0, 6), (6, 6)]],
        'G' => &[&[(8, 10), (6, 12), (2, 12), (0, 10), (0, 2), (2, 0), (6, 0), (8, 2), (8, 5), (5, 5)]],
        'H' => &[&[(0, 0), (0, 12)], &[(8, 0), (8, 12)], &[(0, 6), (8, 6)]],
        'I' => &[&[(2, 12), (6, 12)], &[(4, 12), (4, 0)], &[(2, 0), (6, 0)]],
        'J' => &[&[(8, 12), (8, 2), (6, 0), (2, 0), (0, 2)]],
        'K' => &[&[(0, 0), (0, 12)], &[(8, 12), (0, 4)], &[(3, 7), (8, 0)]],
        'L' => &[&[(0, 12), (0, 0), (8, 0)]],
        'M' => &[&[(0, 0), (0, 12), (4, 6), (8, 12), (8, 0)]],
        'N' => &[&[(0, 0), (0, 12), (8, 0), (8, 12)]],
        'O' => &[O],
        'P' => &[P],
        'Q' => &[O, &[(5, 3), (8, 0)]],
        'R' => &[P, &[(4, 6), (8, 0)]],
        'S' => &[&[(8, 10), (6, 12), (2, 12), (0, 10), (0, 8), (2, 6), (6, 6), (8, 4), (8, 2), (6, 0), (2, 0), (0, 2)]],
        'T' => &[&[(0, 12), (8, 12)], &[(4, 12), (4, 0)]],
        'U' => &[&[(0, 12), (0, 2), (2, 0), (6, 0), (8, 2), (8, 12)]],
        'V' => &[&[(0, 12), (4, 0), (8, 12)]],
        'W' => &[&[(0, 12), (2, 0), (4, 6), (6, 0), (8, 12)]],
        'X' => &[&[(0, 0), (8, 12)], &[(0, 12), (8, 0)]],
        'Y' => &[&[(0, 12), (4, 6), (8, 12)], &[(4, 6), (4, 0)]],
        'Z' => &[&[(0, 12), (8, 12), (0, 0), (8, 0)]],
        // Norwegian and Danish: an A grown into an E, its crossbar running on through the stem as the E's middle bar.
        'Æ' => &[&[(0, 0), (4, 12), (8, 12)], &[(4, 12), (4, 0), (8, 0)], &[(2, 6), (7, 6)]],
        '0' => &[&[(2, 0), (1, 2), (1, 10), (2, 12), (6, 12), (7, 10), (7, 2), (6, 0), (2, 0)]],
        '1' => &[&[(2, 10), (4, 12), (4, 0)], &[(2, 0), (6, 0)]],
        '2' => &[&[(0, 10), (2, 12), (6, 12), (8, 10), (8, 8), (0, 0), (8, 0)]],
        '3' => &[&[(0, 10), (2, 12), (6, 12), (8, 10), (8, 8), (6, 6), (8, 4), (8, 2), (6, 0), (2, 0), (0, 2)], &[(3, 6), (6, 6)]],
        '4' => &[&[(6, 0), (6, 12), (0, 4), (8, 4)]],
        '5' => &[&[(8, 12), (0, 12), (0, 7), (6, 7), (8, 5), (8, 2), (6, 0), (2, 0), (0, 2)]],
        '6' => &[&[(8, 10), (6, 12), (2, 12), (0, 10), (0, 2), (2, 0), (6, 0), (8, 2), (8, 5), (6, 7), (2, 7), (0, 5)]],
        '7' => &[&[(0, 12), (8, 12), (3, 0)]],
        '8' => &[&[
            (2, 6),
            (0, 8),
            (0, 10),
            (2, 12),
            (6, 12),
            (8, 10),
            (8, 8),
            (6, 6),
            (2, 6),
            (0, 4),
            (0, 2),
            (2, 0),
            (6, 0),
            (8, 2),
            (8, 4),
            (6, 6),
        ]],
        '9' => &[&[(0, 2), (2, 0), (6, 0), (8, 2), (8, 10), (6, 12), (2, 12), (0, 10), (0, 7), (2, 5), (6, 5), (8, 7)]],
        ' ' => &[],
        '.' => &[&[(3, 0), (4, 0), (4, 1), (3, 1), (3, 0)]],
        ',' => &[&[(4, 1), (4, 0), (3, -2)]],
        '-' => &[&[(1, 6), (7, 6)]],
        '+' => &[&[(4, 2), (4, 10)], &[(0, 6), (8, 6)]],
        '=' => &[&[(1, 4), (7, 4)], &[(1, 8), (7, 8)]],
        '_' => &[&[(0, -1), (8, -1)]],
        '/' => &[&[(0, 0), (8, 12)]],
        '(' => &[&[(6, 12), (4, 9), (4, 3), (6, 0)]],
        '{' => &[&[(6, 12), (4, 11), (4, 7), (2, 6), (4, 5), (4, 1), (6, 0)]],
        '}' => &[&[(2, 12), (4, 11), (4, 7), (6, 6), (4, 5), (4, 1), (2, 0)]],
        ')' => &[&[(2, 12), (4, 9), (4, 3), (2, 0)]],
        ':' => &[&[(4, 2), (4, 3)], &[(4, 8), (4, 9)]],
        '\'' => &[&[(4, 12), (4, 9)]],
        '"' => &[&[(3, 12), (3, 9)], &[(5, 12), (5, 9)]],
        '#' => &[&[(2, 0), (3, 12)], &[(5, 0), (6, 12)], &[(0, 4), (8, 4)], &[(0, 8), (8, 8)]],
        '×' => &[&[(1, 2), (7, 10)], &[(1, 10), (7, 2)]],
        '²' => &[&[(2, 11), (3, 12), (5, 12), (6, 11), (6, 10), (2, 7), (6, 7)]],
        // The other raised figures, on ²'s height: a size's inches, 3⁰ (`size_text`), and their fraction's dash and bar.
        '⁰' => &[&[(3, 7), (2, 8), (2, 11), (3, 12), (5, 12), (6, 11), (6, 8), (5, 7), (3, 7)]],
        '¹' => &[&[(3, 11), (4, 12), (4, 7)], &[(3, 7), (5, 7)]],
        '⁴' => &[&[(5, 7), (5, 12), (2, 9), (6, 9)]],
        '⁵' => &[&[(6, 12), (2, 12), (2, 10), (5, 10), (6, 9), (6, 8), (5, 7), (2, 7)]],
        '⁶' => &[&[(5, 12), (3, 12), (2, 11), (2, 8), (3, 7), (5, 7), (6, 8), (6, 9), (5, 10), (2, 10)]],
        '⁷' => &[&[(2, 12), (6, 12), (3, 7)]],
        '⁸' => {
            &[&[(3, 10), (2, 11), (3, 12), (5, 12), (6, 11), (5, 10), (3, 10), (2, 9), (2, 8), (3, 7), (5, 7), (6, 8), (6, 9), (5, 10)]]
        }
        '⁹' => &[&[(3, 7), (5, 7), (6, 8), (6, 11), (5, 12), (3, 12), (2, 11), (2, 10), (3, 9), (6, 9)]],
        '⁻' => &[&[(2, 9), (6, 9)]],
        '⁄' => &[&[(2, 6), (6, 13)]],
        '°' => &[&[(3, 12), (5, 12), (6, 11), (6, 9), (5, 8), (3, 8), (2, 9), (2, 11), (3, 12)]],
        '±' => &[&[(4, 5), (4, 11)], &[(1, 8), (7, 8)], &[(1, 2), (7, 2)]],
        // The ordinals (nº, 1ª): a small raised o or a, underlined, as Portuguese and Spanish write them.
        'º' => &[&[(3, 12), (5, 12), (6, 11), (6, 9), (5, 8), (3, 8), (2, 9), (2, 11), (3, 12)], &[(2, 6), (6, 6)]],
        'ª' => &[&[(6, 8), (6, 11), (5, 12), (3, 12), (2, 11), (2, 9), (3, 8), (6, 8)], &[(2, 6), (6, 6)]],
        // Cyrillic: the capitals the Latin alphabet shares are its strokes.
        'А' => glyph('A'),
        'В' => glyph('B'),
        'Е' => glyph('E'),
        'К' => glyph('K'),
        'М' => glyph('M'),
        'Н' => glyph('H'),
        'О' => glyph('O'),
        'Р' => glyph('P'),
        'С' => glyph('C'),
        'Т' => glyph('T'),
        'Х' => glyph('X'),
        'З' => glyph('3'),
        'Б' => &[&[(8, 12), (0, 12), (0, 0), (6, 0), (8, 2), (8, 5), (6, 7), (0, 7)]],
        'Г' => &[&[(8, 12), (0, 12), (0, 0)]],
        // Ukrainian: Ґ is Г with a short stroke standing above its crossbar's right end, into the accents' height.
        'Ґ' => &[&[(8, 12), (0, 12), (0, 0)], &[(8, 12), (8, 14)]],
        'Д' => &[&[(0, -2), (0, 0), (8, 0), (8, -2)], &[(1, 0), (3, 12), (7, 12), (7, 0)]],
        'Ж' => &[&[(4, 0), (4, 12)], &[(0, 12), (4, 6), (8, 12)], &[(0, 0), (4, 6), (8, 0)]],
        'И' => &[&[(0, 12), (0, 0), (8, 12), (8, 0)]],
        // Ukrainian: І is the Latin I; Ї is it with a diaeresis (see `accent`).
        'І' => glyph('I'),
        'Л' => &[&[(0, 0), (2, 2), (3, 12), (8, 12), (8, 0)]],
        'П' => &[&[(0, 0), (0, 12), (8, 12), (8, 0)]],
        'У' => &[&[(0, 12), (4, 5)], &[(8, 12), (3, 0), (1, 0)]],
        'Ф' => &[&[(4, 0), (4, 12)], &[(4, 10), (1, 10), (0, 9), (0, 5), (1, 4), (7, 4), (8, 5), (8, 9), (7, 10), (4, 10)]],
        'Ц' => &[&[(0, 12), (0, 0), (7, 0), (7, 12)], &[(7, 0), (8, 0), (8, -2)]],
        'Ч' => &[&[(0, 12), (0, 8), (2, 6), (8, 6)], &[(8, 12), (8, 0)]],
        'Ш' => &[&[(0, 12), (0, 0), (8, 0), (8, 12)], &[(4, 12), (4, 0)]],
        'Щ' => &[&[(0, 12), (0, 0), (6, 0), (6, 12)], &[(3, 12), (3, 0)], &[(6, 0), (8, 0), (8, -2)]],
        'Ъ' => &[&[(0, 12), (2, 12), (2, 0), (6, 0), (8, 2), (8, 5), (6, 7), (2, 7)]],
        'Ы' => &[&[(0, 12), (0, 0), (4, 0), (6, 2), (6, 5), (4, 7), (0, 7)], &[(8, 12), (8, 0)]],
        'Ь' => &[&[(0, 12), (0, 0), (6, 0), (8, 2), (8, 5), (6, 7), (0, 7)]],
        'Э' => &[&[(0, 10), (2, 12), (6, 12), (8, 10), (8, 2), (6, 0), (2, 0), (0, 2)], &[(3, 6), (8, 6)]],
        // Ukrainian: Є is a C with a bar from its left side that stops short of its right, where an Э's bar reaches.
        'Є' => &[&[(8, 10), (6, 12), (2, 12), (0, 10), (0, 2), (2, 0), (6, 0), (8, 2)], &[(0, 6), (5, 6)]],
        'Ю' => &[&[(0, 12), (0, 0)], &[(0, 6), (3, 6)], &[(5, 12), (3, 10), (3, 2), (5, 0), (6, 0), (8, 2), (8, 10), (6, 12), (5, 12)]],
        'Я' => &[&[(8, 0), (8, 12), (2, 12), (0, 10), (0, 8), (2, 6), (8, 6)], &[(4, 6), (0, 0)]],
        '!' => &[&[(4, 12), (4, 3)], &[(4, 1), (4, 0)]],
        ';' => &[&[(4, 8), (4, 9)], &[(4, 2), (3, -1)]],
        '*' => &[&[(4, 3), (4, 11)], &[(1, 5), (7, 9)], &[(1, 9), (7, 5)]],
        '%' => &[&[(0, 0), (8, 12)], &[(1, 12), (2, 12), (2, 10), (1, 10), (1, 12)], &[(6, 2), (7, 2), (7, 0), (6, 0), (6, 2)]],
        '&' => &[&[(8, 0), (1, 9), (1, 11), (2, 12), (4, 12), (5, 11), (5, 9), (0, 4), (0, 2), (2, 0), (5, 0), (8, 4)]],
        '[' => &[&[(6, 12), (3, 12), (3, 0), (6, 0)]],
        ']' => &[&[(2, 12), (5, 12), (5, 0), (2, 0)]],
        '<' => &[&[(7, 10), (1, 6), (7, 2)]],
        '>' => &[&[(1, 10), (7, 6), (1, 2)]],
        '@' => &[&[(6, 4), (6, 8), (3, 8), (2, 6), (3, 4), (6, 4), (8, 5), (8, 10), (6, 12), (2, 12), (0, 10), (0, 2), (2, 0), (7, 0)]],
        '?' => QUESTION,
        '\\' => &[&[(0, 12), (8, 0)]],
        '|' => &[&[(4, -2), (4, 13)]],
        '~' => &[&[(1, 6), (3, 8), (5, 6), (7, 8)]],
        '$' => &[&[(8, 10), (6, 11), (2, 11), (0, 9), (0, 8), (2, 6), (6, 6), (8, 4), (8, 3), (6, 1), (2, 1), (0, 3)], &[(4, 13), (4, -1)]],
        '€' => &[&[(8, 10), (6, 12), (3, 12), (1, 10), (1, 2), (3, 0), (6, 0), (8, 2)], &[(0, 7), (5, 7)], &[(0, 5), (5, 5)]],
        '³' => &[&[(2, 12), (6, 12), (4, 10), (6, 9), (5, 7), (2, 7)]],
        '·' => &[&[(4, 6), (4, 7)]],
        '–' | '—' => &[&[(0, 6), (8, 6)]],
        '‘' | '’' | 'ʼ' => &[&[(4, 12), (4, 9)]],
        '“' | '”' | '„' => &[&[(3, 12), (3, 9)], &[(5, 12), (5, 9)]],
        // Primes lean, distinct from the upright apostrophe and quotation mark.
        '′' => &[&[(5, 12), (3, 8)]],
        '″' => &[&[(3, 12), (1, 8)], &[(7, 12), (5, 8)]],
        '…' => &[
            &[(0, 0), (1, 0), (1, 1), (0, 1), (0, 0)],
            &[(3, 0), (4, 0), (4, 1), (3, 1), (3, 0)],
            &[(6, 0), (7, 0), (7, 1), (6, 1), (6, 0)],
        ],
        _ => return None,
    })
}

/// Its lower-case letter, keyed by the capital, on the same 8-wide grid at x-height 8 with descenders below the
/// baseline; none for a character drawn the same in both cases.
fn lower(c: char) -> Option<Glyph> {
    Some(match c {
        'A' => &[&[(8, 8), (8, 0)], &[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2)]],
        'B' => &[&[(0, 12), (0, 0)], &[(0, 6), (2, 8), (6, 8), (8, 6), (8, 2), (6, 0), (2, 0), (0, 2)]],
        'C' => &[&[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2)]],
        'D' => &[&[(8, 12), (8, 0)], &[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2)]],
        'E' => &[&[(8, 4), (0, 4), (0, 6), (2, 8), (5, 8), (7, 6), (8, 4)], &[(0, 4), (0, 2), (2, 0), (5, 0), (7, 2)]],
        'F' => &[&[(6, 12), (4, 12), (3, 10), (3, 0)], &[(0, 8), (7, 8)]],
        'G' => &[&[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2)], &[(8, 8), (8, -2), (6, -3), (2, -3)]],
        'H' => &[&[(0, 12), (0, 0)], &[(0, 6), (2, 8), (6, 8), (8, 6), (8, 0)]],
        'I' => &[&[(4, 11), (5, 11), (5, 12), (4, 12), (4, 11)], &[(4, 8), (4, 0)]],
        'J' => &[&[(4, 11), (5, 11), (5, 12), (4, 12), (4, 11)], &[(4, 8), (4, -2), (2, -3)]],
        'K' => &[&[(0, 12), (0, 0)], &[(8, 8), (0, 4)], &[(2, 5), (8, 0)]],
        'L' => &[&[(4, 12), (4, 2), (5, 0), (7, 0)]],
        'M' => &[&[(0, 8), (0, 0)], &[(0, 6), (2, 8), (4, 6), (4, 0)], &[(4, 6), (6, 8), (8, 6), (8, 0)]],
        'N' => &[&[(0, 8), (0, 0)], &[(0, 6), (2, 8), (6, 8), (8, 6), (8, 0)]],
        'O' => &[&[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2), (8, 6)]],
        'P' => &[&[(0, 8), (0, -3)], &[(0, 6), (2, 8), (6, 8), (8, 6), (8, 4), (6, 2), (0, 2)]],
        'Q' => &[&[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2)], &[(8, 8), (8, -3)]],
        'R' => &[&[(0, 8), (0, 0)], &[(0, 6), (2, 8), (6, 8), (8, 7)]],
        'S' => &[&[(8, 7), (6, 8), (2, 8), (0, 7), (0, 5), (2, 4), (6, 4), (8, 3), (8, 1), (6, 0), (2, 0), (0, 1)]],
        'T' => &[&[(4, 12), (4, 2), (5, 0), (7, 0)], &[(0, 8), (8, 8)]],
        'U' => &[&[(0, 8), (0, 2), (2, 0), (6, 0), (8, 2)], &[(8, 8), (8, 0)]],
        'V' => &[&[(0, 8), (4, 0), (8, 8)]],
        'W' => &[&[(0, 8), (2, 0), (4, 5), (6, 0), (8, 8)]],
        'X' => &[&[(0, 8), (8, 0)], &[(0, 0), (8, 8)]],
        'Y' => &[&[(0, 8), (4, 2)], &[(8, 8), (4, 2), (2, -3), (0, -3)]],
        'Z' => &[&[(0, 8), (8, 8), (0, 0), (8, 0)]],
        // Cyrillic, lower case: its own letter, not the capital shrunk.
        'А' => &[&[(8, 8), (8, 0)], &[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2)]],
        'Б' => &[&[(8, 10), (6, 12), (3, 12), (1, 10), (0, 7), (0, 3), (2, 0), (6, 0), (8, 2), (8, 5), (6, 7), (0, 7)]],
        'В' => &[&[(0, 8), (0, 0)], &[(0, 8), (5, 8), (7, 6), (5, 4), (0, 4)], &[(0, 4), (6, 4), (8, 2), (6, 0), (0, 0)]],
        'Г' => &[&[(0, 0), (0, 8), (8, 8)]],
        'Д' => &[&[(2, 0), (2, 8), (6, 8), (6, 0)], &[(0, 8), (8, 8)], &[(2, 0), (2, -2)], &[(6, 0), (6, -2)]],
        'Е' => &[&[(8, 4), (0, 4), (0, 6), (2, 8), (5, 8), (7, 6), (8, 4)], &[(0, 4), (0, 2), (2, 0), (5, 0), (7, 2)]],
        'Ж' => &[&[(4, 8), (4, 0)], &[(0, 8), (4, 4), (0, 0)], &[(8, 8), (4, 4), (8, 0)]],
        'З' => &[&[(0, 7), (2, 8), (6, 8), (8, 6), (8, 5), (6, 4), (2, 4)], &[(6, 4), (8, 3), (8, 2), (6, 0), (2, 0), (0, 1)]],
        'И' => &[&[(0, 8), (0, 0), (8, 8), (8, 0)]],
        'Й' => &[&[(0, 8), (0, 0), (8, 8), (8, 0)]],
        'К' => &[&[(0, 8), (0, 0)], &[(8, 8), (0, 4)], &[(2, 5), (8, 0)]],
        'Л' => &[&[(0, 0), (2, 2), (3, 8), (8, 8), (8, 0)]],
        'М' => &[&[(0, 0), (0, 8), (4, 4), (8, 8), (8, 0)]],
        'Н' => &[&[(0, 8), (0, 0)], &[(8, 8), (8, 0)], &[(0, 4), (8, 4)]],
        'О' => &[&[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2), (8, 6)]],
        'П' => &[&[(0, 0), (0, 8), (8, 8), (8, 0)]],
        'Р' => &[&[(0, 8), (0, -3)], &[(0, 6), (2, 8), (6, 8), (8, 6), (8, 4), (6, 2), (0, 2)]],
        'С' => &[&[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2)]],
        'Т' => &[&[(0, 8), (8, 8)], &[(4, 8), (4, 0)]],
        'У' => &[&[(0, 8), (4, 2)], &[(8, 8), (2, -3), (0, -3)]],
        'Ф' => {
            &[&[(4, 10), (4, -2)], &[(4, 8), (2, 8), (0, 6), (0, 2), (2, 0), (4, 0)], &[(4, 8), (6, 8), (8, 6), (8, 2), (6, 0), (4, 0)]]
        }
        'Х' => &[&[(0, 8), (8, 0)], &[(0, 0), (8, 8)]],
        'Ц' => &[&[(0, 8), (0, 0), (7, 0), (7, 8)], &[(7, 0), (8, 0), (8, -2)]],
        'Ч' => &[&[(0, 8), (0, 5), (2, 3), (8, 3)], &[(8, 8), (8, 0)]],
        'Ш' => &[&[(0, 8), (0, 0), (8, 0), (8, 8)], &[(4, 8), (4, 0)]],
        'Щ' => &[&[(0, 8), (0, 0), (6, 0), (6, 8)], &[(3, 8), (3, 0)], &[(6, 0), (8, 0), (8, -2)]],
        'Ъ' => &[&[(2, 8), (2, 0)], &[(0, 8), (2, 8)], &[(2, 6), (5, 6), (7, 4), (7, 2), (5, 0), (2, 0)]],
        'Ы' => &[&[(0, 8), (0, 0), (4, 0), (6, 2), (6, 4), (4, 6), (0, 6)], &[(8, 8), (8, 0)]],
        'Ь' => &[&[(0, 8), (0, 0), (4, 0), (6, 2), (6, 4), (4, 6), (0, 6)]],
        'Э' => &[&[(0, 6), (2, 8), (6, 8), (8, 6), (8, 2), (6, 0), (2, 0), (0, 2)], &[(3, 4), (8, 4)]],
        'Ю' => &[&[(0, 8), (0, 0)], &[(0, 4), (3, 4)], &[(6, 8), (4, 6), (4, 2), (6, 0), (7, 0), (8, 2), (8, 6), (6, 8)]],
        'Я' => &[&[(8, 0), (8, 8), (2, 8), (0, 6), (2, 4), (8, 4)], &[(4, 4), (0, 0)]],
        'Є' => &[&[(8, 6), (6, 8), (2, 8), (0, 6), (0, 2), (2, 0), (6, 0), (8, 2)], &[(0, 4), (6, 4)]],
        'Ґ' => &[&[(0, 0), (0, 8), (8, 8)], &[(8, 8), (8, 10)]],
        'І' => &[&[(4, 11), (5, 11), (5, 12), (4, 12), (4, 11)], &[(4, 8), (4, 0)]],
        _ => return None,
    })
}

/// An accented capital as its base letter and accent.
fn accent(c: char) -> Option<(char, Glyph)> {
    const CIRCUMFLEX: Glyph = &[&[(2, 13), (4, 15), (6, 13)]];
    const DIAERESIS: Glyph = &[&[(2, 14), (2, 15)], &[(6, 14), (6, 15)]];
    const DOUBLE_ACUTE: Glyph = &[&[(1, 13), (3, 15)], &[(5, 13), (7, 15)]];
    const CARON: Glyph = &[&[(2, 15), (4, 13), (6, 15)]];
    const RING: Glyph = &[&[(3, 13), (3, 15), (5, 15), (5, 13), (3, 13)]];
    const MACRON: Glyph = &[&[(2, 14), (6, 14)]];
    const BREVE: Glyph = &[&[(2, 15), (3, 13), (5, 13), (6, 15)]];
    const DOT: Glyph = &[&[(4, 14), (4, 15)]];
    const CEDILLA: Glyph = &[&[(4, 0), (5, -1), (3, -3)]];
    const OGONEK: Glyph = &[&[(6, 0), (5, -2), (7, -3)]];
    const SLASH: Glyph = &[&[(-1, -1), (9, 13)]];
    const BAR: Glyph = &[&[(-1, 4), (3, 8)]];
    const CROSSBAR: Glyph = &[&[(-1, 6), (3, 6)]];
    // The horn rises from the O's right shoulder and from the top of the U's right stem.
    const HORN_O: Glyph = &[&[(7, 11), (9, 13)]];
    const HORN_U: Glyph = &[&[(8, 11), (10, 13)]];
    let mark = match c {
        'Ё' => return Some(('Е', DIAERESIS)),
        // Ukrainian: Ї is І with the same two dots.
        'Ї' => return Some(('І', DIAERESIS)),
        'Й' => return Some(('И', BREVE)),
        'Á' | 'É' | 'Í' | 'Ó' | 'Ú' | 'Ý' | 'Ć' | 'Ĺ' | 'Ń' | 'Ŕ' | 'Ś' | 'Ź' => ACUTE,
        'À' | 'È' | 'Ì' | 'Ò' | 'Ù' => GRAVE,
        'Â' | 'Ê' | 'Î' | 'Ô' | 'Û' => CIRCUMFLEX,
        'Ã' | 'Õ' | 'Ñ' => TILDE,
        'Ä' | 'Ë' | 'Ï' | 'Ö' | 'Ü' | 'Ÿ' => DIAERESIS,
        'Ő' | 'Ű' => DOUBLE_ACUTE,
        'Č' | 'Ď' | 'Ě' | 'Ň' | 'Ř' | 'Š' | 'Ť' | 'Ž' => CARON,
        'Å' | 'Ů' => RING,
        'Ā' | 'Ē' | 'Ī' | 'Ō' | 'Ū' => MACRON,
        'Ă' | 'Ğ' => BREVE,
        'Ė' | 'Ż' | 'İ' => DOT,
        'Ç' | 'Ş' => CEDILLA,
        'Ą' | 'Ę' => OGONEK,
        'Ø' => SLASH,
        'Ł' => BAR,
        'Đ' => CROSSBAR,
        'Ơ' => HORN_O,
        'Ư' => HORN_U,
        _ => return None,
    };
    Some((base(c)?, mark))
}

/// A Vietnamese vowel with a tone as the vowel, which may have a mark of its own (Ă, Â, Ê, Ô, Ơ, Ư), and the tone's mark.
fn tone(c: char) -> Option<(char, Glyph)> {
    const VOWELS: [char; 12] = ['A', 'Ă', 'Â', 'E', 'Ê', 'I', 'O', 'Ô', 'Ơ', 'U', 'Ư', 'Y'];
    const TONES: [(Glyph, &str); 5] =
        [(ACUTE, "ÁẮẤÉẾÍÓỐỚÚỨÝ"), (GRAVE, "ÀẰẦÈỀÌÒỒỜÙỪỲ"), (HOOK, "ẢẲẨẺỂỈỎỔỞỦỬỶ"), (TILDE, "ÃẴẪẼỄĨÕỖỠŨỮỸ"), (DOT_BELOW, "ẠẶẬẸỆỊỌỘỢỤỰỴ")];
    TONES.iter().find_map(|&(mark, vowels)| vowels.chars().position(|v| v == c).map(|i| (VOWELS[i], mark)))
}

fn base(c: char) -> Option<char> {
    Some(match c {
        'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' | 'Ă' | 'Ą' => 'A',
        'Ć' | 'Č' | 'Ç' => 'C',
        'Ď' | 'Đ' => 'D',
        'É' | 'È' | 'Ê' | 'Ë' | 'Ě' | 'Ē' | 'Ė' | 'Ę' => 'E',
        'Ğ' => 'G',
        'Í' | 'Ì' | 'Î' | 'Ï' | 'Ī' | 'İ' => 'I',
        'Ĺ' | 'Ł' => 'L',
        'Ñ' | 'Ń' | 'Ň' => 'N',
        'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' | 'Ő' | 'Ō' | 'Ø' | 'Ơ' => 'O',
        'Ŕ' | 'Ř' => 'R',
        'Ś' | 'Š' | 'Ş' => 'S',
        'Ť' => 'T',
        'Ú' | 'Ù' | 'Û' | 'Ü' | 'Ű' | 'Ů' | 'Ū' | 'Ư' => 'U',
        'Ý' | 'Ÿ' => 'Y',
        'Ź' | 'Ž' | 'Ż' => 'Z',
        _ => return None,
    })
}

/// Whether it has a letter for `c` (in either case): else it draws a question mark.
pub fn has(c: char) -> bool {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) => accent(u).is_some() || tone(u).is_some() || known(u).is_some(),
        // ß is SS.
        (Some(_), Some(_)) => c.to_uppercase().all(has),
        _ => false,
    }
}

/// Grid units from one character to the next.
const ADVANCE: f32 = 11.0;

/// Grid units from a raised figure to the next character: they are half as wide as the others, and stand as close, so a size
/// (`size_text`) reads as one word.
const RAISED: f32 = 7.0;

/// How far left of its place on the grid a raised figure is drawn, its own margin taken up.
const RAISED_IN: f32 = 2.0;

fn raised(c: char) -> bool {
    matches!(c, '⁰' | '¹' | '²' | '³' | '⁴'..='⁹' | '⁻' | '⁄')
}

/// Whether `c` is a unit's power, m² and kg/m³, with `before` ahead of it: it has a letter's room, as it always had, so a
/// drawing's areas read as they did.
pub(crate) fn power(before: Option<char>, c: char) -> bool {
    matches!(c, '²' | '³') && before.is_some_and(char::is_alphabetic)
}

/// Each character of `text` with whether it stands close, as a size's raised figure does.
fn close(text: &str) -> impl Iterator<Item = (char, bool)> + '_ {
    text.chars().scan(None, |before, c| {
        let close = raised(c) && !power(*before, c);
        *before = Some(c);
        Some((c, close))
    })
}

/// What a unit's power has beside a size's raised figure: how much farther right it is drawn, and its own way to the next
/// character, its capital 1 high.
pub(crate) const POWER: (f32, f32) = (RAISED_IN / 12.0, ADVANCE / 12.0);

/// How far it is from `c` to the next character, its capital 1 high.
pub fn advance(c: char) -> f32 {
    if raised(c) { RAISED / 12.0 } else { c.to_uppercase().count() as f32 * ADVANCE / 12.0 }
}

/// How wide `text` is at `height` px.
pub fn width(text: &str, height: f32) -> f32 {
    if text.is_empty() {
        0.0
    } else {
        (close(text).map(|(_, close)| if close { RAISED } else { ADVANCE }).sum::<f32>() - 3.0) * height / 12.0
    }
}

/// Polylines drawing `text` with capitals `height` px tall (lower case at x-height, ascenders to the capitals' height
/// and descenders below the baseline), from `(x, y)` on the baseline, y down.
pub fn strokes(text: &str, x: f32, y: f32, height: f32) -> Vec<Vec<(f32, f32)>> {
    let k = height / 12.0;
    let mut out = Vec::new();
    let chars: Vec<(char, bool, bool)> = close(text)
        .flat_map(|(ch, close)| {
            let lower = ch.is_lowercase();
            ch.to_uppercase().map(move |u| (u, lower, close)).collect::<Vec<_>>()
        })
        .collect();
    let mut along = 0.0;
    for (ch, lower, close) in chars {
        let x0 = x + (along - if close { RAISED_IN } else { 0.0 }) * k;
        along += if close { RAISED } else { ADVANCE };
        // A tone over a vowel's own mark (Ấ, Ằ, Ể) goes over that mark, a mark's height higher; the dot below stays below.
        let (c, toned, raise): (char, Glyph, i8) = match tone(ch) {
            Some((v, t)) => (v, t, if matches!(v, 'Ă' | 'Â' | 'Ê' | 'Ô') && t != DOT_BELOW { 3 } else { 0 }),
            None => (ch, &[], 0),
        };
        let (letter_char, mark): (char, Glyph) = match accent(c) {
            Some((b, m)) => (b, m),
            None => (c, &[]),
        };
        // Lower case sits at x-height: its own glyph, with accents and tones 4 grid units lower than a capital's.
        let (letter, shift): (Glyph, i8) =
            if lower { (lower_glyph(letter_char).unwrap_or_else(|| glyph(letter_char)), -4) } else { (glyph(letter_char), 0) };
        for (lines, up) in [(letter, 0), (mark, shift), (toned, raise + shift)] {
            for line in lines {
                out.push(line.iter().map(|&(gx, gy)| (x0 + f32::from(gx) * k, y - f32::from(gy + up) * k)).collect());
            }
        }
    }
    out
}

/// [`lower`], the lower-case glyph for capital `c`.
fn lower_glyph(c: char) -> Option<Glyph> {
    lower(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_s_raised_figures_stand_as_close_as_its_letters_do() {
        // The gap between one character's right side and the next one's left, in grid units.
        let sides = |s: &str| {
            let k = 1.0;
            let xs: Vec<f32> = strokes(s, 0.0, 0.0, 12.0 * k).into_iter().flatten().map(|p| p.0).collect();
            (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max))
        };
        for c in ["⁰", "²", "⁷", "⁹", "⁻", "⁄"] {
            let (l, r) = sides(c);
            assert!(l >= -0.01 && r <= width(c, 12.0) + 0.01, "{c} from {l} to {r}, {} wide", width(c, 12.0));
        }
        assert!(width("7¹¹⁻⁷⁄¹⁶", 12.0) < 0.75 * width("711-7/16", 12.0));
        assert_eq!(width("3050", 12.0), 41.0);
        // A unit's power is no size: its area reads as it always did.
        assert_eq!(width("m²", 12.0), 19.0);
        assert_eq!(strokes("m²", 0.0, 0.0, 12.0).last().unwrap()[0].0, 11.0 + f32::from(glyph('²')[0][0].0));
    }

    #[test]
    fn engineering_primes_lean_at_the_top_and_ellipsis_has_three_baseline_dots() {
        for (mark, lines) in [("′", 1), ("″", 2)] {
            let strokes = strokes(mark, 0.0, 0.0, 12.0);
            assert!(mark.chars().all(has));
            assert_eq!(strokes.len(), lines);
            for stroke in strokes {
                assert!(stroke.iter().all(|&(x, y)| (0.0..=8.0).contains(&x) && (-12.0..=-8.0).contains(&y)));
                assert!(stroke[0].0 > stroke[1].0 && stroke[0].1 < stroke[1].1, "a prime leans, unlike an apostrophe");
            }
        }
        let dots = strokes("…", 0.0, 0.0, 12.0);
        assert!(has('…'));
        assert_eq!(dots.len(), 3);
        assert!(dots.iter().flatten().all(|&(x, y)| (0.0..=8.0).contains(&x) && (-1.0..=0.0).contains(&y)));
    }

    #[test]
    fn lower_case_is_drawn_as_its_own_glyphs_and_unknown_characters_as_a_question_mark() {
        assert_ne!(strokes("living", 0.0, 0.0, 12.0), strokes("LIVING", 0.0, 0.0, 12.0));
        assert_ne!(strokes("mm", 0.0, 0.0, 12.0), strokes("MM", 0.0, 0.0, 12.0));
        let x = strokes("x", 0.0, 0.0, 12.0);
        assert!(x.iter().flatten().all(|&(_, y)| (-8.0..=0.0).contains(&y)), "lower case sits at x-height: {x:?}");
        assert_eq!(strokes("ω", 0.0, 0.0, 12.0), strokes("?", 0.0, 0.0, 12.0));
        assert!(strokes(" ", 0.0, 0.0, 12.0).is_empty());
    }

    #[test]
    fn ordinals_are_drawn_not_asked_about() {
        assert!(has('º') && has('ª'));
        assert_ne!(strokes("º", 0.0, 0.0, 12.0), strokes("?", 0.0, 0.0, 12.0));
    }

    #[test]
    fn accented_letters_are_their_base_letter_plus_an_accent() {
        let plain = strokes("a", 0.0, 0.0, 12.0);
        let acute = strokes("á", 0.0, 0.0, 12.0);
        assert_eq!(acute.len(), plain.len() + 1);
        assert_eq!(acute[..plain.len()], plain[..]);
    }

    #[test]
    fn cyrillic_capitals_are_drawn_each_its_own_and_lower_case_as_them() {
        let unknown = strokes("?", 0.0, 0.0, 12.0);
        let all = "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ";
        let drawn: Vec<_> = all.chars().map(|c| strokes(&c.to_string(), 0.0, 0.0, 12.0)).collect();
        for (c, s) in all.chars().zip(&drawn) {
            assert!(!s.is_empty() && *s != unknown, "{c} is not drawn");
        }
        for (i, a) in drawn.iter().enumerate() {
            assert!(drawn.iter().skip(i + 1).all(|b| b != a), "{} looks like another", all.chars().nth(i).unwrap_or(' '));
        }
        // The letters the Latin alphabet shares are the same strokes.
        assert_eq!(strokes("АВЕКМНОРСТХ", 0.0, 0.0, 12.0), strokes("ABEKMHOPCTX", 0.0, 0.0, 12.0));
        assert!(!strokes("шлейф ёж", 0.0, 0.0, 12.0).is_empty());
        assert_ne!(strokes("шлейф ёж", 0.0, 0.0, 12.0), strokes("ШЛЕЙФ ЁЖ", 0.0, 0.0, 12.0));
        // Й and Ё are И and Е with their marks over them.
        let (i, short) = (strokes("И", 0.0, 0.0, 12.0), strokes("Й", 0.0, 0.0, 12.0));
        assert_eq!(short[..i.len()], i[..]);
        let (e, yo) = (strokes("Е", 0.0, 0.0, 12.0), strokes("Ё", 0.0, 0.0, 12.0));
        assert_eq!(yo[..e.len()], e[..]);
    }

    #[test]
    fn ukrainian_letters_are_drawn_each_its_own_and_lower_case_as_them() {
        let unknown = strokes("?", 0.0, 0.0, 12.0);
        let letters = "ІЇЄҐ";
        let drawn: Vec<_> = letters.chars().map(|c| strokes(&c.to_string(), 0.0, 0.0, 12.0)).collect();
        for (c, s) in letters.chars().zip(&drawn) {
            let lower = c.to_lowercase().next().unwrap_or(c);
            assert!(has(c) && has(lower), "{c} is not in the font");
            assert!(!s.is_empty() && *s != unknown, "{c} is not drawn");
            assert_ne!(strokes(&lower.to_string(), 0.0, 0.0, 12.0), unknown, "{c} in lower case");
            assert_ne!(strokes(&lower.to_string(), 0.0, 0.0, 12.0), *s, "{c} in lower case is its own letter");
        }
        for (i, a) in drawn.iter().enumerate() {
            assert!(drawn.iter().skip(i + 1).all(|b| b != a), "{} looks like another", letters.chars().nth(i).unwrap_or(' '));
        }
        assert_ne!(strokes("ІЇЄҐ", 0.0, 0.0, 12.0), strokes("????", 0.0, 0.0, 12.0));
        // І is the Latin I, Ї is І with the diaeresis Ё carries.
        assert_eq!(strokes("І", 0.0, 0.0, 12.0), strokes("I", 0.0, 0.0, 12.0));
        let (i, yi) = (strokes("І", 0.0, 0.0, 12.0), strokes("Ї", 0.0, 0.0, 12.0));
        assert_eq!((yi.len(), yi[..i.len()].to_vec()), (i.len() + 2, i), "Ї is І with two dots");
        // Ґ is Г with a stroke above its crossbar's right end.
        let (g, ge) = (strokes("Г", 0.0, 0.0, 12.0), strokes("Ґ", 0.0, 0.0, 12.0));
        assert_eq!((ge.len(), ge[..g.len()].to_vec()), (g.len() + 1, g), "Ґ is Г with a stroke");
        // Є is neither С nor Э: its bar runs in from the left and stops short of the right.
        for other in ["С", "Э"] {
            assert_ne!(strokes("Є", 0.0, 0.0, 12.0), strokes(other, 0.0, 0.0, 12.0), "Є looks like {other}");
        }
        // Ukrainian writes its apostrophe as U+02BC, drawn as the upright one.
        assert!(has('ʼ'));
        assert_eq!(strokes("ʼ", 0.0, 0.0, 12.0), strokes("’", 0.0, 0.0, 12.0));
        // Its width is a character's, as every letter's.
        assert_eq!(width("ІЇЄҐʼ", 12.0), 5.0 * ADVANCE - 3.0);
        for word in ["Кухня-вітальня", "Тех. приміщення", "Їдальня", "Ґанок", "Спальня 1", "С/В"]
        {
            assert!(word.chars().all(has), "{word}");
        }
    }

    #[test]
    fn latin_and_russian_lettering_keeps_the_strokes_it_had() {
        let unknown = strokes("?", 0.0, 0.0, 12.0);
        let control = "AZaz АЯая 0123";
        for c in control.chars().filter(|c| *c != ' ') {
            assert!(has(c), "{c} is no longer in the font");
            assert_ne!(strokes(&c.to_string(), 0.0, 0.0, 12.0), unknown, "{c} is no longer drawn");
        }
        // Each letter's own strokes, and the whole line's: the counts they have always had.
        let lines = |s: &str| strokes(s, 0.0, 0.0, 12.0).len();
        assert_eq!(control.chars().filter(|c| *c != ' ').map(|c| lines(&c.to_string())).sum::<usize>(), lines(control));
        assert_eq!(lines(control), 20);
        assert_eq!(width(control, 12.0), 151.0);
    }

    #[test]
    fn it_says_which_letters_it_has_so_a_text_type_can_letter_the_rest_from_plex() {
        for c in "aÁőŰčŘåŁøßé€!?Жй".chars() {
            assert!(has(c), "{c}");
        }
        for c in "ωΣ漢".chars() {
            assert!(!has(c), "{c}");
        }
        assert_eq!(strokes("Ő", 0.0, 0.0, 12.0).len(), strokes("O", 0.0, 0.0, 12.0).len() + 2, "a double acute");
    }

    #[test]
    fn the_ae_ligature_is_drawn_not_questioned() {
        let ae = strokes("Æ", 0.0, 0.0, 12.0);
        assert_ne!(ae, strokes("?", 0.0, 0.0, 12.0));
        assert_eq!(strokes("æ", 0.0, 0.0, 12.0), ae);
        assert!(ae.len() > strokes("E", 0.0, 0.0, 12.0).len(), "an A grown into an E has more strokes than an E");
        assert!(has('Æ'));
    }

    #[test]
    fn ae_is_an_a_grown_into_an_e_that_a_small_tag_still_reads() {
        let ae = strokes("Æ", 0.0, 0.0, 12.0);
        for other in ["A", "E"] {
            assert_ne!(strokes(other, 0.0, 0.0, 12.0), ae, "{other}");
        }
        // In its own cell, clear of the letters either side.
        assert!(ae.iter().flatten().all(|&(x, y)| (0.0..=8.0).contains(&x) && (-12.0..=0.0).contains(&y)), "{ae:?}");
        // One bar between the baseline and the top, the A's crossbar running on through the stem as the E's middle bar:
        // two bars at different heights run together into one smudge in a tag a few millimetres high.
        let segments: Vec<_> = ae.iter().flat_map(|line| line.windows(2).map(|w| (w[0], w[1]))).collect();
        let bars: Vec<_> = segments.iter().filter(|(a, b)| a.1 == b.1 && a.1 < 0.0 && a.1 > -12.0).collect();
        assert_eq!(bars.len(), 1, "{bars:?}");
        let stem = 4.0;
        assert!(bars.iter().all(|(a, b)| a.0.min(b.0) < stem && a.0.max(b.0) > stem), "{bars:?}");
        // Its left leg slopes up from the baseline as an A's does; the E's top and bottom bars run right from the stem.
        assert!(segments.iter().any(|&(a, b)| (a, b) == ((0.0, 0.0), (stem, -12.0))), "{segments:?}");
        for y in [0.0, -12.0] {
            assert!(segments.iter().any(|&(a, b)| a.1 == y && b.1 == y && a.0.min(b.0) == stem && a.0.max(b.0) == 8.0), "{y}");
        }
    }

    #[test]
    fn text_is_scaled_to_its_height_from_the_baseline() {
        let s = strokes("I", 10.0, 100.0, 24.0);
        let ys: Vec<f32> = s.iter().flatten().map(|p| p.1).collect();
        assert_eq!(ys.iter().copied().fold(f32::MAX, f32::min), 76.0);
        assert_eq!(ys.iter().copied().fold(f32::MIN, f32::max), 100.0);
        assert_eq!(width("II", 12.0), 19.0);
    }

    #[test]
    fn dutch_words_are_all_drawn_including_ij_and_its_diaeresis_and_accents() {
        for word in ["IJSSELSTRAAT", "ijzer", "geëist", "ruïne", "coördinatie", "café", "één", "idee\u{eb}n", "Brussel"] {
            assert!(word.chars().all(has), "{word}");
        }
        // ë is E and a diaeresis, ï is I and one: two marks more than the plain letter.
        assert_eq!(strokes("ë", 0.0, 0.0, 12.0).len(), strokes("e", 0.0, 0.0, 12.0).len() + 2);
        assert_eq!(strokes("ï", 0.0, 0.0, 12.0).len(), strokes("i", 0.0, 0.0, 12.0).len() + 2);
    }

    #[test]
    fn vietnamese_letters_are_all_drawn_each_its_own_with_tones_over_their_marks_or_under_the_vowel() {
        let letters = "AĂÂEÊIOÔƠUƯYĐ\
                       ÁẮẤÉẾÍÓỐỚÚỨÝÀẰẦÈỀÌÒỒỜÙỪỲẢẲẨẺỂỈỎỔỞỦỬỶÃẴẪẼỄĨÕỖỠŨỮỸẠẶẬẸỆỊỌỘỢỤỰỴ";
        let unknown = strokes("?", 0.0, 0.0, 12.0);
        let drawn: Vec<_> = letters.chars().map(|c| strokes(&c.to_string(), 0.0, 0.0, 12.0)).collect();
        for (c, s) in letters.chars().zip(&drawn) {
            let small = c.to_lowercase().next().unwrap_or(c);
            assert!(has(c) && has(small) && *s != unknown, "{c} is not drawn");
            let lower = strokes(&small.to_string(), 0.0, 0.0, 12.0);
            assert!(!lower.is_empty() && lower != unknown, "{c} in lower case is drawn");
            assert_ne!(lower, *s, "{c} in lower case is its own letter");
        }
        for (i, a) in drawn.iter().enumerate() {
            assert!(drawn.iter().skip(i + 1).all(|b| b != a), "{} looks like another", letters.chars().nth(i).unwrap_or(' '));
        }
        for word in ["Tầng 1", "Mặt bằng", "Mặt cắt", "Phòng ngủ", "Cửa sổ", "Cửa đi", "LÊN", "XUỐNG", "Tỷ lệ", "Nhà vệ sinh"]
        {
            assert!(word.chars().all(has), "{word}");
        }
        let top = |s: &str| strokes(s, 0.0, 0.0, 12.0).iter().flatten().map(|p| p.1).fold(f32::MAX, f32::min);
        let bottom = |s: &str| strokes(s, 0.0, 0.0, 12.0).iter().flatten().map(|p| p.1).fold(f32::MIN, f32::max);
        // Ấ is Â with an acute over its circumflex, and Ạ is A with a dot under the baseline (y is down).
        let (a, hat, a_hat_acute) = (strokes("A", 0.0, 0.0, 12.0), strokes("Â", 0.0, 0.0, 12.0), strokes("Ấ", 0.0, 0.0, 12.0));
        assert_eq!((a_hat_acute.len(), a_hat_acute[..hat.len()].to_vec()), (a.len() + 2, hat));
        assert!(top("Ấ") < top("Â") && top("Á") == top("Â"), "the acute rises over the circumflex, not into it");
        assert!(bottom("Ạ") > 0.0 && bottom("Ậ") > 0.0 && top("Ậ") == top("Â"), "the dot goes under the baseline");
        // Ơ and Ư are O and U with a horn, Đ is D crossed.
        for (plain, marked) in [("O", "Ơ"), ("U", "Ư"), ("D", "Đ")] {
            let (p, m) = (strokes(plain, 0.0, 0.0, 12.0), strokes(marked, 0.0, 0.0, 12.0));
            assert_eq!((m.len(), m[..p.len()].to_vec()), (p.len() + 1, p), "{marked}");
        }
    }
}
