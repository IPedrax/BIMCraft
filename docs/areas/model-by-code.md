# Model by Code

A family's form may be made by code instead of a sketch: Create > Model by Code in the family editor, or the
`model_by_code` command for an agent. The code reads the family's own parameters, so a form beyond what Extrusion,
Blend, Revolve, Sweep and Swept Blend can draw (a panelled door leaf, a stair stringer of any profile, a light fitting) still
flexes with the family's types and instances. The intended way of working: make the family's parameters (Width, Height,
Frame Material, Glazed, …) in Family Types, then have an agent write the form from them.

The language is [Rhai](https://rhai.rs): small, like JavaScript and Rust, pure Rust (MIT OR Apache-2.0) and made to be
embedded with limits. A script can't read or write files, see the clock, load modules or `eval`.

## The form

A form's `code` (`Form::code`, `family.rs`) is its shape; a form holds a `sketch`, a `mesh` or `code`, one of them
(`Family::check`). Its `kind()` is `FormKind::Code`, named "Model by Code". It has no host, ends, axis, twist, top, sweep
or paint (`forms::check_kind` refuses them): it stands where its code puts it, in the family's own axes (x along the
component, y to its left, z up from its base; a door's or a window's wall runs along x). So Move, Rotate, Mirror, Align and
Edit Work Plane don't move it (`Stays::Code`); its code does. What every form has, it has: Visible (a formula),
Visibility Settings (F8), Material, Solid/Void, the cuts a void makes (`cuts`, `cut_by`, `uncut_by`, `joined_by`), and Temporary
Hide/Isolate and Hide in View in the editor.

Each build of the family runs the code once per type or component, with that type's or component's values
(`Family::run_code`, `Family::code_pieces`):

- A form is **solids** (closed and turned outward, each edge shared by two triangles) or **one or two surfaces**, never both.
  A surface is flat and open: a cutout person or plant, which sections cut as a line, with no fill.
- Each solid is a piece of its own, of the material it names (`.material("Oak")` or a material parameter: `.material(p.Frame_Material)`
  or `.material("Frame Material")`), else of the form's. A void's solids are joined into one, which cuts as one; a void
  can't be surfaces.
- The kernel's budget holds: 100,000 triangles in the form and 20,000 an operand of a boolean (`csg.rs`); round shapes have the
  segments the view's fineness asks for, as other forms' curves do.

A shape that isn't closed, a profile that crosses itself, a size of 0 or a number that isn't one is refused where the code
makes it, with its line and column (`line 4, column 9: …`). The type it fails for is named, and nothing changes.

## Parameters in the code

`p` holds the family's parameters, worked out (formulas, the type's values, the instance's) for what is being built:

