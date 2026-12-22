# Title block families: the plan

**Goal, in plain words.** A title block becomes a family, as in Revit. You open it in the Family Editor on a sheet of paper
of a chosen size and orientation, draw lines, regions and text on it, put in pictures and a CAD drawing, nest generic
annotation symbols, and place **labels** that show the sheet's and the project's information. Load it into a project, pick
it for a sheet, and the sheet takes its paper size from it, named or custom, and fills its labels in. A sheet has no size
of its own any more. It replaced the old title block (`titleblock.rs`, the View > Title Blocks dialog, both gone); reading
one from a DXF or DWG comes back with stage 6.

This file is the plan for the work and the record of what Revit does and what BIMCraft does now. Each stage below is a
pull request of its own on `main`.

## How Revit does it

Only Revit's behaviour is described here, from its public help and forums. Nothing is taken from Autodesk's templates,
families or help text.

- **A family of the Title Blocks category.** File > New > Title Block offers one template per paper size, and *New Size*
  for any other. The Family Editor opens one view, the sheet at 1:1. The template draws the paper's edge as ordinary lines.
- **The sheet's size belongs to the title block.** A Revit sheet has no size of its own. *Sheet Width* and *Sheet Height*
  are title block parameters, read-only in the project, and a type can carry its own size, so one family can have an A1
  type and an A3 type. A sheet with no title block has no size, and printing picks a paper.
- **What you draw on it.** Detail lines in the category's line subcategories (Wide, Medium, Fine), filled and masking
  regions, text, **labels**, nested **generic annotation** symbols, imported **images** (BMP, JPEG, PNG, TIFF), an imported
  **CAD** drawing (Insert > Import CAD, often exploded), and a **revision schedule** dragged onto it.
- **Labels.** A label is not text. Its *Edit Label* dialog lists the parameters it can show: the sheet's own (Sheet Number,
  Sheet Name, Drawn By, Checked By, Designed By, Approved By, Sheet Issue Date, Current Revision and its date, description
  and issuer, Scale), the Project Information (Project Name, Number, Address, Status, Issue Date, Client Name, Organization
  Name and Description, Author, Building Name), the title block's own family parameters, and shared parameters that the
  project binds to Sheets or Project Information. One label can show several parameters on one line or several. Each one
  has a prefix, a suffix, a sample value (what the Family Editor shows) and a line break. The label's type sets its font,
  size, width factor, bold and underline. A label has a box width it wraps in, and horizontal and vertical alignment.
- **Visibility.** A Yes/No parameter can switch any line, region, text, label or nested symbol on or off, so one family
  serves several layouts (an approval stamp shown or hidden). An image can't take one directly; it is nested in a generic
  annotation family that can.
- **In the project.** Load Family brings it in. A new sheet asks for a title block type, or *None*. The title block is an
  element on the sheet: it can be selected, its type swapped in the Type Selector, and its instance parameters edited in
  Properties. The sheet's parameters are edited on the sheet; the labels read them. Reloading the family updates every
  sheet that uses it.
- **From a CAD drawing.** Export the old title block from the CAD program, open a title block template, Import CAD, explode
  or keep it, delete the placeholder texts and put labels in their place.

## What BIMCraft had before

Stages 1, 2 and 8 replaced what this section describes; it stays as the record of where the work started.

### Title blocks (`titleblock.rs`, `title_starters.rs`, `crates/ui-egui/src/titleblocks.rs`, all removed)

- A `TitleBlock` is a **stamp in the bottom right corner**, `width` × `height` mm, not the whole sheet. The border and the
  folding marks are drawn by the technical standard, unless `template_border` says the stamp draws its own.
