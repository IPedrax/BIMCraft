//! Colours as commands give them: `"#rrggbb"` or `[r, g, b]`.

use serde_json::Value;

/// The colour `v` names, each channel 0 to 255; none for anything else.
pub fn parse(v: &Value) -> Option<[u8; 3]> {
    match v {
        Value::String(hex) => {
            let hex = hex.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
            let byte = |i: usize| hex.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok());
            Some([byte(0)?, byte(2)?, byte(4)?])
        }
        Value::Array(a) => match a.as_slice() {
            [r, g, b] => {
                let byte = |x: &Value| x.as_u64().and_then(|x| u8::try_from(x).ok());
                Some([byte(r)?, byte(g)?, byte(b)?])
            }
            _ => None,
        },
        _ => None,
    }
}
