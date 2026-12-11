"""Find MEP runs intersecting structural elements and select clashing MEP elements."""
__title__ = "MEP Penetration Check"

from typing import Annotated, Literal

import bimcraft as bc


def main(
    structure_category: Literal["wall", "floor", "beam", "column"] = "wall",
    mep_category: Literal["pipe", "duct", "cabletray"] = "pipe",
    min_overlap_mm3: Annotated[float, bc.Range(1.0, 1.0e9)] = 100.0,
    include_links: bool = False,
    export_bcf_path: str = "",
):
    """Detect geometric intersections between MEP runs and structural host elements.

    structure_category: host element category to test against
    mep_category: service run category to check for penetrations
    min_overlap_mm3: ignore incidental grazing overlaps below this volume (mm3)
    include_links: include one-level linked models when checking clashes
    export_bcf_path: optional .bcf or .bcfzip output path for clash viewpoints
    """
    report = bc.execute(
        "clash",
        {
            "a": [structure_category],
            "b": [mep_category],
            "links": bool(include_links),
        },
    )
    raw_clashes = report.get("clashes", [])
    hits = [c for c in raw_clashes if float(c.get("volume_mm3", 0.0)) >= float(min_overlap_mm3)]

    if not hits:
        return f"No {mep_category} vs {structure_category} intersections >= {min_overlap_mm3:.1f} mm3."

    mep_ids = sorted({int(c["b"]["id"]) for c in hits if isinstance(c.get("b"), dict) and "id" in c["b"]})
    if mep_ids:
        bc.select(mep_ids)

    for idx, hit in enumerate(hits, start=1):
        a = hit["a"]
        b = hit["b"]
        at = hit.get("at", [0.0, 0.0, 0.0])
        vol = float(hit.get("volume_mm3", 0.0))
        print(
            f"[{idx}] {a['category']} {a['id']} <-> {b['category']} {b['id']} "
            f"@ ({at[0]:.1f}, {at[1]:.1f}, {at[2]:.1f}) mm, overlap={vol:.1f} mm3"
        )

    bcf_note = ""
    if export_bcf_path.strip():
        out = bc.execute(
            "clash_export",
            {
                "a": [structure_category],
                "b": [mep_category],
                "links": bool(include_links),
                "path": export_bcf_path.strip(),
                "version": "2.1",
            },
        )
        bcf_note = f"; exported {out.get('topics', len(raw_clashes))} BCF topics to {export_bcf_path.strip()}"

    return (
        f"Found {len(hits)} {mep_category}/{structure_category} intersections "
        f"(selected {len(mep_ids)} MEP elements){bcf_note}."
    )
