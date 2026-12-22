//! The clash commands: `clash` and `clash_export`.

use serde_json::{Value, json};

use crate::clash::{Component, check};
use crate::commands::{bad, only};
use crate::engine::Session;
use crate::ids::Guid;
use crate::view3d::{add, dot, mul, sub};

pub(crate) fn command(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "clash";
    only(c, p, &["a", "b", "links", "exclude"])?;
    let q = serde_json::from_value(p.clone()).map_err(|e| bad(c, e))?;
    let report = check(&s.model, q).map_err(|e| bad(c, e))?;
    serde_json::to_value(report).map_err(|e| bad(c, e))
}

/// Export one topic per clash without creating project views.
pub(crate) fn export(s: &mut Session, p: &Value) -> Result<Value, String> {
    use crate::export::formats::coordination::{Reference, Topic, Version, archive, uuid};
    use crate::view3d::{Camera, LENS};
    let c = "clash_export";
    only(c, p, &["a", "b", "links", "exclude", "path", "version"])?;
    let path = crate::commands::string(c, p, "path")?.ok_or_else(|| bad(c, "path is required"))?;
    if !std::path::Path::new(&path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("bcfzip") || ext.eq_ignore_ascii_case("bcf"))
    {
        return Err(bad(c, "the path must end in .bcfzip or .bcf"));
    }
    let version = crate::commands::string(c, p, "version")?.unwrap_or_else(|| "2.1".to_string());
    let version = Version::parse(&version).map_err(|e| bad(c, e))?;
    let mut arguments = p.clone();
    if let Some(obj) = arguments.as_object_mut() {
        obj.remove("path");
        obj.remove("version");
    }
    let q = serde_json::from_value(arguments).map_err(|e| bad(c, e))?;
    let report = check(&s.model, q).map_err(|e| bad(c, e))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let topics: Vec<_> = report
        .clashes
        .iter()
        .map(|h| {
            let a = &h.a;
            let b = &h.b;
            let selection = [a, b];
            // Hash stable source identities, independent of runtime IDs, sweep order or input side.
            let mut identity = selection.map(|e| (e.link.map(Guid::as_u128), e.guid.as_u128()));
            identity.sort_unstable();
            let guid = |salt: u8| {
                let mut value = u128::from(salt) + 0x6c62272e07bb014262b821756295c58d;
                for (link, source) in identity {
                    for byte in link.unwrap_or(0).to_le_bytes().into_iter().chain(source.to_le_bytes()) {
                        value = (value ^ u128::from(byte)).wrapping_mul(0x0000000001000000000000000000013b);
                    }
                }
                uuid((value & !((0xf << 76) | (3 << 62))) | (4 << 76) | (2 << 62))
            };
            let describe = |e: &Component| format!("{} {} ({})", e.category, e.guid, e.path.as_deref().unwrap_or("host project"));
            let extent = sub(h.bounds[1], h.bounds[0]);
            let distance = (2.0 * dot(extent, extent).sqrt()).max(1200.0);
            let direction = crate::view3d::unit([0.8, -1.0, 0.7]);
            Topic {
                guid: guid(1),
                viewpoint: guid(2),
                kind: "Clash",
                title: format!("{} {} / {} {}", a.category, a.id, b.category, b.id),
                description: format!(
                    "{} intersects {}. Largest closed-solid intersection: {:.1} mm3.",
                    describe(a),
                    describe(b),
                    h.volume_mm3,
                ),
                camera: Camera::at(add(h.at, mul(direction, distance)), h.at, LENS, 1000, 750),
                selected: selection
                    .into_iter()
                    .map(|e| Reference {
                        ifc: crate::ifc::compress(e.guid.as_u128()),
                        host: e.link.is_none(),
                        source: e.path.clone().zip(e.link),
                    })
                    .collect(),
                hidden: Vec::new(),
                snapshot: None,
            }
        })
        .collect();
    let bytes = archive(version, &topics, &crate::ifc::utc(now));
    crate::export::write_file(std::path::Path::new(&path), &bytes).map_err(|e| bad(c, e))?;
    Ok(json!({"path": path, "topics": topics.len(), "report": report}))
}