- It holds `lines` (with pens and colours), solid `fills`, `logos` (pictures of the project's), `texts` and `fields`. A text
  may say `{KEY}`. A key is an automatic field (`AUTO`: PROJECT, SHEET_NAME, SHEET_NUMBER, SCALE, PAPER, DATE,
  SHEET_INDEX, SHEET_COUNT, REVISION and the Project Information keys) or a field the title block defines, with `scope`
  `sheet` (`Sheet::fields`) or `project` (`Model::title_values`).
- `sizes` lists the papers it is for. A sheet that names no title block takes the first one that lists its paper, then
  the technical standard's (the Ukrainian ДСТУ form 3), then the built-in box. `drawing_area` bounds where views are
  placed.
- It is made by the `title_block` command, from a `starter` (ISO 7200, ASME Y14.1, NBR 16752), or **read from a DXF or DWG**
  (`from_dxf`: lines, arcs, circles and polylines become lines, solid hatches fills, texts texts, ATTRIBs fields). It is
  kept as a favorite, and edited in View > Title Blocks (TB), whose preview is the editor.
- A sheet has its own `size` (ISO, ANSI, ARCH, Super B or custom) and `orientation`, from drop-downs in Properties.

### Annotation families (`family/annotation.rs`, [annotation families](areas/annotation-families.md))

- A family of category `annotation` draws `symbols` in paper millimetres: `line`, `arc`, `fill` (filled or masking),
  `text` and `dot`. It is placed by `annotation` on a sheet or a flat view, and in the desktop with the Component tool.
- The Family Editor's Annotate tab has Line, Arc, Text, **Label**, Dot, Filled Region and Masking Region, with snaps, grips,
  and Move, Copy, Rotate and Mirror.
- **Not there yet:** a symbol can't be a picture or an imported CAD drawing; an annotation family doesn't draw the
  annotation families nested in it (`annotation::marks` reads only `symbols`; `nested_marks` is for model families'
  plan marks); a text can't read the sheet's or the project's information (the write-up lists "sheet fields in labels" as
  a later stage).

## Labels today: what works and what doesn't

Checked on `main` at `48cc95101`.

**What works.** In the core a label is a `text` symbol whose value names a family parameter, `{C1}`. Placed on a sheet, it
shows the instance's value, else the family's default. A test project, an annotation family with an instance text
parameter placed twice on A101, once with `C1` set, exports to PNG with `HELLO` and `LABEL WORKS` in the boxes. The Family
Editor's Properties says in red when a label names a parameter the family doesn't have.

**Why it looks broken in the desktop:**

1. **Label is only Text with braces.** The Label button places a text whose value is `{` + the family's first parameter +
   `}`. A new Generic Annotation family has only `Width` and `Height`, two lengths, so the new label shows `100`, a number
   that looks like plain text. To make a real label, you have to make a text parameter in Family Types and then type
   `{Name}` into the Text field yourself.
2. **No Edit Label dialog.** There is no list of parameters to pick from, no prefix, suffix, sample value or break, and no
   way to make a parameter from the label.
3. **A label and a text are one kind.** Both are saved as `text`, so once placed, nothing tells them apart. The editor
   can't offer label-only properties, and a plain text with a `{` in it becomes a label by accident.
4. **No sheet or project parameters.** `annotation::check` refuses a name that isn't a family parameter. So a label can't
   show the sheet number, the sheet name or the project's name, which is what a title block needs. Only `TitleBlock`'s
   `{KEY}` texts can, and that is a different mechanism.
5. **Values are typed as JSON.** A label shows a number with three decimals, trailing zeros cut. It ignores the project's
   units, so a length label shows raw millimetres.

**Open pull requests.** None of the open PRs adds labels or title block families. Related:

- **#790** (family subcategories and named line patterns in Object Styles): a family's own line subcategories with pens.
  Title block lines need exactly that (Wide, Medium, Fine Lines), and this plan builds on it.
- **#789** (drafting views): adds an Annotation Symbol tool to place annotation families. It is separate from this work but
  touches the same `annotation` drawing.
- **#774** (model lines in families): no overlap with 2D symbols.
- Earlier merged work this builds on: #304 (title blocks of the project's own), #361 (drawing area and border), #600
  (Generic Annotation families), #733 (annotation families as heads), #740 (the Ukrainian form 3 title block), #743 (sheet
  size and orientation drop-downs).

## The design

### 1. A family category: `title_block`

`Category::TitleBlock`, named **Title Blocks**. It is two-dimensional, as `annotation` is, and is drawn by the same code
(`family/annotation.rs`'s marks), always at paper scale (`scale_with_view` doesn't apply). It is placed only as a sheet's
title block, never with `annotation`, and never nests into a model family.

- **Paper.** Each type has `Sheet Width` and `Sheet Height`, length type parameters, edited in Family Types as any
  family's (decided in review of stage 1: no Sheet Size or Orientation, no size dialog). This is the only place a paper
  size is set: a sheet has none of its own (section 6). A label can show them. One family can hold an A1 type, an A3 type
  and a 900 × 400 type, as in Revit. Family Types' **New Type** with a new width and height is Revit's *New Size*. Custom sizes keep today's
  limits (`MIN_PAPER` to `MAX_PAPER`, 100 to 1219.2 mm a side), which the sheet's raster at 5 px/mm needs. A longer roll
  is a later step that renders the sheet in tiles.
