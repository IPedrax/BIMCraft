//! What the hostile sweep gives `connection`; its own tests are `tests/connections.rs`.

use serde_json::{Value, json};

use crate::engine::Session;

fn made(s: &mut Session, cmd: &str, p: Value) -> u64 {
    let r = s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    r["id"].as_u64().or_else(|| r["ids"][0].as_u64()).unwrap()
}

/// What the hostile sweep gives `connection`: its real keys, on members it can join, with values it can't take.
pub(crate) fn sweep_payloads(base: &mut Session) -> Vec<(&'static str, Value)> {
    let column = made(base, "structural_column", json!({"at": [60000, 60000], "type": "HEA 200", "height": 3200}));
    let beam = made(base, "beam", json!({"points": [[60000, 60000], [65000, 60000]], "type": "IPE 300", "offset": 3000}));
    let girder = made(base, "beam", json!({"points": [[65000, 57000], [65000, 63000]], "type": "IPE 400", "offset": 3000}));
    let tab = made(base, "connection", json!({"kind": "shear_tab", "member": beam, "support": girder}));
    let mut out = vec![
        ("connection", json!({"kind": "clip_angles", "member": beam, "support": column})),
        ("connection", json!({"kind": "clip_angles", "member": beam, "support": column, "gap": 1e300})),
        ("connection", json!({"kind": "seat", "member": beam, "support": column, "gap": -1})),
        ("connection", json!({"kind": "base_plate", "member": column, "support": null})),
        ("connection", json!({"kind": "cap_plate", "member": column, "end": "base"})),
        ("connection", json!({"type": "", "member": tab, "support": tab})),
        ("modify", json!({"id": tab, "member": column})),
        ("modify", json!({"id": tab, "gap": 499})),
        ("modify", json!({"id": tab, "support": tab})),
        ("modify", json!({"id": beam, "type": "IPE 100"})),
        ("delete", json!({"ids": [girder]})),
    ];
    for key in ["thickness", "leg", "width", "depth", "overhang", "bolt", "pitch", "edge", "embed", "rows", "columns"] {
        for v in [json!(0), json!(-1), json!(1e-9), json!(5000), json!(1e300), json!("x"), Value::Null] {
            out.push(("type", json!({"category": "connection", "name": "Shear Tab", key: v})));
            out.push(("type", json!({"category": "connection", "name": "New", "kind": "seat", key: v})));
        }
    }
    out
}
