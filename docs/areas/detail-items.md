# Detail items

A family of category `detail_item` is a detail item, as Revit's detail components are: two-dimensional, as an
[annotation family](annotation-families.md) is, but its millimetres are the model's. A block drawn 38 × 140 mm is
38 × 140 mm in the building, so it is half as big on paper at 1 : 20 as at 1 : 10, where a Generic Annotation keeps its
paper size. Use a detail item for a thing in the building the model doesn't show (blocking, flashing, a bolt, a brick
course in section), and a Generic Annotation for a mark that explains the drawing (a north arrow, a section head).

## The family

A detail item family is drawn with what an annotation family has: `line`, `arc`, `fill` (a filled or a masking region,
of the project's filled region types), `text`, labels and `dot` symbols, its own text types, line styles and fill types.
`Family::check` refuses forms, connectors and the component options on it, as on an annotation family. It has no
`scale_with_view` (refused, with the reason): `Family::paper_scale` is false for it, `Family::space` is `model`, and
`Category::is_symbol` (a Generic Annotation or a detail item) is what is placed as an `Annotation` element.
`text_upright` and `text_rotates` are its options too.

```text
family {"name":"Blocking","category":"detail_item",
        "parameters":[{"name":"Width","kind":"length","value":38.1},{"name":"Depth","kind":"length","value":139.7}],
        "types":{"2x6":{}},
        "symbols":[{"line":[[0,0],["Width",0],["Width","Depth"],[0,"Depth"],[0,0]]},
                   {"line":[[0,0],["Width","Depth"]]},{"line":[["Width",0],[0,"Depth"]]}]}
```

## Placing one

`detail_component {family, type?, view, at, angle?, mirrored?, params?}` is Revit's Detail Component: it places a
type in a level's plan, a plan view, a ceiling plan, a section, an elevation or a callout, never on a sheet and never in
3D. `at` is in the view's own terms, as an annotation's. The instance is an `Annotation` element (`model::Annotation`),
so `modify`, `move`, `rotate`, `mirror`, `delete`, copy and paste and detail groups treat it as they treat a symbol.
`annotation` refuses a detail item and points at `detail_component`; `detail_component` refuses a Generic Annotation.
`Model::check` refuses a detail item on a sheet however it would get there. `elements` says `detail_item: true`, and
its `size_model` is its size at any scale. A family with instances placed doesn't switch between `detail_item` and
`annotation` (`family` says how many are placed), since what stands would change from the building's size to the
paper's.

It is drawn in the model's line weights, as an annotation family that doesn't grow with the view is. Visibility/Graphics
and view filters know it as **Detail Items** (`graphics::DETAIL_ITEM`, `detailitem`; `detail items` is read as it too), apart from the Generic
Annotations (`graphics::category_of`), so a view can hide or halftone its detail items alone. It is left out of the
3D view, IFC and glTF, as annotation is.

## Line-based

A detail item family with the `line_based` option (`family {options: {line_based: true}}`, a detail item's alone) is
placed as Revit's line-based detail components are, by two points: `detail_component {…, at, end}`. It has an instance
length parameter `Length`, which the option adds where the family has none (304.8 mm) and `Family::check` keeps an
instance length with no formula; its value is the distance from `at` to `end`, worked out wherever the family reads
its instance's values (`Annotation::given`) and never stored. Its origin is the start and its +x runs to the end, so
its linework stretches by formulas over `Length` (`["Length", 0]`); constraints on its lines are a later slice. Its
direction is its line's (`Annotation::turn`), so it takes no `angle`.

`Model::check` holds an `end` exactly on a line-based one's instances, at least 1 mm from `at`
(`model::MIN_DETAIL_LENGTH`), with no `angle` and no `Length` in `params`. `modify {id, at?, end?}` moves either end;
`move`, `rotate`, `mirror`, copy, paste and detail groups carry both (`commands::transform`). `elements` gives its
`end`, its `length` and `line_based: true`, and every instance's `values`. Scale (RE) doesn't take detail items yet,
point-based or line-based.

Detail groups hold detail items of either kind, as Revit's do; a Generic Annotation stays out of them
(`groups::kind_of`).

## Draw order

As Revit's Arrange panel, `arrange {ids, to: front|back|forward|backward}` sets the order a view's detail elements draw in:
detail items, detail lines (insulation and revision clouds too), filled and masking regions, repeating details and
detail groups (`draw_order.rs`). A detail group has one place, where its members draw (regions first, then the rest by
id); a member has none of its own, and `arrange` on one says to arrange its group. They all draw over the model, and text, tags, dimensions and Generic Annotation draw over them, outside
the order. A masking region in front hides the detail elements under it, as it hides the model; sent back, it hides
them no more. `front` and `back` move the selection to the top or the bottom, keeping its own order; `forward` and
`backward` move it one step, past the next element up or down, whether or not the two overlap (Revit's rule for a step is
still to be checked).

Each of them keeps an `order`, left out of a file at 0. A view none of whose detail elements has an order draws as it
always has: its regions first, then the rest by id. `arrange` numbers the view's whole stack below 0, the lowest at minus
the count, so what is placed afterwards, at 0, comes in on top, as a new detail element does in Revit; a copy and a paste
come in at 0 too, on top (Revit's rule for a copy is still to be checked). `modify {order}` sets an order by hand, within
±1,000,000. A Generic Annotation has none (`Model::check`), nor does anything on a sheet yet. A plan that has an
order is drawn again whole after an edit, since what an edit reaches through the order isn't near it in the plan.

On the desktop, a selection of one view's detail elements shows an **Arrange** panel on its Modify tab: Bring to Front
(Bring Forward in its list) and Send to Back (Send Backward in its list), and the right-click menu has the four.

Left for later: the draw order inside a family, which is the order of its `symbols`.

## On the desktop

- **File > New > Family > Detail Items** opens its plan, a foot-square canvas (`Width` × `Height`, 304.8 mm) in the
  model's millimetres. Family Category and Parameters shows Text Rotation and no Scale with View.
- **Annotate > Detail > Detail Component** is the Component tool on a detail item's type: the one picked before, else
  the project's first; with none loaded the status bar says how to make one. A click in a plan, a section or an
  elevation places it (`placing_detail_item`; in a section or an elevation, `vertical_tools` in `section/tools.rs`); the
  3D view says where it goes instead.
- **File > New > Family > Detail Item line based** opens a line-based one: an instance `Length` (304.8 mm) and a
  `Depth` (38.1 mm) to draw against. Family Category and Parameters shows Line Based, greyed: the template decides it,
  as Revit's does.
- Placing a line-based type takes two clicks, its start and its end, with the item stretched between the start and the
  cursor and its length beside it (`detail_start`). Selected, it has a grip at each end; a drag moves that end
  (`modify {at}` or `{end}`) and the other stays, in a plan and in a section or an elevation alike
  (`detail_item_grips`). Properties shows its `Length`, greyed, and the Inspector counts it as Detail Items.
- A family whose items are placed can't switch between point-based and line-based: loading it, or `family` with
  `line_based`, is refused with what to do (delete the placed items, or make a new family from the other template).
- The Project Browser lists the families under **Families > Detail Items**.

## Not yet

These are the later slices of the plan, each its own pull request:

- Constraints on a detail item's lines (labelled dimensions, EQ, Align and padlocks), shared with profile families'.
- A line-based detail item's Chain on the Options Bar, as the Detail Line tool has (to check in Revit), and its
  linework locked to its end planes rather than drawn by formulas over `Length`.
- Scale (RE) of detail items.
- A repeating detail that repeats a detail item.
- Detail Items schedules and Detail Item Tags.
- Detail items nested in model families (seen in parallel views) and in profile families (seen where a sweep is cut).
- Drafting views (upstream #789) take them once that lands.
- Sheets and legends: Revit may allow a detail component on a sheet or in a legend, drawn 1:1; that is still to be
  checked in Revit. Until then BimCraft keeps them off sheets, its own rule rather than a copy of Revit's.