- **Origin.** The paper's bottom-left corner is the family's 0,0, so the family covers the whole sheet, border included,
  as Revit's do. Today's stamp in the corner becomes a family whose border and box are its own lines.
- **Drawing area.** The type's optional `Drawing Area`, two corners in paper mm, as `TitleBlock::drawing_area` is now.
  The editor shows it as a dashed rectangle with grips, and automatic view placement uses it.
- **Folding marks.** A family option, `Folding Marks: by standard | none`. The standard's marks still print by default,
  because they depend on the paper and the standard, not on the design.

### 2. Labels: parts on a text

A label is a `text` symbol with `parts` (decided while building stage 3: a new symbol kind would make a build of today
refuse the family, so it would need a FORMAT bump). The `family` command gives a label its `value` as the `{Parameter}`
text of its parts, which a build from before parts letters the same, so no FORMAT bump is needed. A `text` with parts is
a label and one without is a text, so the two are told apart. The Family Editor opens an older `{…}` text as the parts
that say the same (`Label::parts_of`):

```json
{"text": {"at": [12, 8], "text_type": "Title 3.5", "wrap": 60, "align": "left", "valign": "bottom",
          "value": "Sheet {SHEET_NUMBER} by {Drawn By}",
          "parts": [{"parameter": "SHEET_NUMBER", "prefix": "Sheet ", "suffix": "", "sample": "A101", "break": false},
                    {"parameter": "Drawn By", "prefix": "by ", "sample": "AB"}]}}
```

- **What a part can name**, checked by `Family::check` and the project's `Model::check`:
  - a parameter of the family (instance or type);
  - a **sheet parameter**: the automatic keys of today (`SHEET_NUMBER`, `SHEET_NAME`, `SCALE`, `PAPER`, `SHEET_INDEX`,
    `SHEET_COUNT`, `REVISION`, `DATE`), plus new built-in sheet fields as Revit has them: `DRAWN_BY`, `CHECKED_BY`,
    `DESIGNED_BY`, `APPROVED_BY`, `SHEET_ISSUE_DATE`, `SHEET_WIDTH`, `SHEET_HEIGHT`, and the current revision's date,
    description and issuer;
  - a **project information** parameter (`project_info`: `PROJECT`, `CLIENT`, `PROJECT_NUMBER`, …);
  - a **project parameter** bound to Sheets or to Project Information (`parameters.rs`), by its GUID, as Revit's shared
    parameters are.
- **Formatting.** A part's value is formatted by its kind and the project's units (`Units::length`, `Units::area`), not
  as raw JSON. A missing value shows nothing in the project, and the `sample` (or `{Name}`) in the Family Editor.
- **Type.** A label uses one of the project's text types (font, size, width factor, bold, underline, as notes do), or
  the family's stroke lettering when it names none, as `text` does now.
- **In an annotation family** a label may name only the family's parameters; sheet and project parameters are for title
  block families. Heads (`headings.rs`) keep reading their parameter links.

The **Edit Label** dialog in the Family Editor: the category's parameters on the left (Sheet, Project Information, the
family's own, the project's parameters for Sheets), the label's parts on the right with Prefix, Suffix, Sample Value and
Break, buttons to add, remove and reorder, and **New Parameter** that makes a family parameter. It opens when a label is
placed and on a double-click of one. Properties shows the label's type, width, alignment and Edit Label….

### 3. Pictures in families