| Parameter's kind | In the code |
|---|---|
| Length, Angle (degrees), Number, Area, Volume, Slope, … | a float (`f64`) |
| Integer | an int (`i64`) |
| Yes/No | a bool |
| Material, Text, URL, a choice | text (a material parameter gives the material's name) |

`p.Width` reads one; `p["Rough Width"]` reads any name, and a name with spaces may also be written with `_`
(`p.Rough_Width`) where the family has no parameter of that very name. `p` reads the same inside a function (`fn leaf(w) { … p.Height … }`),
and a script can't define its own `p`. A name the family hasn't is an error that lists the names it has. A hosted family's
code reads `Wall Thickness` too.

The family keeps up with the code: renaming a parameter rewrites every reading of it (`code::renamed`: `p.Width` becomes
`p.Leaf_Width`, or `p["Leaf Width"]`), outside comments and text; deleting a parameter the code reads is refused, naming the
form and the line; Family::check names a reading of a parameter the family hasn't, even on a line no type runs
(`validate.rs`, `unknown_in_code`). Reading a parameter isn't a formula's link: Family Types doesn't grey it.

## The language card

What the params doc of `model_by_code` says, which an agent reads. Lengths are millimetres, angles degrees.

- **The result** is the last line, with no `;`: a solid, a surface or a list of them (`[a, b, c]`, nested lists taken apart).
- **Kept shapes.** A run over the same values of what the code read before gives what it made then (`family/code.rs`, `Shelf`,
  bounded): types that differ only in what the code doesn't read, an article number, cost one run. So read only what shapes it.
- **Profiles** (2D, u and v): `rect(w, h)` from (0, 0); `rect(x0, y0, x1, y1)`; `circle(r)` or `circle(x, y, r)`;
  `rounded_rect(w, h, r)`; `polygon([[x, y], …])` (three points or more, not crossing itself); `arc(cx, cy, r, from, to)`
  gives the points of an arc as a list, to build a polygon with (`polygon(pts + arc(…))`); `profile.hole(other)`;
  `.move(du, dv)`, `.rotate(deg)`, `.scale(f)` or `.scale(fu, fv)`, `.mirror_x()`, `.mirror_y()`.
- **Solids**: `box(x, y, z)` from the origin to (x, y, z); `cylinder(r, h)` and `cone(r1, r2, h)` on the origin, up z;
  `sphere(r)` round the origin; `extrude(profile, h)` or `extrude(profile, from, to)`: the profile on xy, up z;
  `revolve(profile)` or `revolve(profile, deg)`: the profile on xz (u along x, v up z, all on one side of the z axis), turned
  round z; `loft(bottom, top, h)`: one outline each, the bottom at z 0, the top at h; `sweep(profile, [[x, y, z], …])`: the
  profile square to the path at its start (u to the right looking along it, v up; +y where it starts straight up), mitred at
  bends, closed when its last point is its first; `mesh([[x, y, z], …], [[i, j, k, …], …])`: faces by their points' numbers
  from 0, each counter-clockwise seen from outside, every edge shared by two faces, else refused.
- **Booleans**: `a + b` joins, `a - b` cuts b out of a, `a & b` keeps what both fill, `join([a, b, c])`. The result keeps
  `a`'s material. Nothing left is an error.
- **Moving** (solids and surfaces): `.move(x, y, z)`, `.rotate_x(deg)`, `.rotate_y(deg)`, `.rotate_z(deg)` (right-handed,
  round the origin; a quarter turn is exact), `.scale(f)` or `.scale(x, y, z)`, `.mirror_x()`, `.mirror_y()`, `.mirror_z()`
  (across the plane through the origin; a mirrored solid stays turned outward), `.material(name)`. Every call makes a new
  shape: `let b = a.move(…)` leaves `a` where it was.
- **Reading a shape**: `.volume` (mm³) and `.triangles`, for `print`.
- **Surfaces**: `surface(profile)`: the profile flat on xz (u along x, v up z), facing -y.
- **Numbers**: ints and floats mix, but `7 / 2` is 3 (write `7.0 / 2`); `sind`, `cosd` and `tand` take degrees (Rhai's own
  `sin`, `cos` and `tan` take radians); `PI()`, `sqrt`, `abs`, `floor`, `min`, `max`.
- **The rest of Rhai**: `let`, `const`, `if`/`else` (no `?:`), `for i in 0..n`, `while`, `loop`, `fn f(x) { … }`, arrays
  and `push`, `print(x)` (returned by `model_by_code` as `printed`, and shown under the code window's Save).

An example, a glazed door leaf:

```rhai
let w = p.Width;
let h = p.Height;
let t = 40;
let leaf = box(w, t, h) - box(w - 200, t, h - 300).move(100, 0, 200);
let parts = [leaf.material(p.Leaf_Material)];
if p.Glazed {
    parts.push(box(w - 200, 8, h - 300).move(100, (t - 8) / 2, 200).material("Glass"));
}
parts
```

## Limits

A script is hostile like any input (the root rules). `family/code.rs` and `family/code/api.rs` hold it to:

- 256 KiB of code; 20 million operations; calls 48 deep (a recursion that doesn't end stops there); expressions 64 deep;
  text of 64 KiB, lists of 200,000 items and maps of 10,000 (Rhai measures a list again each time it grows, so one built by
  `push` slows past tens of thousands); 4 million triangles made in all, booleans' operands included; 20 seconds; 200 lines of
  `print`.
- Every number a shape takes is checked (finite, within `MAX_COORD`); a point that lands past where a model may go is refused.
- The script runs on a thread of its own with a stack of 256 MiB, so deep code fails as an error, never as an overflow of the
  caller's stack; a panic inside the engine is caught there and said as an error.
- The same values make the same triangles, every time: no clock and no randomness.

`family_code_tests.rs` checks each limit ends in an error, and `hostile_params_never_panic_or_break_the_model` sweeps
`model_by_code`.

## The command

`model_by_code {family, form?, code?, material?, void?, dry_run?}`: without `form`, a new form of `code`; with it (an id or
a GUID), that Model by Code form's `code`, `material` or `void` changed. Every type is built first, and the reply says what
each makes: `{type, solids | surfaces, triangles, volume | area, materials: {name: mm³ | mm²}, bounds, reads, printed}`. A
failure for any type refuses the change, naming the type and the line; `dry_run` builds and changes nothing. The `family`
command edits a code form too (`{"name": …, "form": {"guid": …, "code": …}}`), as any other form.

## How agents make a family

Model by Code is the way an agent makes a family, and every place an agent reads says so: the MCP server's instructions
(`INSTRUCTIONS`, `apps/bimcraft-cli/src/mcp.rs`), the Assistant's system prompt (`SYSTEM`, `crates/assistant/src/lib.rs`),
the params docs of `family` and `model_by_code`, and the catalog's search (`model_by_code`'s keywords and phrases, and its
Russian keywords in `translations/ru.json`, so "make a family" or "создать семейство" finds it). The recipe: `family {name,
category, parameters, types}`, then `model_by_code {family, code, dry_run: true}` until every type builds as meant, then
without `dry_run`, then `component {family, type, at}`. Drawing sketched forms one by one, as a person does, is slower for an
agent and has no dry run. The capability evals (`catalog/evals.rs`) and a test of each prompt keep it so. The wiki's
Components and Families page has the recipe with a worked example.

## The code window

Create > Forms > Model by Code (its icon a box with `{#}` on its face; Void Forms > Void Model by Code for a void) opens the
code window on a new form, its code a box from the family's first three lengths (`code::starter`). Edit Code (the form's
Mode panel, its Properties' Constraints, a double click on it, the browser's Edit) opens it on a form's code.

The window (`editor/code_window.rs`) floats beside the view and leaves it free (orbit, select, change the type previewed):
the code with its lines numbered and coloured, the family's parameters as buttons that put their reading in where the
cursor is, Save and Close. Save builds every type with the code: refused, the draft is as it was and the error is said in
red under the code, its line's number red in the margin; built, the form is in the view (one step of the history) and the
window says what each type makes and what the code printed. Close asks before it drops code that isn't saved.

## Files and other programs

The code is saved with the form (FORMAT 22, `model.rs`) and read back as written. In a project a component of a code family
is drawn, cut, scheduled and exported as any other component: its pieces are triangles, as every form's are.

Follow-ups, each its own change:

- **Cut patterns.** No family form fills its section with its material's cut pattern yet (sections fill a cut component's
  solids plain). A code form's solids are closed and of one material each, so when that lands they take it as the others do.
- **IFC.** A form is written as an `IfcTriangulatedFaceSet` that says it is closed (or, closed and beside exact solids, as an
  `IfcFacetedBrep`: [IFC exchange](ifc-exchange.md#family-forms-from-their-recipe)); a code form's surfaces are open, and
  should say so (`Closed .F.`).
- **The editor.** No completion, folding or search in the code window yet.
