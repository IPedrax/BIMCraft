# bimcraft-core-model

The model's foundations, split out of `bimcraft-core` (the plan and the remaining steps are in
[docs/build-features.md](../../docs/build-features.md)). `bimcraft-core` re-exports every module, so
`bimcraft_core::geom::P2` and the other paths do not change.

## Modules

- `categories`: category names made singular (`walls` → `wall`).
- `codec`: base64.
- `colour`: a colour as `#rrggbb` or `[r, g, b]`.
- `crs`: EPSG codes and names; WGS84 projections behind the `proj` feature.
- `geom`: plan points, rings, faces, `unit3`, box union and the file coordinate limit.
- `ids`: `Id`, `Guid`, `FIRST_ID`, `LINKED` and the SplitMix64 `mix`.
- `ifc_data`: `SpatialGuids`, `Origin`, the IFC GlobalId codec and property-set names.
- `params`: the capped `bad(cmd, reason)` error wording.
- `shared`: copy-on-write definitions (`Shared`, `Identity`).
- `skeleton`: the straight skeleton roofs by footprint are made from.
- `units`: units, display units, signs, rounding, `micron` and the sheet density.
- `world`: the offline world map.

## Rules

- This crate knows nothing of `Session`, commands, files, PDF/IFC/DXF or a UI.
- It does not depend on `bimcraft-core`, `bimcraft-core-render`, `bimcraft-core-engine` or
  `bimcraft-core-io`.
- `model`, the rest of the domain and the tests that use `Session` are still in `bimcraft-core`;
  moving them is `ТЗ-059.2`.
