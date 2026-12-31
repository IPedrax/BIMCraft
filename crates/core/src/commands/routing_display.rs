//! The routing display's commands (R-5): `routing_settings`, the project's rise and drop marks and the gap a lower run
//! breaks with in plan (`routing::display`).

use super::{R, Session, Value, absent, bad, json, only, within};
use crate::routing::display::{RiseDrop, RoutingSettings};

pub(super) fn routing_settings(s: &mut Session, p: &Value) -> R {
    const C: &str = "routing_settings";
    if !p.is_object() {
        return Err(bad(C, "params must be an object"));
    }
    only(C, p, &["rise_drop", "gap", "symbol", "reset"])?;
    let mut now = if p.get("reset") == Some(&Value::Bool(true)) { RoutingSettings::default() } else { s.model.routing_settings };
    if !absent(p.get("rise_drop")) {
        now.rise_drop = serde_json::from_value::<RiseDrop>(p["rise_drop"].clone())
            .map_err(|_| bad(C, "`rise_drop` is standard (a dot where a run rises, a cross where it drops), outline or none"))?;
    }
    let (lo, hi) = crate::routing::display::PAPER_RANGE;
    if !absent(p.get("gap")) {
        now.gap = within(C, p, "gap", now.gap, lo, hi)?;
    }
    if !absent(p.get("symbol")) {
        now.symbol = within(C, p, "symbol", now.symbol, lo, hi)?;
    }
    now.check().map_err(|e| bad(C, e))?;
    if now != s.model.routing_settings {
        s.model_mut().routing_settings = now;
    }
    Ok(json!(now))
}