A new symbol kind, `image`: a picture placed with its bottom-left corner at `at`, `width` × `height` mm, under the
lines and text, with a `visible` parameter like every symbol (Revit can't do this; we can).

- A family carries its pictures: `Family::images`, PNG or JPEG bytes by their hash, capped at 8 pictures and the size
  `Model::images` allows. Loading the family adds them to `Model::images` once, by hash, as a favorite's logos come in.
  A `.bimf` file holds them, so a family is complete on its own.
- Insert > Image in the Family Editor (PNG, JPEG) places one 30 mm wide, with corner grips (`image_grips.rs` already does
  this for sheets).

### 4. Nested generic annotations

`family/annotation.rs` draws the `nested_instances` of an annotation or title block family that are annotation families,
turned and moved by their placement, their values from the instance's bindings (`instance_exprs`), as `nested_marks` does
for plan marks. Insert > Load Family and the **Symbol** tool place one. Its parameters can be bound to the host's, so a
title block's `Show Stamp` reaches a nested stamp.

### 5. CAD in a title block family

Insert > Import CAD in the Family Editor reads a DXF or DWG at full size on paper (units as today), and brings it in
**exploded** into symbols:

- lines, arcs, circles and polylines become `line` and `arc` symbols, with the pen nearest their weight as the family
  subcategory of that weight (Wide, Medium, Thin Lines; #790), and their colour;
- solid hatches become `fill` symbols, rings and holes kept;
- texts become `text` symbols, with font, size, angle, alignment and width factor;
- an ATTRIB becomes a **label** with a new family parameter of its tag (instance, text, its value the default), as
  `from_dxf` makes fields now;
- a text that says exactly a known value (the project's name, `A101`) is not guessed at. **Make Label** on any text turns
  it into a label and opens Edit Label, as Make Field does in today's dialog.

This is `titleblock::from_dxf`, rewritten to make symbols instead of a `TitleBlock`. Its tests move with it. Keeping a CAD
drawing as one linked object inside a family (Revit's unexploded import) is left out: it would need families that hold
CAD files, and exploding is what users do with a title block anyway.

### 6. The sheet

Decided: Revit's way, entirely. **A sheet's paper is its title block type's**, and the sheet's own `size` and
`orientation` go away.

- `Sheet::title_block` names a family and a type (`{family, type}`, library entries by GUID in a file), or `none`.
- `Sheet::paper` reads the type's Sheet Width and Sheet Height. Picking another type in Properties' Type Selector changes the
  paper. Properties' Size and Orientation drop-downs (#743) are removed; Sheet Width and Height show read-only under the
  title block.
- **The built-in box becomes a family.** Every new project, and every project migrated, holds a **Default Title Block**
  family. It is made in code from the active technical standard: the border, the folding marks' room and the built-in box
  drawn as lines, labels for the project, sheet name, number and scale. It has a type for each named paper, A3 landscape
  first. The standard's margins and box size come from `standards.rs`, as the built-in box's do now. `Model::check`'s
  rule that a paper must hold the standard's title box (`SheetMargins::least_paper`) becomes a rule of that family's
  types, not of every sheet.
- **A sheet with no title block** (`none`) has no paper, as in Revit. Its page is the box round what is on it, plus the
  standard's margin, for the canvas, PNG and PDF. Automatic view placement puts the first view at the origin and the rest
  beside it.
- **New Sheet** asks for a title block type, or None, as Revit's dialog does. The `sheet` command takes `title_block`
  (`"Family : Type"` or `{family, type}`). Its `size` and `orientation` stay as a shortcut for scripts and agents: they pick
  the type of the sheet's title block family with that paper, and make it (a duplicate of the first type, Revit's New
  Size) when the family has none. Its reply says the type it used.
- The sheet's own fields (`Sheet::fields`) hold the title block's instance parameters and the new built-in sheet fields
  (Drawn By…). Properties lists them under **Title Block** when the sheet is picked, and under the title block when it is
  picked on the paper (it becomes pickable, as Revit's is, but can't be moved).
- `sheet::draw` draws the family's marks at the paper's origin in place of `titleblock::draw`. Labels are filled by a
  successor of `titleblock::values`, which gets the new keys and the project parameters.
- Revision schedules on title blocks are a later step, after the schedule element can be nested.

### 7. Replacing the old title block

- **FORMAT bump and `Model::migrate`.** Every `Model::title_blocks` entry becomes a title block family of the same name
  with one type per paper it listed (or one A3 type when it listed none, the papers of the sheets that name it otherwise).
  The stamp's lines, fills, texts and logos move to the stamp's place in the bottom-right corner of each paper, inside
  the standard's margins; the standard's border becomes lines; `{KEY}` texts become labels; `fields` of scope `sheet`
  become instance parameters (their values stay in `Sheet::fields`), and of scope `project` become parameters bound to
  Project Information (their values stay in `Model::title_values`). `template_border` decides whether the border is drawn
  as lines. Each sheet's own `size` and `orientation` become the type of its title block family with that paper, made when
  there is none. A sheet on the built-in box moves to the Default Title Block's type. Then the fields are dropped from
  `Sheet`. Sheets keep looking the same: a test compares each sheet's PNG before and after the migration.
- **Starters** (`title_starters.rs`) make families, named as now, one type for each paper of the starter's range. The
  Ukrainian standard owns a title block family in place of its `TitleBlock`.
- **Favorites** keep title blocks as families (`favorite {kind: "family"}`); a favorites file with `title_blocks` is
  read into families when it opens.
- **Commands.** `title_block` stays for agents and scripts as a short way to make a title block family (`starter`, `path`
  for a DXF, `sizes`), and says in its reply which family it made. `family {category: "title_block"}` makes one in full.
  `title_values` stays.
- **The desktop.** View > Title Blocks (TB) is replaced by File > New > Family > **Title Block**, which asks for the size and
  orientation, and the Project Browser's **Families > Title Blocks** (Edit, Reload, Type Properties). `titleblocks.rs` is
  removed once nothing needs it.

## Stages, each its own pull request

Each stage keeps `main` working and is tested through commands (and egui_kittest for the window). The order puts what
every later stage needs first.

1. **Title block family category and paper.** `Category::TitleBlock`, Sheet Width and Sheet Height type parameters,
   `Drawing Area` and folding marks; File > New > Family > Title Block; the editor's
   canvas the paper at 1:1 with its edge as a non-printing outline; a new family starts with the active standard's border
   and a box drawn as lines. Nothing in the project uses it yet. *Done: `family/title_block.rs`; the canvas to-do below is
   done with it. Changed in review: no size dialog and no Sheet Size or Orientation; a type's paper is its Sheet Width and
   Sheet Height, length type parameters edited in Family Types (Revit's own), a new family one type of the standard's
   paper; the paper's edges reference planes held by labelled dimensions, snapped and dimensioned to.*
2. **Sheets use a title block family, and the old title block goes** (changed in review, 2026-12-10: stages 2 and 7
   together, the old title block dropped entirely rather than kept beside the new one).
   - A sheet's title block is a title block family placed on it (an `Annotation` element, as Revit's is a family instance
     on the sheet), at the paper's origin, one a sheet at most; it can't be moved, turned or mirrored. The sheet's paper is
     its type's Sheet Width and Sheet Height; a sheet with none keeps its own `size` and `orientation`.
   - View > Title Block (TB) opens **Select Title Block**: the project's title block types, and None; OK places the one
     picked on the open sheet, in place of the one it has. New Sheet asks the same. Properties' Type Selector changes it.
   - `title_block {sheet, type}` places it (`"Family: Type"`, or `none` to take it off); `sheet {title_block, size,
     orientation}` places one as it makes the sheet, the type with that paper, made (Revit's New Size) when the family has
     none. A project with no title block family gets the **Default Title Block**, made from the standard (stage 1's
     starter) with labels in its box.
   - Labels read the sheet: a title block family's built-in parameters (Revit's category parameters: Sheet Number, Sheet
     Name, Scale, Project Name, Client Name, Current Revision, …) are worked out from the sheet and the project's
     information where it is drawn.
   - **Project parameters for Sheets and Title Blocks.** Two new categories, `sheet` and `titleblock`. A title block
     family's parameter of the same name as one of them is that parameter: for Title Blocks, its value is the placed title
     block's, for Sheets the sheet's (Properties of the sheet), and for Project Information the project's; its label
     shows it.
   - **Gone:** `Model::title_blocks` and `title_values`, a sheet's `title_block` name and `fields`, `titleblock.rs`'s
     drawing, the built-in title box drawn by `sheet.rs`, View > Title Blocks' dialog, the `title_values` command, and
     favorites of the old kind. FORMAT 22: `Model::migrate` turns each old title block into a family of that name (lines,
     fills and texts as symbols, `{KEY}` as labels, sheet fields as instance parameters, project fields as parameters with
     the project's value; logos wait for pictures in families, stage 4), and each sheet's title block into one placed on it.
     A DXF read by `title_block {path}` and the starters (`title_starters.rs`, the Ukrainian standard's) become families the
     same way.
3. **Labels.** In two parts:
   - **3a, in its own PR:** a label's parts, Edit Label, New Parameter, and `{…}` texts opened as labels in annotation
     families. This fixes problems 1 to 3 under *Labels today*.
   - **3b, after stage 2:** sheet, project information and project parameter sources, formatting by units, and the new
     built-in sheet fields. This fixes problems 4 and 5.
4. **Pictures in families.** The `image` symbol, `Family::images`, Insert > Image, grips, `.bimf` round trip.
5. **Nested generic annotations.** Drawing nested annotation families in 2D, Load Family and the Symbol tool in the
   editor, parameter bindings.
6. **CAD into a title block family.** `from_dxf` makes symbols and labels; Insert > Import CAD in the Family Editor; Make
   Label; `title_block {path}` makes a family.
7. **Replace the old title block:** done in stage 2, by review.
8. **Sheet types, and no built-in title block** (2026-12-14, a breaking change, in FORMAT 22). A sheet is of a **sheet type**
   (`Types::sheet`), whose type setting is its title block (`Family: Type`, or none: `No Title Block`), so the sheet's
   paper: a sheet has no `size` or `orientation`, and one with none is on the standard's paper. Changing a sheet type's
   title block swaps it on every sheet of it; New Sheet and TB pick a sheet type (or a title block, which makes one).
   `sheet` is a category for project parameters, instance or type (the sheet type's). Every sheet has the built-in
   instance parameters Sheet Number, Sheet Name, Created By, Approved By, Revision, Date and Scale Override, and Scale, worked
   out from its views (one scale, or "As indicated"; schedules and legends left out) unless Scale Override says; schedules
   list them and title block labels letter them. **Gone:** the Default Title Block, the starters (ISO 7200, ASME Y14.1, NBR
   16752), the Ukrainian standard's title block, `title_block {name, starter, path}` and the migration of FORMAT 21's title
   blocks, which are left out. The template (`title_block::starter`) is an empty sheet with a drawing area 10 mm in. Edit
   Label lists, under Project Parameters, the sheet's or the project information's parameters, by two radio buttons. A
   FORMAT 22 file opens with a sheet type for each title block its sheets have. A basic title block family to load is
   still to come.

**Done in stage 1, found along the way:** the Family Editor's canvas for an annotation family is framed and lettered as a building
plan. It shows the four elevation marks, and `family::views::Staged::fitted` zooms out until they fit, down to 5% of the
paper frame. The reference planes' names are lettered at a scale set once from that frame (`DENSITY / fitted.scale`), so
they grow with every zoom. Paper-sized text looks tiny next to them. Stage 1 fixes it for every annotation family, not only
title blocks: no elevation marks, the view fitted to the paper (and the sheet's edge for a title block), and the planes'
names a fixed size on screen, as in Revit.

Stage 3 doesn't need 1 and 2 for the annotation family part, so it can start in parallel; its title block sources land
after stage 2.

### Rebasing

`main` moves many times a day. Each stage branches from the previous one, and is rebased onto `main` when the one before
it lands (`git rebase --onto origin/main <previous-stage-tip> <stage>`). `cargo i18n update` runs after every rebase,
since the catalogs' line numbers shift. If #790 hasn't landed before stage 6, its pens map to the project's line styles
by weight, and switch to subcategories once it does.

## Tests

- **Core, through `Session::execute`:** a title block family made, saved, loaded and placed; a sheet's paper following
  its type, a custom size and a portrait type, and refused sizes; `sheet {size}` picking or making the type of that paper;
  a sheet with none as big as what is on it; the Default Title Block for each standard; each label source filled (sheet, project information, project parameter, family
  parameter) with prefix, suffix and break; a label naming a parameter nothing has, refused with the names there are;
  images carried and merged by hash; a nested annotation drawn and hidden by a Yes/No; a DXF read into symbols and labels.
- **Pixels:** each sheet's PNG the same before and after migration, for the built-in starters, a DXF-read title block,
  the Ukrainian form 3 and a block with logos.
- **Hostile input:** `hostile_params_never_panic_or_break_the_model` gets payloads for the new keys; caps on parts per
  label, pictures per family, picture size, symbols per family.
- **Desktop (egui_kittest):** New > Title Block with a size; drawing a label and picking a parameter in Edit Label;
  Insert > Image; Import CAD; Load into Project and a sheet showing it; the Type Selector swapping A1 for A3.
- **Looking at the result:** the sheet in the three looks, and the PDF.

## Open questions

- **Label values in other languages.** Built-in labels (`Sheet`, `Scale`) in a starter go through the project's language
  now; a label's prefix and suffix are the user's text and stay as typed.
- **Revision schedule on a title block.** It needs a schedule that a family can hold; left for after stage 7.
