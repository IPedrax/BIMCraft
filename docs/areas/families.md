# Families, forms, materials and textures

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.

A family (`Model::families`, `family.rs`) is parameters, types that set them and forms in its own axes: x along a
component's angle, y to its left, z up from its base; a form is a profile drawn on one of its reference planes or a reference
line's plane (its `host`, below) and swept along that plane's normal, its sizes numbers or formulas, or triangles as a file
brings them. A component places a type;
`Model::component_pieces` are its forms where it stands. Plans draw them from above, a form's edges hidden under a higher
form of the same component. A section cuts the forms of a family whose category is built into the building (`Category::cut`:
door, window, casework, generic, equipment, rack, pipe fittings and accessories), poché in their own shape where its plane passes
through them (`view3d::slice`: each triangle crossed, the crossings joined by place into loops, since `csg` leaves an edge split on
one side and not the other, and a loop inside another a hole); furniture, fixtures, devices and light fittings it shows beyond
the line and never cuts, as Revit does. The section's work holds no component's triangles: it makes those of a component it
cuts when the line's plane crosses its box, as it does a round run's. The
3D view takes a form's triangles that share an edge and turn under 20° there as one curved surface, so a curve draws no
edge between its facets (`view3d::facets`) and shades smoothly across them, each corner lit by the angle-weighted mean of
its own surface's normals there, so a crease keeps its step (`corner_normals`); IFC writes each form as a closed face set,
triangles turned out, and reads one family per family name the file gives.

A form is swept, or with an `axis` turned about it (`family::revolve`: `from` to `to` degrees, 32 steps to a turn, the profile to
one side of the axis); a `void` cuts the solid forms listed before it by default (`csg::subtract`: convex polygons in binary space
partitions, built and walked with a worklist rather than recursion and bounded by a `Meter`, so a hostile shape ends in an error;
a cut piece keeps its uncut outline in plan). For extrusion forms on parallel planes, a void that reaches across both caps
and fits inside the solid's profile gives the extrusion a profile hole. Every void whose bounds reach the solid must qualify,
and the holes must stay clear of all the profile boundaries and each other. When these checks or the closed mesh cannot be
completed, the mesh kernel subtracts the voids in form order. An ignored `geo_bench` test measures family builds with mesh
subtraction and profile holes. A family of category `door` or `window` is hosted: its `Width` and `Height` (English
names, whatever the project's language) size the wall's opening, `Sill Height` is a window's default sill, its forms are drawn in
the opening's axes (x along the wall from the middle of the opening, y across it from the wall's middle plane and + toward its
exterior, z up from the sill) and its formulas read `Wall Thickness`; its `symbols` also draw in plan (a door's swing), or in
elevation on an upright plane ([below](#symbolic-lines-in-elevation)). Its `connectors` say what an electrical device draws ([structure and MEP](structure-and-mep.md)); a family file keeps them. An
`Opening` holds a `family`, or none (one of the project's own types): `Model::opening_dims` gives its size either way
(`opening_type` returns it by value), its flips are mirrors (`opening_local`; which it has, [flip arrows](#flip-arrows)), and `Element::family()` is the one way to ask what
family a component or an opening is of. A section cuts a family opening's forms where its line passes through them.

Door and window dimensions can reference their host wall's Exterior and Interior faces. In family coordinates the faces
sit at the insertion origin's y plus and minus half the wall thickness. Host voids cut across that same interval. A lining
locked to a face follows its actual wall. An offset keeps the side on which the witness was drawn in the standard
200 mm wall. For example, a plane drawn at y = 80 mm sits 20 mm inside Exterior. It moves to y = 30 mm in a 100 mm
wall and y = 130 mm in a 300 mm wall. An EQ chain referencing a host face keeps the drawn order of all its witnesses
as the wall thickness changes. For a chain of three equal intervals between Exterior and Interior, each interval is
one third of the wall thickness. A window whose `Sill Height` formula measures the span between the faces uses the
thickness of its chosen wall during preview and placement.
A facing flip carries it to the opposite physical face. A hand flip leaves it on the same face. The faces are fixed references
for alignment and linear dimensions. Families continue to use their planes and reference line faces as work planes.

The existing plane witness syntax stores Exterior as `{"plane":"9e3c0a10-1f0b-4d8c-8a5e-0000000000a4"}`.
The Interior GUID ends in `0000000000a5`. A user plane with either GUID keeps precedence. An older reader reports
an unsupported dimension in `left_out` and omits it when saving.

A hosted `family` query with `{"name":"Lined Door","solve":"A","wall_thickness":300}` reports numeric `from` and `to`
values for the solved form ends, including ends driven by formulas. The family definition keeps its expressions. The
query also reports each available face's GUID, name and y in `host_faces`. At an insertion origin of y = 0, the two faces are at
+150 and −150 mm. Omitting `wall_thickness` uses 200 mm.

A hosted family's voids cut its wall as Revit's do (`Family::host_voids`): a void that reaches into the wall (its `Wall
Thickness` about the opening's middle plane), wherever it is listed, is the opening's shape in the wall in place of the
rectangle of its `Width` and `Height`, unless its `cuts` says otherwise (F10d, below); a family with no such void cuts the
rectangle as before. `Model::opening_voids_local` gives them in the family's axes with the opening's flips, `Model::opening_voids` where it
stands. The wall's prisms leave such an opening out (`walls::prisms_in`; `prisms_rect_in` keeps every rectangle) and
`view3d::wall_solids` takes each prism a void reaches as triangles less it (`csg::subtract`), a `Solid::Mesh` a section cuts
(`cut: true`), so the 3D view and sections show an arch as an arch and a void deeper than the wall goes right through it;
should cutting fail, every opening cuts its rectangle. A straight wall is cut across halfway between openings with voids
first (`walls::between_voids`), so each void meets its own stretch of wall and the cost of a wall grows with its openings, not
with their square: a long wall of arched windows stays within what one wall's cuts may cost. On a straight wall the flat faces keep their planes across the cut
and adjoining prisms. A long triangle edge can meet several shorter ones after subtraction without drawing a seam in
elevation or shaded 3D. `view3d::layered` keeps those planes when splitting the piece into the wall type's layers (each
the piece within its two boundaries in plan, `walls::layer_lines`), and a section's lines between layers follow the cut round
the void. A plan clears the void's slice at its cut plane (`render::level_slice`) within the wall's faces, its edges across the
wall the jambs; whether the opening is drawn at all is still its rectangle's height. IFC writes the voids as the
`IfcOpeningElement`'s body, closed face sets placed at the opening's middle as its forms are, in place of the extruded
rectangle. A plan draws a family opening's forms the cut plane passes through as it cuts them (`view3d::level_slice`: a frame
extruded across the wall, its jambs), each edge of a void's cut from one face of the wall to the other a jamb. A void's size may read an instance parameter (a depth in its `from` and `to`), so each opening cuts its own.
A family's host-cutting voids also give its values an `Opening Area`, mm² (`Family::host_void_area`; m² in a schedule):
each straight extrusion's volume over its sweep, as its profile measures. An arched void reports the arch, not its
bounding rectangle. A door's or a window's family with no such void gets the rectangle of its `Width` and `Height`
instead, and a door or a window of a project type gets that in its values too (`element_json`); a generic family with no
host-cutting void, or whose void is a blend or a sweep, has none. It is worked out with the values, not stored as a
parameter, so a changed type or instance changes it. `Width` and `Height` are the names a hosted family is sized by
(`Model::opening_dims`): renaming them is not supported, and would leave the opening itself without a size.
Neither is new in a file, so nothing takes a FORMAT step: an older build reads the family and cuts the rectangle. Below the cut
plane (F10b), a plan sees the family's forms from it, in projection, as walls below the cut are drawn: each form's outline there
(its triangles clipped at the cut and laid flat, an edge drawn where one side of it is covered and the other not, so the
triangles a cut leaves along a face draw nothing between them), less what the cut covers (the forms' cut rings, and the wall
cut round the opening) and what a form reaching higher covers, in the category's projection pen, lighter than the cut's; an
edge the cut's line runs along already is left to it (`render::below_cut`). So a frame across the wall shows its lower rail
between its cut jambs, and a sill board outside the wall its edge; nothing above the cut is drawn. A family's plan is the
project's drawing of its scratch model, so it shows the same. Past `MAX_BELOW` triangles, each form's outline stands for it.

F10d, part of FORMAT 18: a void's `cuts` (`family::Cuts`): `both` (left out of the file) cuts the solid forms listed before it that it
reaches and, in a door's or a window's family, the wall wherever it reaches into it, whatever its place in the list; `host`
the wall alone, never the family's forms (the opening's void round its frame, which it would otherwise cut away: Revit's
Uncut Geometry, as one setting); `forms` the forms alone, leaving the wall to the rest (a sash's light, as the Casement
Window's starter has its two). Before `cuts`, a void cut the wall only if it cut none of the solid forms listed before it, by
their boxes, so the order mattered: a void had to be put first. `Family::check` refuses `cuts` on a solid; the "cuts
nothing" warning reads it (a void of `host` in a generic family cuts nothing); a work plane-based family's face voids follow
the same rule as a door's wall: a `both` or a `host` void whatever it overlaps and wherever it is listed, never a `forms`
one (`Family::face_voids`). In the family document, a void's Properties
(Identity Data) has Cuts (Forms and Host, Host, Forms) in a door's or a window's family.
`Model::migrate` takes a file of 17 to 18 (`Family::pin_cuts`): each void of a door's or a window's family that the old rule didn't cut the wall with, though it reaches into
it (it overlapped a solid listed before it in any of the family's types), says `forms`, so it cuts what it did; one that cut
the wall cut none of the forms, and reads as it did. The old rule was only ever in unreleased builds of the Family Editor:
17 never cut a wall with a family's void, only with the opening's rectangle. Its limit: one `cuts` is a
void's for every type, and the old rule decided type by type. Where the types differ (a Window whose `Shift` puts its void
over its sill in one type and clear of it in another), or an instance parameter moves the void onto a solid or off it, the
union wins: overlapping in any type, as the type's values and the instance parameters' defaults have it, the void says
`forms` for all of them, so a type whose void was clear and cut the wall cuts it no more and keeps the opening's rectangle,
as 17 drew it (`host_void_tests`' Shift window). Pick `both` or `host` on that void to cut the wall again. A build
that reads up to 17 would leave `cuts` out and cut the wall with a `host` void listed after its frame no more. A family file
carries no FORMAT, so it is read as 18 reads it.

### Cut and Join family forms

Open **Modify → Geometry** in an ordinary family document. **Cut Geometry** (`GU`) takes the target form first and its cutter
second. Pick a solid in a plan, elevation, or 3D view, or pick a form by its row in the browser's **Forms** list. Use the list
to pick a void cutter. **Uncut Geometry** removes a cut or exempts a solid from a void that cuts it by order.

**Join Geometry** (`JO`) takes two solids. The second cuts the first where they overlap, keeping its material there.
**Switch Join Order** reverses which solid cuts. **Unjoin Geometry** removes the relation. Each completed pair is one undo
step, and the tool stays active for another pair. Escape clears the first pick, then exits the tool.

File format 22 stores the relationships as form GUIDs in `cut_by`, `uncut_by`, and `joined_by`. Families with no lists
retain their original behavior. By default a void with `cuts` set to `forms` or `both` cuts the solids listed before it. A void
with `cuts` set to `host` or `both` can cut its host. Readers through 21 refuse the file. Earlier readers of FORMAT 22 report the new keys as left out.
Saving in those builds discards the explicit relationships and keeps only the order rule.

`family::cutting` validates the relationships, resolves cutter order with `Family::cutters`, and cleans references after
deletion or reordering. The family builder keeps a cutter's original geometry, so cuts made to that cutter do not alter
its effect on other forms. The desktop's `editor::cutting` handles paired picks and the editor's undo history.

An uncut or unjoin that removes a face also removes its paint. Undo restores both. Copying both forms carries the
paint over to the new forms and their sketch lines. A copied solid can keep paint on a cut from an existing void
if the same void and face still cut the copy.

How a door or a window opens is its family's `operation` (`model::Operation`: swing, double-swing, sliding, double-sliding,
folding, fixed, sectional, roller), or for one of the project's own types the type's (`OpeningType::operation`); none, a door swings. IFC writes
it as the door's `OperationType` (`Operation::ifc_door`, its side from `flip_hand`: `SLIDING_TO_RIGHT`) and a window's
`PartitioningType` (two leaves, `DOUBLE_PANEL_VERTICAL`); the import reads a door's back, or its `IfcDoorType`'s (IFC4) or
`IfcDoorStyle`'s (IFC2x3), onto the type it makes. Schedules have it as the `Operation` field, in the project's language. A
window's panel operation (`IfcWindowPanelProperties`, a sliding sash) needs an `IfcWindowType`, which the export doesn't write yet.
The Family Editor's Operation selector uses the same choices; changing the operation preserves authored forms and symbols.
Sectional and roller are a door's: `Model::check` refuses them on a window type and `Family::check` on a window family, and the
selector offers a window family neither.
Project-owned sectional door types generate roughly 600 mm closed panels, jamb guides and overhead tracks; roller types generate
a closed curtain, guides and a 450 mm coil box (`doors.rs`). These reuse `opening_local`'s pieces for 3D, sections and IFC; plans draw
cut equipment solid and overhead equipment dashed, including it in Zoom to Fit. The equipment follows Facing Flip; Hand Flip keeps
its mirrored faces outward. Quantities and the wall cut remain the clear opening size, excluding the equipment. IFC4 writes a sectional
operation as `USERDEFINED` with `UserDefinedOperationType` `SECTIONAL` on both the door and its type; a roller is `ROLLINGUP`.
The import reads both, including type fallback, and recovers the equipment's facing from its body. Native format 18 and old-file defaults
are unchanged: unknown operation enum variants are refused by older readers, rather than being left out and interpreted as swing.
What BIMCraft has no element for comes in from IFC as a component of a generic family that remembers the class it came in as
(`Family::ifc`, an `IfcClass`: `{"class": "IFCPLATE", "predefined": "CURTAIN_PANEL"}`): a covering that is no ceiling, a curtain
wall's panels and mullions, members that don't frame as a beam ([IFC import](ifc-import.md)), plates, duct fittings, terrain (`IfcGeographicElement`), a lift, anything the file builds
that has a body BIMCraft can read. The import reads it, after every element of BIMCraft's own, through the same path as
furniture (`import::ifc`'s `component`, families settled by `settle`): its predefined type is its own, else its type object's,
`NOTDEFINED` left out; its object type is remembered where it says what it is (the predefined type is `USERDEFINED`, or it isn't
the name the family and type take), so a family is one per name and class, and one of another class takes the name numbered on
(`Fin (2)`). Never generic: openings and the other features, virtual elements, annotations, spatial elements, grids, ports,
the structural analysis model (`import::NOT_GENERIC`), a part of an element that came in (a wall's or a roof's), and an
assembly (`IfcCurtainWall`, `IfcElementAssembly`) whose parts came in, which is left out and listed as such; one whose parts
have no body comes in itself. What stays out is listed by class, with what has no body BIMCraft can read said so, and the
`open` reply's `generic` counts what came in. The export (`Family::ifc` and `ifc/classes.rs`, IFC4's element classes as
`ci/ifc4_classes.py` reads them from the schema) writes a generic family's components as the class remembered, its attributes
after `Tag` as IFC4 lays them out (an element assembly's place ahead of its predefined type, a door's sizes), the predefined
type where IFC4's class takes it (else `.NOTDEFINED.`; nothing for a class with none, `IfcFlowSegment`), the object type
remembered else the `Family:Type` name, and a type object only where IFC4 has a `<CLASS>TYPE` that isn't abstract (none for a
`*StandardCase` or a flow terminal), with the predefined type but `USERDEFINED`, which a type object would have to name. A
class IFC4 doesn't have (IFC4X3's `IfcKerb`) goes out as a proxy, `USERDEFINED`, its object type the class. The `family`
command sets it (`ifc`, written in capitals, `null` to forget it) and `Family::check` refuses what IFC can't write: a class that
isn't `IFC` and capitals, a predefined type of anything but capitals, digits and `_`, an object type of more than a line. So
does a family of a category in `Category::SORTED` (mechanical and specialty equipment, columns, beams…), which goes out as its
category's class where it has none; a family of another category keeps what it remembers but goes out as its category says. An older BIMCraft leaves `ifc` out of
a project and opens it, its components going out as proxies, so the field took no `FORMAT` step.
A generic family is full at `family::MAX_FORMS` forms or `MAX_PLANES` less three planes. Then its types go on in a family of
the same name and class numbered on, `Bolt assembly (2)`, `(3)`, up to `import::MAX_NAMESAKES` (100); past that a product is
left out, saying so. A fastener whose file gives its size (Tekla's `Bolt Name` property) comes in in a family named with it,
`Bolt M20`, so a steel model's thousands of bolts fill families by size rather than one family in order.
A material's `texture` (`texture.rs`) is a pattern drawn in code or a picture of `Model::images` (a PNG, a JPEG or a WebP comes in, turned
upright as its camera says, and is kept as a PNG or a JPEG of at most 1024 px, its header checked before the decoder makes room for it), laid on a face at its `size` in mm by the
face's own axes (`view3d::basis`: across is level, up goes up it, east and north where it lies flat), sampled per pixel from the
depth buffer, in the 3D view alone, from a mip chain. A triangle carries a skin (`view3d::skin`): in its low 24 bits a texture id (one more than its material's place in the
library), in its high 8 its material's `transparency`; `Scene::new` resolves the textures. On a curved surface the picture is
rolled round the whole of it instead ([how a picture lies on a surface](materials.md#how-a-picture-lies-on-a-surface)). A material's `transparency` (percent,
0 to 100, 0 opaque and not written, the starter Glass 70) is how see-through the 3D view draws what is made of it, with no view
override: a layer's skin wins over its element's, paint gives a face its own, and a family-less window's glass takes the Glass
material's. IFC carries it in `IFCSURFACESTYLESHADING`'s second argument (0 opaque to 1 clear, `$` for opaque), read back from a
shading or a rendering. Only the nearest see-through surface is blended, so a glass wall's far face and stacked glass don't
accumulate; plans and sections ignore it. Paint (`paint.rs`) is `{face: material}` in an element's `params` under `Paint`, a reserved
name: a triangle's face is read from its winding, so every solid emits triangles turned out (`Solid::tris`, `prism`), and
`Image::face` says which face a pixel is on. Favorites (`favorites.rs`) are a file of the user's own (`default_path`:
`BIMCRAFT_FAVORITES`, else the configuration folder) with materials and their pictures, families and their materials, and title blocks and their logos' pictures; they change
a project only through the `favorite` command (`load` never overwrites without `replace`). The desktop's Family Editor
(`editor.rs`, `editor/document.rs`) opens every family in a document of its own, with a family ribbon,
docked Properties and Project Browser, and a 3D view: an adaptive family's modelling view and tools
([adaptive families](adaptive-families.md)), another's {3D}. Each document's views are tabs of the window's, after the
project's (`Sheet::Family`, `editor/tabs.rs`), titled "{family} - {view}" with the family's icon; any number of documents may be
open, each with its own draft, history (Undo on its tabs undoes its steps, never the project's), selection and tool, and the
project's tab shows the project's ribbon, Properties, Browser and tool again. A view the document goes to (its Project Browser,
Go To View) opens its tab; closing a tab that isn't the document's last only closes it. The last one, or Close Family (that
tab's ×), closes the document: with changes not loaded, "Save changes to {family}?" asks first (Load into Project and Close,
Close Without Loading, Cancel), and a nested family's document open over it closes first. File > New, Open and Close, and
quitting, ask about each document before the project's own question. Load into Project leaves the document open and clean;
Load into Project and Close goes back to the tab it was opened from. Edit Family on a family whose document is open, or opening
a file that is, brings that document forward: a family is never open twice. A new blank family is "Family1", "Family2" and so
on. A nested family's document (Edit Family in a family) reads Load into Family; it loads into the document it came from. A
family opened from the start page with no project behind it shows no project tabs until something is loaded into the blank
project. Family tabs neither float nor tile. On a family tab, Save (the Quick Access Toolbar's, File > Save Family, Ctrl+S) and
Save As (File > Save Family As…, Ctrl+Shift+S) are the document's, as Revit saves the active document: the project is never
saved from a family tab. Save writes to the document's file once it has one (opened from it, or saved to it once,
`FamilyDoc::path`) and asks otherwise; Save As always asks. Either leaves the document clean. Find (Ctrl+K) on a family tab lists the document's own commands
(Delete, Align and Aligned Dimension in a plan or an elevation, Temporary Hide/Isolate, Zoom to Fit in {3D}), the window's
(Properties, Project Browser, Keyboard Shortcuts) and the document's views, and runs them on the document
(`family_find_actions`); the project's tools are left out, so nothing changes the project out of sight. Properties show what is selected, as Revit's do: nothing
selected, the family's own (Identity Data, then Family Category and Parameters' Other group); a form, a symbol, a reference
plane or line, a dimension or a nested instance, its own. The forms and the plan symbols of a family that isn't adaptive are
listed in the Project Browser (Forms and Symbols, `family_browser`): a click selects one, and its right-click menu has Select,
Delete and, for a form, Move Up and Move Down (the list's order is what a void's "the forms listed above it" means) and Edit
Extrusion, Edit Blend and the like (a mesh from a file has no sketch, and so none). Symbols are listed by kind, not one by one,
since a family drawn from a CAD file has thousands of lines (`FamilyEditor::symbol_groups`): one entry for each line style (a
line's, an arc's or a curve's; none, Thin Lines), each region type (Masking Region apart), Text, Label and Dot, with how many it has
("Solid Line (22)"), folded until it is opened; an entry's right-click menu has Select All Instances. Forms are made on the Create tab (Extrusion,
Blend, Revolve, Sweep, Swept Blend, Void Forms), symbols on Annotate's Detail panel (Symbolic Line, the project's Detail Line in the plan: `editor/line_tool.rs`, as an
annotation family's Line; Text; Dot; Filled Region, sketched). A 2D family (an annotation family, a title block: `Category::is_paper`)
has no forms and no Annotate tab: its Create tab has its Detail panel in the Forms panel's place (`paper_detail_panel`: Line, Text,
Label, Dot, Filled Region, Masking Region). The Modify tab's Modify panel is two rows, as the project's: Align, Offset, the two
Mirrors, Split and Trim/Extend Single; then Move, Copy, Rotate, Scale, Array, Trim/Extend to Corner and Multiple, and Delete, each made selected so Properties show its rows, and Manage's Adaptive Component makes the family adaptive (Make Family Adaptive,
or Four-Point Panel for a ready-made one); Family Types and Family Category and Parameters open dialogs
(Apply, OK, and Cancel putting back what the dialog began from). Extrusion, Blend, Revolve, Sweep, Swept Blend and Void Forms
sketch forms (below). Each of the six has an icon of its own (`icons.rs`: a block rising, a square base under a
round top, a ring on its axis, a tube, a horn, a solid in dots), and a selected form's Properties are headed by its tool's
(`FormText::icon`); Model Text, Connector and Show have theirs too, and Reference Plane and Set the project's own tools'.
On a family's tabs a panel's name lists its tools only while some are out of sight (handed over or folded to make room): with
every tool on the ribbon it is painted, and no button (`ribbon::panel`, on a `family:` tab only; a project's panels keep theirs).
Undo and Redo are the document's own (`Draft`), and never undo the project.
Find/Replace, beside Text on Annotate's Detail panel (`editor/find_replace.rs`; the replacing is the core's `text::find::replaced`), works on the family's text: Find and Replace
with, Match case, Match whole word only; Find All selects the texts it is found in, Replace All replaces it in every one, the dialog's visit one step of the history. What a text names in braces (`{Width}`, a parameter) is
neither found nor changed. It has no key in a family yet (the project's FR is Filled Region); Find lists it.
Family Types is Revit's (`editor/types_dialog.rs`): Type name, a drop-down of the types with New Type (a name asked, the type
shown copied), Rename Type and Delete Type (refused for the last, saying why); Search parameters (by name, case aside); one table,
Parameter, Value, Formula and Lock, under the groups' headings in `Group::ALL`'s order (the Properties palette's), each folding.
A type parameter's Value is the type shown's own (else the family's), an instance parameter's, marked "(default)", the family's;
a value being typed stays as typed while the cursor is in it, and reads as the project writes a length once it is left (`Typing`);
a row a formula drives is greyed with what it comes to; words and reporting parameters take no formula. Apply and OK are refused,
with T9's words, while a parameter's formula doesn't read (`formula_refusal`). Lock (T21) locks every dimension the parameter
labels (their first segment's padlock), so a drag in a view can't change its value; it is greyed for a parameter that labels
no dimension or that a formula works out. Apply and OK are refused, as "Constraints are not satisfied" (*Dimensions and
constraints*), for a value a type's dimensions can't hold. Under the table: New and Edit Parameter (Parameter Properties: family or shared, picked from one of the project's
loaded dictionaries (*Dictionaries* in [parameters](parameters.md)) or from a file by path, a `.bimparams`, `.xlsx` or `.csv`
dictionary or a shared parameters `.txt`; a dictionary's parameter brings its name, kind and scope, and editing a shared
parameter opens on the loaded dictionary that holds its GUID; name, Type or Instance, reporting, kind, a family type's category, the group), Edit's rename walking the draft as
`Family::rename_parameter` does; Delete Parameter, the `family` command's `delete_parameter` on a private session holding the
draft, so it is refused with the command's reason while a formula or a form uses it; Move Up and Move Down within a group and
Ascending and Descending sorting each group, since `Family::parameters`' order is saved and is the order every list shows.
Lookup tables are not there, and a type catalog is loaded by a command (*Type catalogs*).
In Family Types, suggestions appear below the formula cell as you type. Parameter names that start with the typed text
come first, followed by other matches and functions. Matching ignores case. Parameters that would introduce a circular
reference are omitted. Use the arrow keys to select a suggestion and Enter or Tab to insert it, or click a suggestion.
A function leaves the caret inside its parentheses. A complete parameter name stays as typed unless you choose another
suggestion. Escape dismisses the suggestions while keeping the dialog open.
The editor keeps text drafts (`FormText`, `ParamText`, ...) and changes the project's family only when Load into Project
or Load into Project and Close runs a `family` command. Close Family discards the draft. Save Family and Add to Favorites
prepare a private `Session`, so saving never implicitly loads the draft into the project. The preview is a scratch
`Session` of its own; errors appear inside the document or its dialog. Connectors, reference planes and lines, form hosts,
parameter metadata and symbols remain in the draft even when their dedicated tools are not yet available.

A family document opens as Revit's does (`editor.rs`): File > New > Family… (`new_family_window`: the category picked, as Revit's
New Family picks a template, then `new_family`) and the start page's Families group, under Models, with New Family (the
categories dropped down) and Open Family…; File > Open > Family… and Open Family… (`open_family`, `open_family_file`) open a
family file, BIMCraft's own JSON as Save Family writes it and Load Family reads it (`read_family_file`), as a document that isn't
the project's: Load into Project loads it, asking first (Family Already Exists) when the project has a family of its name, and the
project is left as it is. The family document stands over a project, which the window always has: the blank one it starts with
when given no file, so a family opened from the start page needs nothing more; closed, it goes back to the start page
(`family_from_home`) unless the page was over a project or the family was loaded into the blank one. A file that isn't a family
opens nothing and says why. Edit Family (`edit_family`) is on the contextual tab's Mode panel, at its right end as Revit's (`mode_panel`): a family's instance
selected (the tab named for its family's category, Modify | Furniture), or a component being placed (Modify | Place Component,
beside Load Family, the family being placed); and on the right-click menu. In the project's Project Browser, every family
of `Model::families` is listed inside the group of its category (`Family::category`), never at the top level: hosted
window and door families share `Windows` and `Doors` with the system types of those categories, annotation families sit
under `Generic Annotation`, title blocks under `Title Blocks`, and the rest under their category names (`Furniture`,
`Casework`, `Plumbing Fixtures`, `Generic Components`, …). Each family row's right-click menu starts with Edit Family and
Save Family As… (before Rename and Delete Family): Edit Family opens the family's document, bringing forward the one
already open with its draft kept; Save Family As… writes the project's definition of the family, not a draft in an open
Family Editor, to a `.bimf` file picked in the save dialog, taking the snapshot when chosen and writing locally so the
project, its history, the active tab and open drafts stay as they were; system families and type rows have neither.
Manage has neither New Family nor Edit Family.

A form selected in the document (from the Project Browser's Forms, or by a click in a view; Escape, a click in the view on
nothing or Modify lets it go) shows its own Properties in place of the family's, as Revit's do for an Extrusion (`editor/extrusion.rs`):
Constraints (Extrusion End and Start in the project's units, each with `=`; a Blend's Second End and First End; a revolve's
End Angle and Start Angle; a Sweep's Path and Profile, a Swept Blend's Path, Profile 1 and Profile 2, each the sketch Edit Sweep
or Edit Swept Blend draws, by its count of lines; the Work Plane, read-only, named as `Planes::listed` names it), Graphics (Visible with `=`; Visibility/Graphics Overrides' Edit… opens F8's Visibility Settings, *Visibility Settings* below), Materials
and Finishes (Material with `=`) and Identity Data (Solid/Void). A value tied to a parameter or worked out by a formula is greyed. The
contextual tab, and the Options Bar, are named for its kind as Revit's (Modify | Extrusion, Modify | Blend, Modify | Revolve,
Modify | Sweep, Modify | Swept Blend, and Modify | Void Extrusion and so on; a mesh from a file, Modify | Form), with Delete and Edit Work Plane, which opens the Work Plane dialog for the form (T12, below); the Options Bar shows
Depth (End less Start: typed, Start stays and End moves; greyed while End is tied). Edits go to the draft and its history. Solid/Void
and Edit Work Plane run `family` (its `form` patch) and `edit_work_plane` on a private session holding the draft, as Save Family
does, and take the form back with the id and GUID it had: the form moves with the plane. Its shape is its sketch's: Edit
Extrusion and the like draw it again, and its dimensions flex it; Properties have no field of its corners. A symbol selected (from
the browser's Symbols) shows its rows (`symbol_properties`): Constraints (a line's or an arc's Work Plane and, on an upright one, Seen From; a line's points, as typed; an arc's, a text's or a dot's
centre, radius or height and angles, each with `=`; a text's words and alignment; a fill's boundary Line Style, Invisible lines by
default, and its Pattern, solid or one of the project's, or in an annotation family its Fill Type; its lines are Edit Boundary's), Graphics (Visible with `=`, its Subcategory, its Colour, By Category until
unticked, and Detail Levels' Edit…), on the contextual tab "Modify | Symbols" (Delete; a fill's Edit Boundary).
Annotate > Filled Region is sketch mode (`FormSketch::region`, `region_sketch`) on Ref. Level in a plan (the plan shown, unless
one is): the Draw panel's shapes, without Depth, Align, Dimension or Work Plane, since a symbol keeps no locks; Finish checks the
lines as a filled region's sketch (`sketch::solve`) and keeps the lines as they were drawn (an arc an arc, a circle a circle,
each with its id and GUID, a line not moved keeping its formulas: `family::sketch::kept`) as a new `fill` symbol's sketch,
selected, of the pattern (a component's) or Fill Type (an annotation's; Masking Region's `Masking`) Properties pick
while it is sketched (`FormSketch::region_type`), or to the one Edit Boundary sketched again, which keeps its pattern, colour and
the rest. Edit Boundary has the project's sketch mode's tools: the Draw panel in two rows (`draw::shape_rows`, which the
project's Draw panel and the Family Editor's Line tool share) and, with Modify, a box from nothing picking the sketch's lines
(`Sketch::in_screen_box`, the project's: from the left those wholly inside, from the right those it touches). A region moves
whole and has no grips: its shape changes by Edit Boundary, as a drafting region's does. Symbols draw in plan, or, on an upright plane, in elevation ([symbolic lines in elevation](#symbolic-lines-in-elevation)).

Groups and arrays of symbols are the project's (`family/groups.rs` in the core, `editor/groups.rs` in the window). Create
Group (GP, Modify's Create panel) makes the symbols selected one `Group`, named the next free "Group n", which names them by
GUID (a symbol without one is given one); a symbol is in one group at most. A click, a box or a press on one of a group's
symbols takes the whole group (`whole_groups`); the contextual tab is "Modify | Groups", with Edit Group and Ungroup (UG), and
Properties name it and rename its type. Groups of one name are one type: a Copy (or Ctrl+drag) of a whole group is another
of its name (`Copies::groups`), and Edit Group's Finish Edit Group makes every other of its name what the one edited now is,
each where it stands, moved, turned or mirrored (`Family::regroup`: the map from the first symbol's points to the other's,
found by matching their points). A selected group is framed as the project's, a dashed rectangle round its symbols and a
cross at its middle (`paint_group_controls`), and an arrayed one shows its array's controls: its items lit, a dashed line
through its first row (an arc round a radial array's centre), a dot at each item, the centre's cross and its count past the
last. Properties' Array group has its Number, Layout, Move To (2nd, Last, Last −1: `set_array_fit`, its reach or angle
scaled so every item stays where it stands for the type shown; a formula is multiplied), Select All Items (the group, its
items lit with it, since they are worked out, not elements) and Dissolve Array (each item another group of its name where it
stands). While a group is edited, its symbols are picked one by one, another group's not at all,
and what is drawn meanwhile joins it at Finish; Cancel Edit Group puts back the draft as it was. Ungroup leaves its symbols
plain; an array of it leaves its items as plain copies where the type shown draws them.

Modify > Array (AR) asks how in the project's dialog (`array::form`), with Linear, Radial and Matrix and every method, then
takes its clicks on the plan as the project's do (`array_layout`, the selection's copies drawn where they would stand and the
count beside the cursor). With Group and Associate the selection is grouped (or the group selected used) and kept as a
`GroupArray` of it: its first item is the group, the others are worked out wherever the family is drawn (`Family::arrayed`,
in `marks_metered` and `annotation::marks_indexed`, each copy under its symbol's index so a click on it picks the group),
never stored. So its Number (Properties' Array group, with the group selected) may be a parameter's name or a formula, Revit's
labelled array count, and each type draws its own count; `Family::check` refuses a count that comes to less than 1 or more
than `array::MAX_ITEMS` for any type. Without Group and Associate it makes plain copies. Deleting a group's symbols takes
them from it, and a group left empty goes with its array (`Family::prune_groups`). The `family` command takes `groups` and
`arrays`, each list replaced whole.

Forms, voids and nested instances repeat too (muntins, louvers, dentils, shelves, balusters): a `Group` may name `forms` and
`instances` instead of `symbols` (never both yet, and under a name no other group has), and its `GroupArray` lies in the plane
`host` names, Ref. Level when none, so the items go up as well as along, or turn round that plane's normal. `Fit::Between`
stands them evenly between the reach's ends with neither taken, counted from where the part is drawn, which is then no item
itself; and the count may be 0. `Family::repeats` works the items out once for a type, and each part is built once and moved
to each (`build_indexed`): a void of the same group is cut out of its form before the copies are made, one outside the group
cuts the form again at each item, and an arrayed void cuts at each of its places, a door's or a window's wall too. A family
holds at most `MAX_COPIES` (2,000) copies and `MAX_CUTS` (100,000) cuts so made. An item has no paint of its own: the part's
paint is on them all. A shared nested family's items are elements of their own in the project, each GUID made from the
instance's, the item's row and column and the element the family stands in, so a type of another count keeps those it still has.

A linear array's count may follow a spacing, center to center, in place of `count`: `Spacing::Most`, the fewest items that
stand no more than it apart, or `Spacing::Least`, the most that stand no less, worked out over the reach by `fit` each time
(`layout_from`), so another reach or fit keeps it. The formulas' `roundup` and `rounddown` take a number within a billionth of
a whole one as that one, as `=` does, so 48" over 16" in millimetres is 3; `<` and `>` are still exact. Between its ends, the
first item keeps the instance's GUID though it stands a space from where the instance is drawn.

In the window, Array on forms or nested instances takes its two points in a plan or an elevation, on that view's work plane
(`on_work_plane_of`), and always keeps the array. Its dialog adds Between (Ends left clear). Properties say Count By (Number,
Max Spacing, Min Spacing), the dialog's Method, and the Reach Across and Up of the plane, each a length or a formula, so
a type's width sets it; an array of one part has the part's own rows under a header, closed to begin with. Any item clicked, in a view or {3D}, selects the
group, whose reach is drawn from the part with a tick at each end (`paint_solid_controls`). A part standing where no item does
is shown as a ghost (`lit3d::drawn_apart`), and not at all while Preview Visibility is on. Ungroup is Remove Array there: the copies
go and the part stays where it is drawn. Left out so far: symbols and parts in one group, and an array along a path.

Sketch mode (Edit Extrusion, Finish and
Cancel Edit Mode, Create Extrusion's Depth while sketching) is F5's (below); its Visibility panel's Visibility Settings is F8's (below).

{3D} is drawn by the project's 3D view (`orbit.rs`, `editor/lit3d.rs`, `BimApp::family_3d`): the document owns an `Orbit`, whose
worker makes the scene and the card's mesh of a scratch model in which every solid form and every nested instance is placed as
a family of its own where the family is (`FamilyEditor::stage_3d`, staged again only when the draft, the type, Preview
Visibility, the Detail Level, Temporary Hide/Isolate or a void selected changes; a door's or a window's opening stays in its
wall with its solids hidden, its parts generic copies at the opening's frame, as the views' ghosts are). Its picture is the
card's or the processor's, as the project's is, and the card keeps the project's mesh parked beside it (`Gpu::hold_for`), so
neither is uploaded again when the other view shows. It is moved as the project's 3D view is: a primary drag orbits about the
point under the pointer, the middle button pans, Shift and the middle button orbit, the wheel zooms toward the point under the
cursor, the 3D mouse moves it, the triad turns it (or the view house, the project's ViewCube shaped as a little house, where the
user picks it in either's right-click menu: `view_house.rs`, a click on a side, an edge or a corner, a drag, Home, and the
menu's Zoom to Fit, Orient to View on the family's own plans and elevations and House Colors; [the desktop](desktop.md#the-view-house)),
and Zoom to Fit fits it; while
nothing has moved it, it fits itself again as its pane is resized. It shows what is selected as the project's 3D view does (T11):
a form, a void or a nested instance selected is tinted halfway in the selection's colour with its edges whole, through the
project's own tints, so what stands in front of it still hides it; a void, never seen, is drawn see-through while selected
(staged again when the selection changes). The form or nested instance under the pointer, picked in the picture on screen
(`Picker`, its element mapped back to its part), is lit in the hover colour, and a click selects it, a click on nothing letting
the selection go. A reference plane selected in a plan or an elevation, and Work Plane > Show, are laid over the picture as
marks depth tested as the project's work plane is (`view3d::PlaneMark`); a reference line selected, as a strip a few pixels wide.
The connectors' symbols, the sketch and its padlocks are drawn over it through the `Orbit`'s camera.

A family's connectors (#269) are elements of its document, as Revit's: Create > Connectors places a pipe, duct, cable tray, conduit, power, switch, data
or earthing one at the origin, selected; the browser lists them under Connectors, and a selected one's Properties type its name,
domain, flow, size, place and direction (numbers or formulas), and a device's poles, voltage, load, power factor and
classification. Each with a place is drawn over {3D}, the plans and the elevations as a symbol the same size on screen at any
zoom (a pipe's a circle, a power, switch or data connector's a square, an earthing one's the earthing sign) and an arrow the
way it faces (none where it faces the eye), in amber; the one under the pointer lit in the hover colour and a click selecting
it, before what lies behind it; the selected one in the selection's (`editor/connector_marks.rs`). It is an overlay drawn
through the view's projection alone, so it is not hidden by the forms in front of it.

Expression-valued form and symbol properties (their numbers, Visible and a form's Material) offer `=` (`editor/association.rs`),
which opens the Associate Family Parameter an adaptive element's rows open (`adaptive_editor::associate`, through the `Tied`
trait; `Field::Form` and `Field::Symbol` name the row). It lists family parameters of the property's kind and can create a
new compatible type or instance parameter, starting from what the row comes to. A bound field shows its evaluated value and
is read-only. Choosing `<None>` removes the association while retaining that evaluated value. Cancel leaves the property
unchanged; parameter creation stays in the family draft until the family is loaded.

A type of a category or of a family is renamed with `rename_type` (`Model::move_entry` moves it in its map, and `rename_entry` the
library entry and every reference `Model::lib_refs_mut` visits, so it keeps its GUID). The one command the Project Browser's
F2 and Rename use is `rename`: `{family, rename}` goes through `family {rename}` (its key, its instances, its library entries
and the nested references follow) and `{family, type, rename}` or `{category, type, rename}` through `rename_type`, its reply
normalized to `{kind, from, to}`. After a rename the window follows them in `BimApp::component` and `BimApp::types`, so the
Component tool and the Type Selector never place a name that is gone; a family open in the Family Editor is the project's
family renamed, and the document stays as it is. A type or a family goes with `delete_type` (one entry, refused while something uses it, naming the users: an element's category and id with its family, type, level and position, or the type heading, standard, type or group that holds it, up to five and then `and N more`; Select by ID finds an element by its id; and for the last type of a category or of a family: a
tool needs one to place) and `purge` (every entry of the kinds asked that nothing uses). Use is what `Model::lib_refs_mut` visits, the one place
that names every reference to a library entry: `Model::library_uses` counts them on a copy of the model, `Model::unused_entries` is one pass of
what purge takes out (each category keeps its default's type, else its first; a family that goes takes its types), the command repeats it
for what a pass frees (a family's material, a type's), at most 16 times, on a copy that becomes the model only when it isn't a `dry_run`.
`Model::remove_entry` is the single place that knows where each kind lives. The desktop's Purge Unused window (`purge.rs`) lists a dry run
for the kinds checked and runs the same; the Project Browser's Families lists the system types and has the right-click Delete.

Adaptive definitions, frame conventions, context snapshots and replay: [Adaptive families](adaptive-families.md).
The `family` command works out the whole change before the model is touched (`commands.rs::family`), so reading one costs no undo step
and a family `Model::check` would refuse never enters it. `family {name}` alone reads: the definition with every form's and symbol's `id`
and `GUID`, each type's `values` worked out, and `warnings` — no `model_mut()`, no file. Without `name` it lists the project's families
with their category and how much of each there is; `save` still writes one to a file. `dry_run: true` builds the change it's given
locally and replies `ok`, `warnings`, `changes` (parameters and types added, taken away and changed; forms and symbols replaced, patched
and deleted by id; the rename) instead of doing it; a refusal comes back as an error exactly as it would without it, carrying every error
and warning found, not only the first. One form or symbol is patched by its `id` or `guid` (`form`/`symbol`: its fields merged over what
that one holds, a `null` taking one away, its place, id and GUID kept; `delete_form`/`delete_symbol` to take it away), where `forms` and
`symbols` still replace whole lists — `keep_parts` binds by place, so patching is what leaves the other parts' ids alone. Validation is
`family/validate.rs` (`Family::problems`): every formula read at once (`names`, unknown parameters besides a hosted family's
`Wall Thickness`, syntax errors with the character they stop at), then `Family::check`, plus geometry warnings best worked out around
what doesn't build — a void reaching no solid before it, a form wholly outside its opening, one thicker than its wall, a door's or
window's plan with no symbols — each aggregated as `(in type …)`. `Family::shapes` gives each form's box before any void cuts it, from
the same `solid` `build` uses. `render {family, type, mode}` draws a family on its own: a `Session::new()` of its own holding the
project's materials and images, a wall of `wall_thickness` mm for a hosted family (a floor of its own footprint otherwise) with the type
in it, then `render_view` on that model — `3d`, `plan` (what its symbols draw) or `elevation` (front-on) — and the project keeps no
element and no undo step from it, the way the Family Editor's own preview already worked (`editor.rs::scratch`).


## Parameters

A family's `Parameter` (`family.rs`) is, as Revit's Parameter Properties describe one, a kind, a group, Type or Instance,
Family or Shared, and maybe reporting. Its `kind` is a length (mm), a number, an `integer` (a whole number, refused
otherwise; its formula rounds half away from zero), an angle, an `area` (mm²) or a `volume` (mm³), so a formula over
lengths in mm needs no conversion (`Width * Depth` is an area), schedules and `{label}` text showing them in m² and m³;
yes or no; or words: a material, `text`, a `url` (`MAX_URL`, one line) or a `familytype`. Words take no formula and no formula
reads them (`Kind::text`; `family/validate.rs` refuses the formula, a material still where it is worked out). A family type
parameter names the category of the families whose types it picks (`of`), and holds one of them: *Family type parameters*, below.
`group` is the heading it is listed under (`Group`, 14 of them); none, its kind's (`Parameter::group`: Dimensions for lengths,
areas, volumes and angles, Materials and Finishes for materials, else Other). A component's Properties list its instance
parameters under these headings, each heading once: one the element's own fields head already (Other, where it is and its
rotation) takes them in its own grid (`parameters` in `properties.rs`, through `component_rows`), and `component_parameters`
heads only the rest (`tests/properties_groups.rs`). `shared` is a shared parameter's GUID, the
same wherever it is used and distinct from the parameter's library-entry GUID (which is per project and per family): two
families' parameters of one shared GUID are one name and one kind, and one name shared is one GUID
(`Model::check_shared_parameters`); without it, it is the family's own. Schedules list every family parameter by name either
way, as they always have. A `reporting` parameter, a length or an angle, reads a dimension and never drives one: no formula,
type or component sets it (`Parameter::check_own`, `Family::check`, `Model::family_values_ok`): a dimension labelled with it
measures it (`Family::values_in` works its formulas out again over what it measures), and one no dimension is labelled with
holds its `value`, with a warning saying so. No label may be worked out from a reporting parameter a dimension measures. Discipline is implied by the kind (all Common), so there is no field.

`family {parameter: {name, rename?, …}}` is Edit Parameter: the fields merged over the one named (added if there's none), a
shared parameter's name and kind kept. `rename` goes through `Family::rename_parameter`, the one place that walks every part
of a family naming a parameter (formulas, forms' sizes, materials and `visible`, symbols' sizes and `{label}` text, connectors'
values: a new part that holds a formula adds its arm there), with `Library::renamed` keeping its GUID and the components'
values following. `instance` switched moves values, not loses them (`patch_parameter` in `commands.rs`): to instance, each
component takes its type's value (a type with nothing placed loses it, as Revit's does); to type, each type takes the value its
components agree on, refused naming the components where they don't. `delete_parameter` takes parameters away with their
values; whatever still names one is `Family::problems`'s to refuse. A file of 17 reads unchanged (every parameter the family's,
grouped by its kind); FORMAT 18 says an older build can't read the new kinds and fields.

### Formulas

A formula (`family::eval`, `names`) reads numbers, comparisons, `if`, `and`, `or`, `not` and the functions `FUNCTIONS` lists, over
the family's parameters by name (names hold spaces and are case sensitive). A number in it takes a unit right after it
(`UNITS`): `mm`, `cm`, `dm`, `m`, `mm²`, `cm²`, `m²`, `mm³`, `cm³`, `m³`, and `°` (or `º`) for degrees, each worked out into the
family's own (mm, mm², mm³, degrees), so `if(Swing Angle = 90°, …)` and `if(Width > 52.6 mm, 1.2 m, 300 mm)` read as Revit's do,
in a comparison or a result. Feet and inches read as drawings write them (`family/imperial.rs`): `in`, `ft`, `in²`, `ft²`, `in³`,
`ft³`, or the marks `'` and `"` (a phone's curly ones too): `3 1/2"`, `6-1/2"`, `3/4"`, `2'-6"`, `2' 6 1/2"`, `2 ft 6 in`, and
after feet the inch mark may be left out (`2'-6`). A dash with no space before it joins, one with a space takes away, so
`3'-6"` is 42 inches and `3' - 6"` is 30; right after a `*`, `/` or `^`, where `Width/2-1/2"` could mean either, it is refused. A whole number and a fraction (`3 1/2`) are one number with any unit or none. A word
after a number is a unit or refused, naming it and the units there are; no units are
checked against each other (Revit's "inconsistent units" is not asked). A bare length is in mm in the file and in every command, whatever the project's
units. In a feet or inches project the window never leaves one unsaid (`editor::Formulas`, the core's `say_lengths`, which
works out which bare numbers are lengths by what they stand with and what the parameter holds: in a whole number
`rounddown(Width / 16) + 1` the 16 is one, in a length's `Width / 2` the 2 is none; what it writes is read back and kept only if it
is the same formula): one in a formula already is shown as `50 mm`, and one typed is
stored with the mark a bare length has in the project's other fields (`Width - 2` as `Width - 2'`; in inches, `Width - 2"`). A
formula only looked at is never rewritten. A metric project's formulas show and read as they are written.
`renamed_in_formula` leaves a unit alone, so a parameter named `m` renamed keeps `2 m` as it was.

Every formula a family holds is listed in one place (`validate::every_formula`: its parameters', its forms' sizes, profile,
circle, axis and `visible`, its symbols' sizes, labels' place and height and `visible`, its room calculation point's, its
connectors' and its adaptive definition's, `adaptive::Definition::exprs`), and each name one says that isn't a parameter (nor a
door's or window's `Wall Thickness`) is refused, in every branch of its `if`s, not only those worked out: "the following is not
a valid parameter: X. Note that parameter names are case sensitive.", naming the parameter it differs from in case only
(`family::not_a_parameter`). A label's `{X}` and a room calculation point say it in the same words. Where it is refused: the
`family` command refuses any (`Family::problems`, so Edit Family and Load into Project too); every other command that is an undo
step, but `insert`, is refused when it leaves a family it made or changed with a name it didn't have before
(`family::check_family_edits`, run by the engine beside `check_edits`; a favorite loaded is such). `Family::check`, and so
`Model::check`, doesn't ask it: a file from before this check may hold one in a branch never taken, and it still opens, `open`
listing each as `warnings` and `family {name}` as `errors`, until a change to that family mends it. Refusing it on check would
have left such a file unopenable, and every command on it refused.

A parameter a formula works out (`Parameter::driven`) is set by nothing: a type that sets it is refused (`Family::check`), and
a component's instance value of it (`Model::family_values_ok`), the refusal naming the formula. Edit Parameter giving a
parameter a formula takes away what its types and its components held of it, as Revit's does. The desktop shows such a value,
greyed and taking no typing, as what it comes to: the Family Editor's Parameters and Types tabs (for the type previewed, or the
type picked), the project's Properties and Type Properties.

### Visibility

A form's `visible` is a yes/no parameter (`group: "visibility"` lists it under Visibility, as Revit's) or a formula; worked out
as zero, the form is left out of what the family builds for that type or component (`Family::solid`), so a plan, the 3D view,
a section and IFC leave it out alike, and a change of type, of the type's tick or of the component's own value follows. The
family document's Properties (a selected form's, or a symbol's) show it as Revit's do: a Visible tick with "=" at its end (Associate Family Parameter,
the same dialog an adaptive element's rows open, through `adaptive_editor::Tied`), which ties it to a yes/no parameter or, with
<None>, unties it keeping what it came to; tied, or given a formula, the tick is greyed, showing what the type previewed comes
to, the formula beside it. As Revit's family editor, the document's preview draws a solid form the type previewed hides ghosted
(grey and see-through: a material of the preview's scratch project, `editor.rs::ghosted`), so it can still be picked and edited;
the view control bar's Preview Visibility shows the family as placed, the form left out, with an orange frame round the view and
its name over it. The camera is fitted to every form either way, so the toggle doesn't move it; a change of type redraws both. The
toggle is the document's (`document::State`), off when a family opens, and no part of the draft: not saved, no unsaved change, no
step of its history. A void hidden in a type cuts nothing in either.

Temporary Hide/Isolate works in the family document's view as in the project's (`editor/temp_hide.rs`): Hide Element (HH), Hide
Category (HC), Isolate Element (HI), Isolate Category (IC) and Reset (HR), from the keys (or what Keyboard Shortcuts made them) or
the view control bar's Temporary Hide/Isolate menu. Its Apply Hide/Isolate to View hides the forms and planes hidden for now,
and Forms as a category, in the view shown for good (*View graphics*, below); what a family's view can't keep (reference planes
or the wall as a category) stays hidden for now. In an adaptive family, whose views hide for now only, it is greyed. It acts on
what is selected: the form selected in a family that isn't adaptive, the points, lines and forms selected in
the modelling view; the selection goes. A family has no categories of elements, so the view's own stand for them, as Revit's
family editor names them: Forms (solid and void alike, whatever subcategory a solid one is drawn in), Reference Points, Lines, Reference Planes (the
datums and the family's planes the modelling view draws) and, in a door's or a window's preview, the wall it stands in. Only forms,
points and lines are selected, so they are what HC hides; IC hides every other category the view draws, and HI the reference
planes or the wall with the other elements. The preview leaves a hidden solid form out of what it draws (`temp_hide::without`; a
hidden void still cuts, being never drawn) and hides the wall by its category; the modelling view neither draws nor picks a
hidden element (`adaptive_view::Hidden`), the datums staying placed round everything. A form is known by a `tag` the document
gives it, so a hidden one stays hidden as forms move in the list. A hidden form stays in the browser's Forms. What is hidden is the
document's (`document::State::temp`), as Preview Visibility: not saved, no step of the history, no unsaved change, gone when the
family closes. While it hides anything the view wears the project's cyan frame (`footer::FRAME`) and the bar says
"Temporary Hide/Isolate (HR resets)"; Preview Visibility's orange frame is then drawn just inside it, so both show.

### View graphics

Each of the family document's views ({3D}, the two plans and the four elevations) keeps its own graphics
(`editor/view_graphics.rs`, `Views::kept`), laid over the scratch project it is drawn of, so the project's drawing does what
they say. They are the session's, as Temporary Hide/Isolate is: not saved, no step of the history, no unsaved change, gone
when the family closes. Nothing of them is a field of the family or of the project. None of these commands has a key in the
family yet; Find (Ctrl+K) lists each on a family's tab (`BimApp::family_find_actions`).

- Visibility/Graphics (and the View tab's button): the project's dialog (`VgDialog::for_family`), with only its Model and
  Annotation Categories tabs, listing what the family's views draw: the family's category (a door's or a window's as Doors or
  Windows, with Walls for the wall it stands in) and Levels. OK and Apply hand the draft back to the view; no command runs.
  In {3D} a door's or a window's parts stand as generic families of their own, so its category's override is theirs there.
  Object Styles… from it is the family's (*Manage in the family document*), with its note.
- Thin Lines (and the View tab's button): the window's own, shared with the project's tabs; the family's plans and
  elevations draw every line one pixel wide.
- Wireframe, Hidden Line and Shaded, and Graphic Display Options: {3D}'s alone, as in the project; the view control bar's
  Visual Style menu in {3D} sets them too. In a plan or an elevation the status bar says they are {3D}'s.
- View Range: the floor plan's, typed in the project's units as offsets from Ref. Level (Top empty, unlimited) and checked as
  a project plan's is (`model::range_ok`). Until it is set the family's floor plan sees every form whatever its height, as
  before, and OK on the range the dialog first shows sets none; set, a form wholly below its view depth or above its top is
  left out (`Staged::seen`). The ceiling plan looks up from its own cut, as a project's does, and has none. While one of
  these dialogs is open it has the keys: neither the document nor its views get them.
- Selection Box: {3D}'s alone. With forms or nested instances selected, {3D} is cut to a box round what the staged scene
  draws of them (a solid as its voids cut it, a nested instance whole; `Scene::boxes`), grown by 5% of its longest side and
  at least 50 mm, and opens (`BimApp::family_selection_box`); the staged {3D}'s section box is that box, so the project's
  drawing cuts it and fills what it cuts. On nothing it takes the box away, or says what to select; on only what isn't a form
  or a nested instance (a reference plane) it keeps the box and says so. The box is fixed: it doesn't follow an edit of what
  it was made round. A door's or a window's is in the frame {3D} stages it in, at its opening. It has no grips: Selection Box
  on another selection makes another box. It is kept with the view's graphics, so the staged scene is made again when it
  changes.
- Hide in View: Hide Element hides the forms and reference planes selected in the view shown, by their GUIDs (the view's own
  `Graphics::elements`, `hidden`); Hide Category hides the forms' category, Visibility/Graphics' row, which the dialog then
  shows unticked. Hide Category on a plane alone says it has no category to hide. A hidden form or plane is neither drawn nor
  picked there, by a click, a box, Dimension or Align (a form hidden for now, HH, alike); the selection goes. An adaptive
  family's views hide for now only.
- Reveal Hidden Elements (and the view control bar's button): the view draws what it hides in magenta, a form and a plane's
  trace alike, inside the project's cyan frame, where it can be picked; Unhide Elements and Unhide Category show what is
  selected again.
- Override Graphics by Element: View-Specific Element Graphics, the project's override editor (`graphics::editor`), on the
  forms selected. It opens on the first's override, and OK sets on each only what was edited there, field by field, keeping
  the rest of its own and whether it is hidden; OK with nothing edited sets nothing.
- A form with graphics of its own in a view (an override, or revealed) is drawn as a component of its own beside the family,
  as the ghost of what its type hides is (`views::apart_family`, `FamilyEditor::apart_forms`), so the project's drawing gives
  it its element's graphics; the family's voids go with it and cut it as they cut the family. A form its view hides, with its
  category or by itself, is never drawn apart unless revealed, whatever it overrides (a door's forms drawn apart are a generic
  family, which the door category's hide wouldn't reach). In {3D} each part already is one.

Tests: `tests/family_view_graphics.rs`, `tests/family_hide_override.rs`, `tests/family_selection_box.rs`.

### Visibility Settings (F8)

F8, part of FORMAT 18 (`family/visibility.rs`). Revit's Family Element Visibility Settings: a form's, a void's and a nested instance's
`visibility` is `{plan, front_back, left_right, coarse, medium, fine, only_when_cut}`, each true by default but `only_when_cut`,
and a file or a command writes only what differs (`{"plan": false}`); a symbol's takes only `coarse`, `medium` and `fine`
(`Visibility::check_symbol`, refused in `Family::check` naming the symbol), as Revit's symbolic lines do. They are drawing
only: `Family::pieces` still builds every form `visible` leaves in, so IFC, schedules, bounds and snapping are untouched, and a
form is drawn where both `visible` and its settings allow it. A void cuts whatever its settings say (they are kept, and change
nothing: cutting per view would change the solid per view and its IFC). A nested instance's settings AND with each of its
family's forms' and symbols' (`Visibility::both`, `nested.rs`); a nested piece's view direction is read against the host's axes.

Each built form carries its settings as `Piece::vis`. What a view reads, by `Look::forms()` (`FormView`: how it looks, set by
`Look::of`, and its detail level, by `Look::with`):

- **Plans and ceiling plans** read `plan`, cut or not (Revit applies Plan/RCP only to a family the plan cuts; BIMCraft draws a
  family's symbols in its level's plans whatever height its forms reach, so applying it always keeps a hidden leaf from
  doubling its symbolic swing), and the view's detail level; `only_when_cut` draws a form only where the cut plane passes
  through it (`render::plan_draws`; the family's own plan, `family_plan`, the same). A door's or a window's forms with no
  settings keep the old rule: left out of a plan at Coarse with its symbols.
- **Sections and elevations** read `front_back` where they look nearer the component's y axis (its family's Front and Back
  elevations' way; a tie counts as Front/Back) and `left_right` nearer its x (`visibility::class`), and their detail level;
  the projection never draws `only_when_cut`, the poché where the line cuts does (`render::section_base` asks
  `look.forms_show(vis, true)`).
- **3D views** read only their detail level, whichever way they look, as Revit's 3D always shows the form; never
  `only_when_cut`. A 3D view has a Detail Level now: the `detail` command takes a 3D view or `{3D}` (made when its level first
  changes, as `visual_style` makes it), and the 3D view's control bar and its Properties (Graphics) have it. It changes nothing else in 3D yet.

The 3D scene keeps a form's settings packed on each of its triangles (`Tri::vis`, `Solid::Mesh`'s `vis`:
`visibility::packed`, the hide flags and the component's x axis in plan to a half turn; 0 for anything without settings), and
every picture, pick, wireframe and the card's mesh (`view3d/gpu.rs`) leaves out those `Look::forms_show` refuses. A copy whose
triangles carry settings is never instanced on the card (`placements`), so the card's per-triangle filter sees it. Symbols:
`Family::marks_in(values, detail)` (`Model::component_marks_in`, `Model::opening_marks_in`) gives those drawn at a detail level,
a symbol with no settings at Medium and Fine (`SYMBOL_DEFAULT`, the old "Coarse leaves them out"); so a door authored as
Revit's, its leaf `{plan: false}` and its swing a symbol, shows the swing in plan where the leaf's outline was.

In the family document (`editor/visibility.rs`), Family Element Visibility Settings opens from a form's or a nested instance's
contextual tab (Visibility > Visibility Settings), from a form's Properties (Graphics > Visibility/Graphics Overrides, Edit…)
and from a selected symbol's Properties (Detail Levels, Edit…; only its detail levels can be changed):
View Specific Display (Plan/RCP, Front/Back, Left/Right, Only shown when cut), Detail Levels (Coarse, Medium, Fine), Default,
OK (into the draft, a step of its history) and Cancel. The document's view control bar has a Detail Level menu (`Views::detail`,
the session's, Fine when a family opens). Its views draw a form its settings leave out of that view (`views::hidden_in`)
**halftone**, as Revit's family views grey it, so it can still be seen and picked; Preview Visibility on leaves it out, as the
project would. The plans and elevations take it into the ghost component of forms the type hides (`views.rs::ghosts`), which a
door's or a window's now has too: a generic copy of the family, its wall's thickness a parameter, placed at the opening's
frame. {3D} ghosts the forms its Detail Level leaves out in the ghost material. The family editor has no tool yet to draw
model text.

### Symbolic lines in elevation

A symbol's `line`, `arc` or `curve` may be drawn on an upright plane of its family (`Symbol::host`, a `PlaneRef` as a form's; a reference
line's faces too) in place of Ref. Level, its points in the plane's own axes: along it, then up. Then the elevations and sections
draw it and no plan does (`family/elevation.rs`): a window's opening lines, a door's panels, a cabinet's drawers. It is notation,
so 3D, IFC and quantities never have it. A text, a dot and a fill stay the plan's, a level plane's symbols are the plan's too, and
paper and profile families have no such lines (`Family::check_symbol_host`).

A view draws it until it sees the plane nearly edge on (85 degrees, `FACING`), so an angled bay's side lights keep theirs,
foreshortened. `seen_from` leaves it to one side: `front`, the way the plane faces, for a cabinet whose back shows no doors
(the editor's row names the two by the views that show them, `front_in`; a level plane has no sides);
`both`, the default, for a window. Its Visible, Subcategory (Windows > Opening, which Visibility/Graphics hides or restyles),
Colour and detail levels (Medium and Fine without settings) work as a plan symbol's. Its `style`, one of the project's line
styles (Hidden Lines), gives it that style's colour and its dashes, as long as the view's scale prints them (`Dashes`), so an
opening line reads the same at 1:50 and 1:100; one pixel wide, as an elevation's other lines.

The lines are strokes of the section's scene (`Scene::with_symbols`), as model lines are, so what stands in front hides them. A line
lies in or on its own element, whose solids mustn't: it is drawn moved toward the eye just past the solids over it as the view
sees it (`toward_eye`), no farther, so an appliance standing in a corner cabinet's notch still hides the panels behind it. It is
moved in runs, each past what is over that run alone: on an angled bay a sill nose under one end of an opening line doesn't
bring its other end out over the wall.
"Its own element" is the one placed, nested families and all. A section whose line has passed the plane draws none of it.

`Derived::facing_lines` keeps a shape's lines and `FacingLines::lifts` how far they move for each way of looking, so windows of one
type are worked out once, and an edit to one element makes no other's again. A 3D view has none to draw or turn.

In the family document, Annotate > Symbolic Line in an elevation draws on the view's work plane, or, where the view sees that edge
on, on the centre plane it looks at (`editor/line_tool.rs`, `OnPlane`): the clicks, snaps and preview are the view's, and what they
make is turned into the plane's own axes, mirrored where the view sees its back. Its Work Plane row puts it on another. The elevations that draw it pick it by a click before the form it lies on, box it, snap to it
and drag it along its plane; `Family::own_facing_lines`, kept with the staged family, is what they outline.

## Manage in the family document

FE-19. A family has no object styles, materials or units of its own: it names the project's. So the family document's Manage
tab opens the project's own Object Styles, Materials and Project Units, each saying in itself that it changes the project's now,
not on Load into Project (`editor::PROJECT_NOTE_*`): their changes are the project's commands and steps, which the family's Undo
leaves and the project's Undo takes back. Object Styles lists the family's category and its subcategories first
(`ObjectStylesDialog::for_family`), with the subcategories the family defines, a Delete on each, which change the family, not the
project ([plan symbols](#plan-symbols)). Purge Unused works on the draft, one step of the family's history: `Family::unused` (`family/purge.rs`) offers,
unticked, a parameter or a nested family only where it is shown unused. Its name appears nowhere else in the family as a file
holds it (formulas, forms, labels, dimensions, type values, visibility formulas, connectors, nested instances' parameters, the
nested definitions), it is no reporting or shared parameter, no component or door or window of the project holds a value of it,
and the family checks as it did without it. What that can't show isn't offered; what a purge frees is offered the next time, as
the project's purge repeats (`family_purge_tests.rs`, `tests/family_manage.rs`). None of them has a key in the family yet; Find
(Ctrl+K) lists them on a family's tab (`BimApp::family_find_actions`).

## Shared parameters file

A shared parameters file (`shared_parameters.rs`, the `shared_parameters` command, Manage > Shared Parameters) is a plain-text
file of the user's own, outside any project or family, as Revit keeps one: groups, and in them parameters, each a GUID, a name,
a data type, a description, whether it is visible and whether the user may change it. The command takes the file's `path` on
every call (Revit keeps it per user, never in the project; an agent says which file it means, and a front end remembers its
own), and only `load` changes the project. The layout is the tab-separated one such files commonly hold: `#` comments, a `*META`/`*GROUP`/`*PARAM` header naming the columns of the `META`/`GROUP`/`PARAM` lines after
it, read by column name so version 1 (no `DESCRIPTION`, `USERMODIFIABLE`) and version 2 (with them and `HIDEWHENNOVALUE`) both
read, and a column this version doesn't know passed over; a reader must be at least `MINVERSION`, so a file asking for more
than 2 is refused. It is written as version 2, UTF-8 with a byte order mark and Windows line ends, groups and their
parameters in order and our own comment line; it reads UTF-8, UTF-16 either way (by its mark, or by a first character with
a zero byte) and, failing UTF-8, Latin-1. The file is hostile: at most 4 MiB (`MAX_FILE`), 100,000 lines, 64 fields a line,
names of `MAX_TEXT`, descriptions of 1024 characters, no control characters, whole numbers in range, flags 1 or 0, GUIDs that
parse (never an id, never nil), one GUID a parameter, one id and one name a group, every parameter in a group it has; each
refusal names its line, and a file that doesn't read is never written over.

`DATATYPE` maps to a family parameter's kind (`kind_of`): `TEXT`, `INTEGER`, `NUMBER`, `LENGTH`, `AREA`, `VOLUME`, `ANGLE`,
`YESNO`, `URL`, `MATERIAL`, `FAMILYTYPE`, `HVAC_COOLING_LOAD` and `HVAC_POWER` (a power) and `HVAC_AIR_FLOW` (an airflow), and the newer spec ids for the same (`autodesk.spec.aec:length-2.0.0`, the
version left out). A family type's `DATACATEGORY` is Revit's built-in category number (`-2000080` furniture), known for the
categories BIMCraft has an equivalent of (`CATEGORY_IDS`); one it doesn't know reads as a family type with no category, which
`load` takes `of` for, and a family type of a category with no number (a rack) can't be written. A type BIMCraft has no kind
for (`CURRENCY`, the other HVAC ones) is listed with `kind: null` and its `line`, kept as written when the file is written again,
and refused, naming its line, only when it is loaded into a family: a real file holds many such, and refusing the whole
file would make it useless.

`load` adds one of the file's parameters (by `name`, or `guid` where the name is there twice) to a family through the
`family` command's Edit Parameter: `shared` its GUID, name and kind the file's (which the family then keeps from changing),
`instance` and `under` (the heading) the caller's. It refuses, before `Model::check` would, saying which family holds what:
a family with a parameter of that name or that GUID already; the project sharing the GUID under another name or kind; the
project sharing the name as another GUID. `export` writes a family's (or every family's) shared parameters to the file,
creating it, new ones in `group` (by default the family's name): an entry of that GUID is kept as the file has it, its
description too, and one the file holds as another name or kind, or the name as another GUID, is refused naming its line.

The description, visibility and user-modifiable flag stay in the file: a family's `Parameter` has no field for them, since
nothing in BIMCraft reads them yet (no tooltip, no hidden parameters, no read-only values), so no `FORMAT` step was needed.
An export of a parameter the file doesn't have writes it visible, modifiable and with no description. When BIMCraft enforces
user-modifiable values, the flag becomes a `Parameter` field and a FORMAT of its own.

## Type catalogs

`type_catalog` (`commands/type_catalog.rs`) reads the `.txt` a manufacturer puts beside a Revit family: a first row of
`Name##KIND##UNITS` columns after an empty cell, then a row for each type, its name first, parted by `;` or `,`, in UTF-8, UTF-16
or Windows-1252, a decimal comma or a point. The layout is the one files users hold show. It adds the types to `family`, or
makes that family with the columns as its parameters and no shape, which `model_by_code` then draws from them: one script
for a whole range. So a maker's range comes in from its table, with nothing taken from its `.rfa` but what `bimcraft-cli info`
says of it ([Revit files](revit-import.md)).

- **Kinds.** Most columns are `OTHER`, which says nothing. The family's own parameter of the name gives the kind, else the
  `kinds` given, else a guess the reply lists in `guessed_kinds`: a material by its column's name or its values' colours, yes
  or no where every value is 0 or 1, a whole number to 99 (a count), else text, so an article number stays as written.
- **Values.** Lengths, areas, volumes and angles come in as millimetres, mm², mm³ and degrees; any other measure (volts, watts)
  is the number the file gives. An empty cell sets nothing. A type the family has takes the row's values and keeps the rest.
- **Materials.** One the project hasn't is made, in the colour its name says (`rgb 250 250 250`), else grey and listed in
  `materials_plain`, since a type can't hold a material that isn't in the library.
- **Names.** What a formula here can't say in a parameter's name (`Two-way switch`) becomes a space, listed in `renamed`.
- **Left out, and listed**: a unit it doesn't know, a second column or row of a name, a cell that isn't of its kind, a parameter
  the family works out or an instance sets, and a nested family's types.

A family placed for itself writes its type's text and URLs (an article number, its maker) to IFC as
`BIMCraft_FamilyParameters` on the type object, where its shared nested children write every value; its sizes are its
body's, and a plant's `Model` and `Plan Symbol`, which choose its drawing, are left out. An import gives them to each component as project parameters.

**A device of several articles.** A wall switch is bought as a mechanism, a finishing set and a surround plate, each of a catalog of
its own. Load each catalog as a family, give it its shape and `options: {shared: true}`, and `nest` them in the device; the
device has a `familytype` parameter for each part (`of`: the parts' category), a type's or a component's, and a nested instance
`label`led with it. The device carries the plan symbol and the connector, and each part is an element of its own in schedules
and IFC, with its article number. A `.bimf` holds no materials: send them beside it (`export_assets`).

## Reference planes

A family's `planes` (`family/planes.rs`) are Revit's reference planes, each a `RefPlane`: the line it was drawn as (`start`,
`end`, in the family's axes) and `up`, its other direction, so its normal is `(end - start) × up`; its own axes are x along the
line, y `up` made square to it and z the normal, its origin the point of it nearest the family's origin (a profile on a plane
parallel to a datum sits where it would on the datum, moved along the normal). Every family holds the three datums first,
with the same GUIDs in every family (`REF_LEVEL`, `CENTER_FRONT_BACK`, `CENTER_LEFT_RIGHT`): Ref. Level (the family's xy,
normal +z, a `level`, its reference `bottom`), Center (Front/Back) (xz: x along +x, y up, normal -y; `center_front_back`) and
Center (Left/Right) (yz: x along +y, y up, normal +x; `center_left_right`). They are pinned: a file that leaves them out or
moves them gets them as they are (`planes::with_datums`, `Family::settle_planes`), and the command refuses moving, changing
or deleting them. Being in every family, they are no parts of the library and have no id; a plane of the family's own is a
part (`HasPart`, `parts_now`), with an id and a GUID. Each has a `reference` (T1; Revit's Is Reference: `not_a_reference`,
`strong`, `weak` by default, and `left`, `center_left_right`, `right`, `front`, `center_front_back`, `back`, `bottom`,
`center_elevation`, `top`, each of these one plane's or line's in the family), a `subcategory` and `defines_origin`.
`Family::check_planes` says what's wrong: a name used twice, a named reference taken twice, numbers past `MAX_COORD`, a line
with one point, an `up` along the line, the origin defined twice in a direction, or by a plane square to none of x, y and z.
The datums define the origin until a plane of the family's own in their direction takes it: where the planes that define it
cross is the family's insertion point (*The origin*, below).

A family's `lines` are its reference lines (T18), each `start` to `end` drawn on a `host` it lies on, with four planes: its
host's through it (`horizontal`), square to that through it (`vertical`), and square to it at each end (`start`, `end`), their
origin the line's start (`end`'s its end), so what is drawn on one turns with it when its constraints turn it (F7c, below).
A line may be drawn on an earlier line's plane, never a later one's.

The `family` command also accepts straight `model_lines`. Each line has a `start` and an `end` in family coordinates,
an optional `host` (default Ref. Level), and a part id and GUID. Both endpoints must lie on the host. Replace the list
with `model_lines`, patch a line by id or GUID with `model_line`, or remove it with `delete_model_line`. Removing a line
takes it out of any dimension that references it. Earlier families open with an empty list. In the family editor, a
model line goes with the plane or line it is drawn on when that is moved, rotated, mirrored or scaled.

Create > Model Line draws them in a plan or an elevation with Symbolic Line's tool (`editor/line_tool.rs`) and its straight shapes:
on the view's work plane where the view looks at it, else on Ref. Level or the centre plane it does look at. A model line is
`Picked::ModelLine`: a click takes it before the form it lies on (`Scene::drawn_line`), a box takes it, a drag moves it along its
plane, Ctrl and a drag copies it, Delete removes it with the dimensions to it, and Properties shows its Work Plane, Length and
Subcategory. Rotate, Mirror, Scale and the clipboard don't take one yet, it has no pin, and {3D} draws it but doesn't pick it.

A family dimension references a model line with `{"model_line": guid}` for its edge or
`{"model_line": guid, "point": "start" | "end"}` for an endpoint. An aligned dimension measures to the plane through the
line perpendicular to its host. An Align lock keeps that edge on its reference as a type changes. A labelled endpoint
dimension can change the length of the line. Model lines and dimension references to them belong to FORMAT 22.
Title blocks use symbols on paper and cannot hold model lines. A reader through 21 refuses the file. Earlier readers of 22 leave out model lines and refuse dimensions that refer to them.

Placed components show their lines in project plans, sections, elevations and 3D. Selecting a line selects its
component. Project plans draw lines that reach the view range, including a line that lies below the component's
solid forms; a reflected ceiling plan draws none, as it draws none of a component's forms. The line's Visibility
Settings and subcategory control its appearance. Door and window lines follow the opening's hand, facing, origin and
wall placement, and a plan draws those that reach from its view depth to its cut, as it does a component's. Each
shape's lines (its family, type, mirroring and values) are solved once and kept with its pieces
(`Derived::model_lines`), and a 3D view's update makes again only the lines of the elements it makes again.

A form's `host` is a `PlaneRef`, `{"plane": guid}` or `{"line": guid, "face": …}`, Ref. Level when none: its profile is
drawn in the host's axes and `from` and `to` run along its normal (Revit's Extrusion Start and End); a revolve turns in it
(`Family::frame`, `sweep`, `revolve`, whose triangles turn round where a frame is mirrored). An extrusion's sketch of several
outlines makes a solid for each (`Family::extruded`), so a plan draws each where it lies, with its holes, and nothing between them; a
void's are one, which cuts as one. `plane` (`xy`, `xz`, `yz`) is the
shorthand from before (`family::Plane`), read as it always was by the command and by a file of 17 (`FormIn`): `xy` and `yz`
are Ref. Level and Center (Left/Right) as they were; `xz` swept along +y and Center (Front/Back)'s normal is -y, so its
`from` and `to` are negated and swap places (a formula wrapped as `-(…)`), a revolve's angles kept. The starter families
still say `plane`, and build the same triangles (`family_plane_tests`); FORMAT 18 holds this change. The `family` command
replaces the lists with `ref_planes` and `ref_lines` (datums given back as they are are kept), patches one with `ref_plane`
and `ref_line` and deletes with `delete_ref_plane` and `delete_ref_line` by id or GUID, as forms; deleting one a form or a
line is drawn on is refused, naming them. A new plane or line may carry a GUID of its own, so forms are drawn on it in the
same command; a host given as an id is resolved to that plane's GUID (`Family::resolve_hosts`). A plane or line whose GUID
the sync gives anew (a family loaded twice) takes what is drawn on it along (`Family::rehost`). The Family Editor keeps the
planes, lines and hosts as they are; its Plane list picks a datum, and its plans and elevations draw, select and move
planes (*The family's views*, below). Create > Datum > Reference Line (FE-11) draws a line in a plan or an elevation of a family of
any category that isn't adaptive (an adaptive family draws its own in {3D}): two clicks, each where the view looks through it
onto the view's work plane (`family::views::new_line`), the line hosted there and selected; refused, saying why, where the
view sees its work plane edge on. It has no key yet; Find lists it where its button is enabled
(`tests/family_reference_line.rs`). A connector has no place yet: when it gets `at` and
`direction` (upstream #269) it takes an optional host too. IFC is unchanged: it writes the forms' triangles.

An adaptive family's work planes are these planes too: a reference point is drawn on a datum, a named plane of the family's own
or a reference line's face, and keeps it as its Work Plane by `PlaneRef`; the three datums an adaptive definition had of its own
before are the datum planes, read from an older file by name ([adaptive families](adaptive-families.md)). `Family::hosted_on`,
`rehost` and `resolve_hosts` follow its points as they follow forms and lines.

### The origin

O1 (`family/origin.rs`). A family stands by its insertion point, `Family::origin`: where the planes that define the origin
cross, one square to each of x, y and z, a datum's in a direction no plane of the family's own takes over. Those planes stay
as a type flexes (a dimension never moves them, a pivot never turns them), so it is one point for every type. An adaptive
family has none: its points place it. The family's forms, planes and lines stay where they are in its axes; only the point it
is placed by changes.

**One placement.** Every way a family's axes are put in the project goes through `hosting::Placement::by_origin`: the
insertion point, the axes, and the origin flipped as the pieces are, giving the place of the family's own zero. A component's
is `Model::component_placement` (its pieces, outlines, plan marks, connectors, room calculation point, face voids, bounds in
`bounds.rs` and `component_geometry.rs`, the 3D scene and its picking, plans and their picking, IFC's local placement); a door's
or a window's is `Model::opening_placement` (its pieces, marks and voids, `opening_frame`); a nested instance's is
`placed_instance` in `family/nested.rs`. A door's or a window's opening is its family's datums': `Model::opening_middle` gives
its middle along the wall and its bottom, which its hole, the checks on its place in its wall, dimensions to it, wall splits and
joins, Timber Framing and IFC's opening read in place of `offset` and `sill`. A family document's scratch project places the
family by its origin, so its forms stand where its planes are drawn.

**Instances stay put.** A family records the origin its instances were placed against (`placed_origin`, left out of a file
while it is the datums'; it is bookkeeping and never makes two families differ). After every command but those that replace
the project (`Session::execute`), and as a project is read (`Model::read`), `Model::settle_origins` moves the instances of
each family whose origin is not that record by the difference, in the same undo step, and makes the record its origin: a
reload (`family_reload` carries the record over), an edit of the planes, a shared family replaced across the project
(`replace_shared` keeps each copy's record). A component on a level or a reference plane moves by the difference turned and
mirrored with it; one on a face of a wall, a floor, a ceiling or a roof only along the face, and a door or a window only along
and up its wall (`offset`, `sill`), since the host fixes where they are across it, so across it they follow the new origin.
Nested instances are moved in the families that place them, a place or a turn given by a formula staying one. A file of a
build that placed every family by its datums holds no record, so one whose family already had a plane marked opens with its
instances where they were drawn. Insert from File (`insert.rs`) moves a component or a door or a window whose family this
project has otherwise (by name, with its own GUID) by the difference of the two families' origins, so it stands where it
stood in the other project. An imported 3D model's family (`import_mesh`) has its origin on its datums. Tests:
`origin_tests.rs`.

**In the family document.** A reference plane's Properties have Defines Origin under Other (none for an adaptive family):
ticked, the plane takes the origin in its direction and the plane that had it lets go; cleared, the datum of that direction
takes it back; a datum's box can't be cleared while it has the origin, nor a plane square to none of x, y and z ticked. A small
crimson mark, a ring with a cross, shows the insertion point over the plans and the elevations; in {3D} it is a point in
space: three short axes along the family's x, y and z in the triad's colours, and thin dashed lines dropping from it to Ref.
Level and running there to the datums' crossing (`editor/origin_mark.rs`). Tests: `crates/ui-egui/src/tests/family_origin.rs`, which with `BIMCRAFT_O1_DUMP` set to a folder
saves the window there (`o1-*.png`).

## Dimensions and constraints

F7a (`family/constraints.rs`). A family's `dimensions` are Revit's family dimensions, each a part (id and GUID, `HasPart`): an
aligned dimension between two or more parallel references, `{"plane": guid}` (a datum or one of its own) or `{"form": guid,
"end": "start" | "end"}` (an extrusion's Extrusion Start or End face, its host a plane), in order along the way it measures,
drawn in one of its views (`view`: plan, ceiling, front, back, left, right; the references must be seen edge on there) with its
line through `at`. `label` (a dimension of one segment, a length parameter) makes that segment the parameter's value in every
type; `locked` (Revit's padlock) keeps a segment at a length (a labelled one's lock is Family Types' Lock: it stops a drag
from changing the parameter); `equal` keeps every segment one length (EQ); `alignment` is the lock Align leaves, two references,
one segment locked at 0, drawn as a padlock and never printed. `Family::check_dimensions` refuses what can't be (a reference
it hasn't, references not parallel or not seen edge on, a label that isn't a length or is on a string, a lock past the last
segment), and caps them (`MAX_DIMENSIONS`, `MAX_DIM_REFS`).

Flexing a type solves them (`Family::solve`, `Family::flexed`): the unknowns are the offsets along their own normals of the
planes a constraint measures to (a datum or a plane that defines the origin stays) and the extrusion ends one measures to;
each label, lock, EQ and Align lock is a linear row with coefficients that never depend on the values; and the solution is
the least change from where they are drawn that holds every row (an extrusion's end gives way first, `END_GIVES`), each
connected group of unknowns on its own, by modified Gram-Schmidt in a fixed order, so it is deterministic. A row that adds
nothing to those before it is refused for every type as over-constrained, naming the dimensions it repeats; a family accepted
solves for any values but a labelled length of 0 or less (refused for its type, "Constraints are not satisfied"). The work is
capped (`Meter`, shared by the types of one check). Nothing solved is stored: `pieces_at`, `shapes`, the voids and the check
build `flexed`, a copy with the planes moved (the reference lines and forms drawn on them with them) and the ends the
constraints set given as numbers, so a type's geometry depends on its values only, never on the type flexed before it, and a
family with no constraint is built as it was, borrowed. `Family::drag_plane` is a plane dragged in a view, from where the type
has it: a labelled dimension measuring to it (unlocked, its parameter no formula's) takes the new length; else the constraints
move what they hold with it, or refuse ("Constraints are not satisfied", the dimensions that hold it); `remove_constraints` is
Remove Constraints. `constraints::align` is Align. Deleting a plane or a form takes it out of the dimensions that measure to
it (`forget_reference`; one left with a single reference goes). The `family` command takes `dimensions`, `dimension` (added,
or patched by id or GUID) and `delete_dimension`, and reads a type's solve with `solve`. A dimension measuring to what the
family hasn't is refused, unless `invalid_dimensions: "delete"` (T14's Delete Dimension(s)); a file opened leaves it out and
lists it in `left_out` (`Model::read`). Part of FORMAT 18.

In the family document (`editor/dimensions.rs`), Create > Dimension > Aligned Dimension (DI) picks reference planes (by the
view's drawing) and extrusion ends seen edge on (`constraints::end_faces`), parallel to the first, and a click on nothing
places the string (its line through the click); a dimension being placed follows the pointer. The marks are the core's
(`constraints::marks`), painted over the view's picture: its line, ticks, each segment's length (or EQ, or `Label = length`),
read up the page. A click on one selects it ("Modify | Dimensions"): a padlock under each segment locks it at its length or
unlocks it, the EQ toggle over a string turns equality on or off, and the Options Bar's Label gives it `<None>`, a length
parameter or Create Parameter… (Parameter Properties: name, Type or Instance, reporting). A label, lock or EQ that adds
nothing to the constraints is refused, "The dimension is over-constrained" (T19). Delete takes it away. Align (AL, Modify)
picks a reference then what moves onto it (a plane, or an extrusion's end); a padlock waits beside it, and a click on it locks
them; an Align lock's padlock unlocks it when clicked. A plane its dimensions hold is dragged through them (`drag_plane`); a
refusal, like Family Types' values a type can't hold, asks "Constraints are not satisfied" with Remove Constraints (their
labels, locks and EQ taken off, and what was being done done) or Cancel. An extrusion end a dimension sets is greyed in its
Properties and the Options Bar's Depth. A reload whose family has dimensions measuring to nothing (`exists.rs`) asks Invalid
Dimensions first: Delete Dimension(s) or Cancel, and nothing passes it over. Angular dimensions and reference lines that turn
are F7c's (below).
Edit Witness Lines (the Options Bar's button on an aligned dimension selected in a plan or an elevation, and Find; no key in a
family yet, as the project's EW is Wire) adds and takes off a dimension's references: a click on one the Dimension tool takes adds it, in
order along the dimension, or takes it off where the dimension has it; a click on nothing or Esc ends it; each click is a step
(`dimensions::witnessed`, then the solve). It refuses the last two references, one not parallel to the others, and a labelled
dimension (a label measures one segment). A lock is never lost without a word: taking off a reference a locked segment needs
is refused unless the two segments it parts are both locked (they become one, locked at their sum), adding one inside a
locked segment drops that lock and says so, and EQ left with one segment ends and says so. No new field: it edits `refs`.

F7b, part of FORMAT 18: sketch lines locked. A dimension may also measure to a straight line of a form's sketch, `{"form": guid,
"line": guid}` (the plane through it square to the form's plane: Revit's sketch line seen edge on), to a line's end or a
circle's centre, `{"form", "line", "point": "start" | "end" | "centre"}` (measured along the dimension's other references, so
one of them must face a way), and to a reference line's face, `{"line": guid, "face": …}` (fixed but for moving with the plane
it is drawn on). A command may name the form and the line by their ids. `kind: "radial" | "diameter"` measures one circle of
a sketch seen flat in the view, with a label or a lock. Flexing adds the sketches' vertices as unknowns (the ends of lines that
meet within `TOL` one vertex, an axis line's and a circle's centre their own; `Layout`), each circle's radius, and the host
plane's offset where a point is measured off it; a line's place is its start's, and a soft row keeps it parallel, left out
where the other rows hold it already (two ends held never read as over-constrained). Vertices and radii give way like
extrusion ends, so lines follow planes. `moved` writes the solved points and radii as numbers in the flexed copy; a coordinate no
row touches keeps its formula. A line's direction is the type's, so `check` checks each type's (`check_dimensions_for`). A form
given again (`forms`, `form`) keeps the dimensions of the lines that keep their GUIDs, and those of the lines gone go
(`forget_lines_gone`, `deleted_dimensions`); copies follow the sketch lines' new GUIDs. An arc follows its ends unless its
radius or centre is measured (F7c). `solve` lists each form's sketch for the type. The conservative bounds of a
constrained family are its flexed one's.

In the family document, Aligned Dimension and Align also pick a form's straight sketch line where the view sees it edge on (any
line of a sketch on a plane seen flat; an extrusion's side where its line runs the way the view looks, as Revit's extrusion
face), a circle's centre and a reference line (the face the view sees edge on): `constraints::sketch_faces`, `sketch_circles`,
`line_faces`. Create > Dimension's Radial and Diameter pick a circle by its edge, then where the dimension goes; its mark is a
leader with an arrow and `R`/`⌀` (or `Label = length`) level beyond it. Align on a finished form's line moves it, the lines
joined to it stretching, through the constraints (refused where they hold it), and leaves Align's padlock. While a form is
sketched (Modify > Align or AL in a plan or an elevation), Align takes a plane, a reference line or another line, then a line of
the sketch, moved with `align::sketch_lines`; its open padlock locks them, and the padlocks of the form's locks show beside their
lines, a click unlocking one. They are written at Finish (a refusal by the constraints keeps sketch mode open) and dropped by
Cancel. An Align padlock, on a finished form and while sketching, sits beside the line it locks, a few pixels off it to the side away from the
form's inside, slid along it as little as keeps it off every line drawn and every other padlock (`dimensions::padlock_spot`);
Align's offered padlock too. Edit Extrusion opens the sketch as the type previewed flexes it, and a line that comes back there keeps its formulas
(`sketch::kept` against the lines shown). Every line gets a GUID of its own as it is drawn (and any still without one at
Finish), a new form its GUID at once, so a lock or a dimension can name them before the family is loaded; a form the document takes in without them (a blank family's starter box,
a profile typed as numbers) is given them as it comes in (`FormText::of`), since `sketch_faces` and `end_faces` leave out a form
or a line without one, and Align, Aligned Dimension and Pick Lines' Lock would find nothing on its outline.

**Dimensions while sketching** (`editor/sketch_dims.rs`): while a form is sketched, the contextual tab's Dimension panel (Aligned Dimension, DI and DD,
Angular, AN, Radial and Diameter) works in a plan or an elevation that sees the sketch's plane flat, as outside sketch mode:
it picks the sketch's own lines and circles as they are, reference planes, reference lines and other forms' lines, then a
click places the dimension (`dimensions::pick_reference`, `placing`, `dimension_click`, which both modes share). It is greyed,
saying why, in {3D} and in a view that sees the plane edge-on; a sweep's path, a Blend's base and top and a sweep's
profiles (in an elevation that sees the profile's plane flat, picking the profile's own lines alone) are measured. What is made, changed or taken off while sketching is
held with the sketch, as Align's locks are (`FormSketch::dims`, `changed`, `unlocked`, and `params`, the parameters Create
Parameter… made for a label), and drawn with it with the draft's own dimensions that measure the form's lines (its Align
locks are the padlocks above). A click selects one ("Modify" first: the Draw panel's shape takes the click otherwise): its
padlocks lock and unlock, its EQ toggles, the Options Bar gives its Label, and Value for one of one segment with no label,
taken on Enter; Delete takes it away. The family Finish would make (`sketch_family`: the draft, the form made of the lines as
they are, `sketched_form`, and those dimensions, `sketch_dimensions`) is solved for the type previewed at each label, lock,
EQ or value (`sketch_try`), and the sketch's lines go where the solve puts them at once; a value is a lock at it for that one
solve, refused where only a plane or a reference line would move. Finish writes a line the dimensions moved as it was drawn
(its formulas kept, `FormSketch::driven`) while the constraints still put it where it shows, as labelling it after Finish
would; one they no longer do is written where it is. The sketch's Ctrl+Z takes back every part's lines with the dimensions,
locks and parameters made or changed while sketching, one step together. A draft dimension that lost a line deleted while
sketching isn't changed until the line is back (Ctrl+Z) or the dimension deleted. A revolve's axis drawn again keeps its
GUID, so what measures to it still does. What the constraints can't hold for the type previewed is refused then, with the constraints'
words, nothing changed; Align's padlock and a lock another type can't hold are found at Finish, which refuses them for each
type, naming it, with sketch mode open and the draft as it was. Finish writes the form, its dimensions and their parameters as
one step of the history (Undo takes them back together); Cancel drops them all, leaving no step and no Unsaved mark. A line of
the form gone from the sketch (deleted, or taken back by Ctrl+Z) is taken from the dimensions that measure to it, made while
sketching or the draft's (`forget_reference`, one left with too few references gone), as `forget_lines_gone` takes it at
Finish. The status bar asks what the dimension tool asks outside sketch mode, and with a dimension selected what can be done
to it. The view leaves out the form being sketched again (`staged`), its sketch standing for it. A dimension's text is set on the paper, so a
plane's trace through it doesn't cross it out. Out of scope: a drag of a line's end is checked at Finish, not driven.

Align onto a reference that isn't parallel (`constraints/turn.rs`) turns what can turn, where Revit's help says nothing either
way: a reference plane of the family's own or a reference line turns about where it crosses the reference, or, where it doesn't
reach that far, about its end nearer the crossing and is slid square onto it (`align::Placement::onto`, which sketch mode's Align
of a line uses too), and Align's padlock is offered as for a parallel one. A form drawn on a turned plane keeps its place on it
(`Edit::PlaneTurn`, its sketch slid by `Edit::FormShift`, formulas kept); a form's line Align-locked to it is carried, the lines
joined to it following; what a dimension measures otherwise, a reference line, a nested instance or an adaptive point drawn on
it, and a datum are refused, naming them ("Align can't turn `Held`: dimension 1, labelled `Depth` measures to it …"). A line
turns only about its host's normal. A pivoted plane or line turns about its pivot instead, when the reference runs through the
pivot point: its parameter (in the type previewed) or its own angle is set, within its limits, and no padlock is offered (the
swing holds it). A form's face doesn't turn: "Align turns a plane or a line onto the reference; a form's face must be parallel
to it". A click on a form that hits none of its faces says what Align takes of a form. What a turn leaves must still build, or
the draft stays as it was; a padlock whose lock the family can't keep is refused.

F7c, part of FORMAT 18: angles, turning reference lines and arcs. `kind: "angular"` measures the angles
between 2 to `MAX_DIM_REFS` lines seen as lines in its view: reference planes seen edge on (their traces), reference lines
(`{"line": guid, "face": …}`, any face: the line's way counts) and straight sketch lines on a plane seen flat. Segment *i* is the
angle from reference *i* to *i + 1*, in degrees; the sector is the one `at` lies in as drawn (each line's half on `at`'s side of
where the first two cross, `ray_signs`), kept for every type, so the angle reads continuously as the lines turn. A label is an
Angle parameter (0 ≤ value < `MAX_ANGLE`, 180), a lock keeps the angle (`Lock.length` in degrees), EQ keeps a fan's angles
equal (three lines or more); no Align lock. Neighbours parallel as drawn are refused. A dimension may measure to a reference
line's end, `{"line": guid, "point": "start" | "end"}`, along its other references (the rig's start is held where two planes
cross by two Align locks to it); radial and diameter dimensions take an arc, and `{"form", "line", "point": "centre"}` an arc's
centre; and forms drawn on a reference line's face are measured like any other (F7b's refusal is gone). A reference line a
constraint measures becomes four unknowns in the axes of what it is drawn on: its start, its angle and its length (a line not
measured follows what it is drawn on, rigidly, as forms and lines on its faces follow it); an arc whose radius or centre is
measured, its turn beside its end vertices. Lines give way like planes; vertices, ends and turns before them. An aligned
dimension to a turning line's face measures the face through its start and adds a soft row keeping the line's angle, left out
where an angle sets it.

The solve (`solve_with`) writes every row as its linearisation at the point reached (`Ad`, forward-mode derivatives, as a `Lin`),
so a linear row is the row itself. With no line or arc unknown and no angle between sketch lines it is F7a's single least-norm
solve, untouched. Otherwise it is Gauss-Newton on the least change: each step holds the rows linearised where it has got to
with the least weighted change from the drawn point (`solve_rows(x₀, …, rows(x_k))`), halved back (at most `MAX_HALVINGS`)
until the residual falls, and goes on until the rows hold and the step comes to nothing, at most `MAX_STEPS`; what is drawn
(each segment's way, each angle's sector) is read once at the drawn point (`Memo`). Over-constraint is the rank test on the first
step, at the drawn point; a step away from it leaves a row that lost rank to the residual. What doesn't settle, or would give
a line no length, an arc a straight or whole turn, says "Constraints are not satisfied: they can't all hold for these values",
naming the dimensions. Deterministic: fixed orders, step and halving counts, no hashing, every type from the drawn point.
`moved` puts each solved line in its host's flexed axes (to 1e-9 mm) and carries lines drawn on a moved or turned line with
it; `edits` gives a drag or Align `LineEnds` and `Turn`; `measured` reads angles in degrees (reporting Angle parameters
report); `solve` lists the lines. `marks` takes the drawn family too, for the sector.

In the family document, Create > Dimension > Angular picks lines that cross the one before (`dimensions::line_at`,
`crosses_last`, through `constraints::view_way`), then a click on nothing places the arc, following the pointer until then. Its
mark is the core's: an arc between each two lines at `at`'s distance from where they cross, arrows at its ends, a short witness
across it on each line, each angle level just outside the middle of its arc; selected, a padlock inside each arc and the EQ
toggle past a string's first end. The Options Bar's Label lists Angle parameters for it, and Create Parameter… makes an Angle
of what it measures. Radial and Diameter also pick an arc by its edge within its sweep (`constraints::Round`), and an arc's
centre is picked as a circle's. Turning a reference line with the mouse is F7d's pivot and its rotate grip (below), with
T18's line grips.

F7d, part of FORMAT 18: pivots (`family/constraints/pivot.rs`). A reference line or a reference plane
may carry a `pivot` (`Pivot`), one each: it keeps a point of its element (`at`: `start`, `end` or `{"along": mm}`; a plane's
along the line it is drawn as) on a point (`to`, `PivotPoint`: where two planes holding the pivot's axis cross, a reference
line's end, a point of a sketch, or a fixed point), and turns about it; the axis is the normal of what a line is drawn on
(a line on Center (Front/Back) is a horizontal hinge, a sash) or a plane's `up`. Its swing, counter-clockwise about the axis
from `from` (the element as drawn, a reference plane's trace, a reference line), is the Angle parameter `parameter` (type or
instance, a formula's or not, never a reporting one), else its own `angle`; `min` and `max` bound it (±360 without them).
Revit's door swing is a line, two Align locks, an angular dimension and a label; here it is a line and a pivot with a Swing
Angle, and limits Revit hasn't. In the solve (`Problem::pivot_rows`) a pivoted line is F7c's four unknowns and its pivot two
rows (the point at `at`, the drawn distance along it so a turn keeps its length, on the pivot point, across the axis) and
a swing row; a pivoted plane is one unknown, its turn (`Unknown::PlaneTurn`), its axes the drawn ones turned about the axis
through `at` and carried across the axis onto the pivot point (`Problem::plane_frame_ad`), so forms, lines and nested
instances drawn on it turn with it rigidly, as the flexed copy keeps (`RefPlane::turned`, never in a file). The pivot point
is read where the solve has got to (a label that moves a crossing's plane moves the hinge) and never moved by the pivot. The
swing row is hard for a parameter and soft for the pivot's own angle, so an angular dimension may set a pivoted element's
angle instead (F7c's angular dimensions work on it unchanged). An aligned dimension to a turning plane measures each
reference's distance from it along its normal as it turns (`turned_stations`), a sketch line in it kept parallel to it, so a
form Align-locked to a pivoted plane follows it. Rows name their pivot, so over-constraint says "reference line 1's pivot is
over-constrained: dimension 1, 2 hold what it holds already" (its start Align-locked to the crossing besides), and a pivot's
parameter beside an angle label on the same line is refused the same way. A flexed copy solved again (drags, Align, marks)
reads "as drawn" through `Pivot::turned`. `Family::check_pivots` refuses a pivot on a datum or a plane that defines the
origin, on itself, on planes that don't hold its axis or never cross, limits past ±360 or past one another, its own angle
past them, a parameter that isn't an Angle, and a cycle (a pivot reading, through its point, its reference or its line's
host, what turns with it); `check_pivot_values` a type's value past the limits and `Model::check` a component's ("`Swing
Angle` is 120°; reference line 1's pivot turns from 0° to 90°"). Deleting a plane, a line, a form or a sketch line a pivot
names takes the pivot off (`forget_pivots`); a file's pivot naming what the family hasn't is left out (`dangling_pivots`).
`drag_pivot` is the rotate grip: toward a point it gives the swing (whole degrees, within 5° of 0, a limit or a multiple of
45° snapped to it, stopped at the limits) as `Edit::Parameter`, or as `Edit::PivotAngle` with no parameter; a formula's
parameter refuses. A pivoted plane can't be dragged square to itself. `drag_line_end` is T18's end grip. `pivot_marks` and
`pivot_targets` are what a view draws and snaps to. The `family` command patches `pivot` through `ref_line` and `ref_plane`
(`null` takes it off) and `solve` lists each plane's ends. FORMAT 18: a build that reads up to 17 would leave `pivot` out of the file.

In the family document (`editor/pivot.rs`), a click on a reference line selects it ("Modify | Reference Lines", Delete,
over a plane's trace beneath it). Rotation > Pivot, on a selected line or plane of the family's own, waits for a click: the
point within reach where two planes' traces cross, a line's end or a sketch's point, else the click's own point; the element's
start or end within reach, else the point along it, is what it holds. Every pivot draws a small circle with a cross; a limited
one its swing range as a thin dashed arc, always (it is the door's swing symbol, worth seeing unselected; an unlimited one
draws none, a whole circle being noise); the selected element its rotate grip at its far end with an arrow, its swing beside
it while it is dragged. Properties' Constraints show the Pivot Point, the Swing Angle with "=" (Associate Family Parameter,
`Field::Pivot`; untied, the pivot keeps the angle it came to), Minimum Angle and Maximum Angle (blank: none), each refused
with the core's words; Rotation > Remove Pivot takes it off. An unpivoted line selected shows a square grip at each end.
Out of scope: a pivoted plane dragged square to itself, the grip in {3D}, a reporting parameter reading a swing (F7e).

## The family's views

F4: the family document's Project Browser opens the Ref. Level floor and ceiling plans and the four elevations, Back, Front, Left
and Right, beside {3D}, and the view's tab and the window's title name the one shown (`Floor Plan: Ref. Level`, `Elevation:
Front`). Each is the project's own drawing of a scratch model (`family/views.rs`, `stage`), as `render {family}` and the 3D
preview make theirs: the family placed at the origin (a door or a window in its wall, a window's sill on Ref. Level, since its
axes rise from the sill, F10), the first level renamed Ref. Level and
the others taken away, each of the family's planes but Ref. Level a project reference plane there, across what the views frame
(named as it is, mapped back to the family's plane by GUID in `Staged::planes`), and four elevations outside it, Front looking
north, so its right is east, Back south, Left east and Right west, as Revit's. The mapping lives in the scratch model alone:
the project gets no element and no step from a view, and the family only the planes drawn and moved in one. A view's scale is
the one at which, fitted, its annotation and pens are their size on paper, so names read as on a sheet and grow when it is
zoomed (the wheel, about the point under the pointer; the middle button moves it). The plan is `render::draw` with, over it, each component's forms seen from above
at any height and, where a form crosses the level's cut plane (1200), its outline there in the cut pen (`render::family_plan`,
`plan_cut`, the section's slicing turned on its side); a project's plans never cut a component. The ceiling plan is the project's.
An elevation is a section's picture and drawing (`section_picture`, `section_over`): forms seen, Ref. Level a level with its name.
The window paints each view's drawing as vectors, as it paints a project's plan (`Staged::draw_lines`, `canvas::paint`; egui
tessellates it and draws it on the card where there is one), an elevation's hidden-line picture under its lines as a section's
is; picking goes through the drawing as before. A test reads the same pixels rasterized from the drawing kept
(`FamilyEditor::view_pixels`).
The planes are drawn with the rules in [views and graphics](views-and-graphics.md#reference-planes-in-views). The family's reference
lines (`Family.lines`) are drawn over each plan and elevation as the view sees them, solid in the planes' green and the thinnest
pen, as Revit's: true length where their plane is square to the view, foreshortened where it isn't, nothing for one seen end on
(`render::reference_lines`). They are owned by nothing in the drawing; a click selects one where a view draws it (`Staged::line_at`, F7d). Views are drawn on
the interface's thread, being one family, and kept until what they show changes (`editor/views.rs`).

In a family that isn't adaptive, a click selects a form (`views::form_at`: the one nearest the eye there, highest in plan; its
Properties and contextual tab as T11's) or a plane (Properties: its name, read-only for a datum; "Modify | Reference Planes",
whose Delete takes away a plane of the family's own unless something is drawn on it). Planes may lie on one another (F10c: a
window's Sill on Ref. Level): each is drawn, and where the pointer is over several
(`Views::under`, each once, nearest first), Tab also steps through them during Aligned Dimension, Align, Pick Lines and
the Work Plane dialog's Pick. Ref. Level is picked by its level. The app's Tab hook leaves Tab to the family document while it
is open.

A new door or window has Left, Right and Head reference planes sized to its default metric or imperial type.
Width sets the distance from Left to Right and EQ keeps them centred about Center (Left/Right). A window also has Sill
on Ref. Level, Align-locked to it. Height measures from Sill to Head for a window and from Ref. Level to Head for a door.
After the three solid forms, the browser lists a void extrusion on Center (Front/Back). Its four lines are locked to the
opening's reference planes. Its Cuts setting is Host. Its ends run from `-Wall Thickness / 2 - 100` to
`Wall Thickness / 2 + 100` mm. The 100 mm allowance on each side clears the concave face near the jambs of a 900 mm
opening on a 2 m radius wall. A wider opening or a tighter curve can need more depth. The solid jambs follow the faces
at the insertion point. IFC exports the authored cutter as the opening body.

The selected form is outlined, the
selected plane's trace drawn heavier. The outline is the form's own edges as the view sees them (`views::outline_edges`: each
edge between a face toward the eye and one not, and each crease between two faces toward it, where no face of the form lies in
front of it: an L's notch, a hole seen from above, a Blend's top, and an elevation's real silhouette; it is picked and boxed by
them too, FE-20). A plane of the family's own, selected, moves square to itself by a drag; a datum doesn't.

With the selection tool active, hover overlapping elements in a floor plan, ceiling plan, elevation or {3D} view.
Tab advances through the candidates and Shift+Tab goes back, wrapping at either end. The status bar shows the highlighted
candidate's name. Click to select it with the usual selection modifiers. In 2D, a drag after cycling moves the highlighted
candidate, including a form selected through another form. A double-click opens a form's sketch when that form is highlighted.
In 2D, Select Elements by Face controls whether a form's face enters the cycle. The active drawing and reference tools
keep their own picking behavior.

Reference Plane (RP, the Create tab's Datum) draws one by two clicks: in plan upright (`up` the vertical), in an elevation
`up` the way it looks, so its normal lies in the elevation's plane (`views::new_plane`); it has no name, is Weak, and is a step
of the document's history (`Draft` keeps the planes). Work Plane on the Create tab: each view has its own work plane for the
session (Ref. Level in plan, the Center plane an elevation faces), which Set sets through Revit's Work Plane dialog (T12, below); Show
tints it, all over where the view looks straight at it, along its trace where across it. {3D} has a work plane of its own too (Ref.
Level until Set, by name alone): Show draws it
into its picture over the patch the project's 3D view lays its work plane on (`workplane::patch`), what the family takes up and
300 mm round: tinted as the plans tint it, with its outline and a grid through the family's origin whose step leaves about 5 to 20
lines across it (10, 50, 100, 500 or 1000 mm, `workplane::grid_step`), depth tested against the picture
(`view3d::Image::draw_marks`, through `workplane::plane_mark`, as the project's 3D view draws its own), so a form in front of the
plane hides it and one behind it is seen through its tint.
An adaptive family's modelling view keeps its own Work Plane panel and Show. An elevation is framed on what it shows as a project's
is (`render::section_extent`), so its levels' names past their lines' ends aren't cut at the picture's edge.

FE-1: what is selected in a family that isn't adaptive is one set, the only place the selection is kept (`editor/select_box.rs`,
`Selection`): forms, planes (a datum too, as a click takes one), reference lines, dimensions, plan symbols, connectors and nested
instances (`family::select::Picked`, the core's). Each kind's accessor (`selected_form`, `selected_plane` and the rest) names the
one thing selected while the set holds exactly one, of any kind, and nothing while it holds several, so Properties, the
contextual tab, Align, Pivot, the Start and End handles and the grips act on one element as before and never on one of several;
a click and the Project Browser make the set what they select. In a plan or an elevation, a drag of the primary button that
starts on no element (nor a handle, a grip or a padlock), with no tool in hand, draws a box: left to right a window,
solid, taking what lies wholly inside it; right to left a crossing, dashed, taking what it touches too. Let go within
`canvas::STILL` (6 px each way, sketch mode's box's too) of where it began, it is no box but the click there: a slow click or a
shaky one, which egui calls a drag once held past its click's time, selects what a click would rather than boxing nothing and
letting the selection go (FE-20). It is the rule the adaptive modelling view boxes by, one for both (`geom::SelectBox` in the
core), drawn as a project's plan draws its box (`canvas::box_shapes`). Each element is boxed by what it is drawn with on screen:
a form's or a nested instance's edges as the view draws them (`views::outline_edges`, `nested_outline_edges`: an L's inner
corner, never its hull's chord across the empty corner), a plane's trace, a reference line, a dimension's line, a symbol's
strokes (in the plans, which draw symbols: `Family::symbol_mark`), a connector's place; a void, which a click doesn't pick in a
view, a form hidden for now, and what the view's Visibility Settings leave out (F8) aren't, nor does a click pick them, by a face
or by an edge, nor a drag from one take hold of them, a box beginning there instead (`Scene::hidden`, `views::form_at_among` and
`form_edge_at_among`): a nested instance's pieces they hide, which the view never draws (`views::nested_drawn`), and while
Preview Visibility is on a form they hide, which is drawn halftone, and taken as a click takes it, while it is off. Ctrl adds what
the box takes, Shift takes it away, else it is the selection; a click on an element with Ctrl or Shift adds or takes away that
one, and a click on nothing with either keeps the selection. The middle button still pans, and a drag with a tool in hand is the
tool's. A drag from an element's edge (one a form or a nested instance is drawn with, a plane's trace, a reference line, a
connector) is the element's and draws no box: it selects the element if it isn't selected, alone or added with Ctrl (Shift
leaves the selection be), and moves the selection (below), or with Ctrl copies it.
The face of a form or a nested instance that isn't
selected is the box's to begin in, so a
box can be drawn inside one, unless Drag Elements on Selection is on (below), when a face that selects is its element's as an
edge is; the face of one selected is its own either way, and draws no box (`Scene::held_face`). What a face does is Select
Elements by Face's to say (below): on, a click on it selects and a crossing box drawn inside it takes what it is of; off, a
crossing box wholly inside a face, meeting none of its edges, doesn't take the form, and a click selects by
an edge alone: a form is boxed and clicked by the edges the view draws it with. A drag from an element moves the
selection (below); a lone plane of the family's own still moves square to itself, a handle or a grip as before.
With several selected, Properties say how many (Multi-Select (N)) and show none of
their rows, the contextual tab is Modify | Multi-Select, each is drawn selected (in the views, in {3D}, and in the Project
Browser's lists), Temporary Hide/Isolate takes every form and plane selected, and Delete (the key, the ribbon's) takes them all
away as one step of the document's history: a dimension, a nested instance, a form, a symbol, a connector, then a reference
line, then a plane, each list from its end so the places of the rest hold, a datum staying and staying selected. Where one can't
go (a plane something not selected is drawn on), none does, and the status bar says why. Escape and Modify (the ribbon's) let
the selection go. What goes from the draft another way (undone, redone, changed while another tab was in front) goes from the set
(`FamilyEditor::prune_selection`); the history keeps the reference lines too (`Draft`), so Undo brings back a line deleted. {3D}
has no box: a drag there turns the view, as before.

FE-20: the selection's commands, over that one set (`editor/selection.rs`; what each finds
is the core's, `family/select.rs`). None has a key of its own in the family yet; Find (Ctrl+K) lists each on a family's tab
where it works (`BimApp::family_find_actions`, `family_find_action`), and one with nothing to work on (Filter with nothing
selected, Select Previous with no selection before this one, any of them while a form is sketched or in an adaptive family)
does nothing. None is a step of the document's history, and nothing reaches the project.

- **Filter** (the Select panel's Filter on Modify | Multi-Select; the status bar's funnel, which on a
  family's tab counts and filters the family's selection, never the project's) lists the kinds the selection holds, each with
  how many of it (`select::groups`): forms by what they are (Extrusions, Blends, Revolves, Sweeps, Swept Blends, the void ones
  apart, a file's Meshes), Reference Planes, Reference Lines, Dimensions, Symbols, Connectors and Nested Instances, in that
  order whatever the language (`Kind::rank`; sorted by name, a translation would reorder them). Each is checked to keep or
  cleared to leave out, with Check All and Check None, and OK keeps what is checked selected (`select::kept`). The list is
  the project's Filter's own (`filter::checklist`).
- **Select Previous** brings back the selection as it was before it was last let go (Escape, Modify, a click on nothing) or
  replaced by another (a click, a box, Filter, Select by ID): one set (`Selection::previous`), kept in step with the draft as
  the selection is, so what was deleted since is skipped; an undo or a redo follows each thing of it to where the step puts it
  (a form by the tag it keeps while the document is open; a symbol, a connector and a nested instance by its GUID, or with none
  yet at its place while the step left it as it was: `document::followed`), and lets go only what it can't follow. What it
  replaces becomes the previous one, so Select Previous again changes them back; Ctrl and Shift, which add to a selection and
  take from it, make no previous one.
- **Select by ID** (Manage > Inquiry, as the project's) selects, or adds to the selection, the parts a list names
  (`select::find`, which reads a list as `inquiry::find` does: ids, GUIDs dashed or not, IFC GlobalIds, separated by spaces,
  commas, semicolons or lines), and says as it is typed what it finds and what names nothing; OK waits while it finds nothing.
  **IDs of Selection** beside it shows each selected thing's id and GUID to read or copy: the one place a family document
  shows them (Properties and the Project Browser show neither). A part holds the id and the GUID its family's project gave it
  (`HasPart`). One made in the document since has no id until the family is loaded into a project and opened again (a dash),
  and is found by its GUID, which a plane and a dimension drawn there and a form sketched there are given as they are made; a
  symbol, a connector and a nested instance made since have neither yet, and nothing names them.
- **Pin and Unpin** (PN and UP) keep selected forms, reference planes and lines, dimensions, symbols, connectors and
  nested instances in place in an ordinary family. The Modify panel offers one action at a time. Pin acts on the
  unpinned members of a mixed selection. Datums always stay pinned. A move, rotation, mirror, scale, alignment or
  deletion that would change a pinned part is refused. Copies, including a paste or a Ctrl-drag, start unpinned.
  The family file stores `pinned` only when true.
- **Select Pinned Elements** (PE) is on by default. Turn it off in the status bar to skip pinned parts when selecting
  by click or box and when starting a drag. The window remembers the setting as `select_pinned`.
- **Select Elements by Face** (the toggle left of the status bar's funnel on the tab of a family that isn't adaptive, lit
  while on and crossed out while off; the window's setting, `select_by_face` in `settings.json`, on to begin with since a click
  has always taken a form by its face): on, a click on a form's or a nested instance's face
  selects it, and a crossing box takes one by its faces as by its edges, so one drawn wholly inside a face takes what the face
  is of (`views::face_in_box`, `geom::SelectBox::touches`); off, each is taken by an edge the view draws it with alone
  (`views::form_edge_at`, `nested_edge_at`, over `outline_edges`: an L's inner corner, never its hull's chord), by a click and
  by a box. Pick Lines and Mirror - Pick Axis take a form's edge by the same edges. Either way a box may begin inside the face of what isn't
  selected, and never inside the face of what is. It is of
  the plans and elevations: greyed in {3D}, which takes a form by its face either way as the project's 3D view does, and while
  a form is sketched.
- **Drag Elements on Selection** (the toggle between Select Elements by Face and the funnel, drawn as that one is; the
  window's setting, `drag_on_selection` in `settings.json`, off to begin with): off, the face of a form
  or a nested instance that isn't selected is the box's to begin in, as above; on, a drag from it is the element's, as a drag
  from its edge is, selects it (Ctrl adds it; `Scene::under`) and moves it. Only where a face selects: with Select Elements by Face off a
  face picks nothing, so a drag from one is still a box and this changes nothing. A form the view leaves out (`Scene::hidden`)
  is taken by neither. It is greyed where Select Elements by Face is ({3D}, where a drag turns the view, and while a form is
  sketched), and a tool in hand takes the drag either way.

Tests: `tests/family_box_select.rs`, `tests/family_selection.rs`; the core's in `family/select.rs`, `family/views.rs` and
`geom.rs`.

**Drag to move** (`editor/drag_move.rs`, `family/constraints/moving.rs`): in a plan or an elevation, with no tool in hand, a press on an element
(what a click there would select and the box doesn't begin on, `Scene::under`; a dimension's line; a selected symbol's strokes) and a
drag past the few points a click allows move the whole selection by the drag, in the view's plane, live, as one step of the
history. One not selected is selected first, alone, or added with Ctrl. A lone plane of the family's own keeps its drag
above, square to itself through its constraints (a label it measures to takes the new length). Planes, reference lines and forms
move through the constraints (`Family::move_by`, `Moving`): each unknown of theirs is held where it is drawn plus the move (a plane
along its normal, a line's start in the axes of what it is drawn on, a form's sketch and top in its host's axes, its ends along its
normal), those rows first, then every constraint; what is locked to what moves follows where they let it (a form's line locked to a
plane that moves goes with it), and a lock, a label, EQ or an Align lock to what stays holds it, the move refused, "Constraints are
not satisfied: dimension 2 holds what is moved where it is". A form moves its sketch where the view sees its plane flat; where it
sees it edge-on, the drag's part along the normal moves an extrusion's or a blend's Start and End together, a revolve's, a sweep's
or a reference line's refusing ("would leave the plane it is drawn on"). What is drawn on a plane that moves goes with it, and moves
by the rest of the drag alone: a form, a nested instance, and a reference line (and what is drawn on that), whether the plane moves
in a move or by its own drag (`Family::move_by`'s and `drag_plane`'s edits, `drag_move::carry_lines`). Only what the view shows
moves (`Scene::pieces`): a plan's symbol or dimension left selected stays where it is when the selection is dragged in an
elevation. A connector has no host (its place is in the family's axes), so one on a form that moves stays unless it
is selected too; a selected connector with no place of its own (an electrical device's may have none) stays where it is, and
the status bar says so as the move begins (`unplaced_connector_selected`). A nested instance (its `at` and `offset` in its host's
axes), a symbol and a connector are placed again; a dimension's line (`at`) goes with the drag, never what it measures. Only the numbers that move are written, as numbers:
one that is a formula refuses the move, the rest keep theirs (a box whose x is `W`'s moves north). A datum, a plane that defines
the origin, what a pivot turns and a form of a file's triangles stay, refusing it, and after it every type must still solve and
build, as Finish checks, and the family pass its checks if it did before (`Family::check`: a reference line off its plane among
them; the plane's own drag is refused the same way) (a form whose Align lock pulls another's side past a hole in another type is refused, naming the type).
Refused, everything is as it was and the status bar says why. The drag is as a shape handle's: made again from the draft as it was at each
step, the pointer read through the view as the drag began; a drag back where it began leaves nothing to save; Escape, Undo, Redo and
another view or tab shown give it up, everything put back. Handles, grips and padlocks keep their drags, and a drag from nothing
its box. Over something selected the status bar says a drag moves it. Shift on an element not selected neither moves
it nor draws a box, as before; on one selected it moves the selection. Known, as Align and a plane's drag have it: an arc a
constraint turns while what it follows moves is given its turn as a number, its formula lost. Shift (Ortho) keeps the move
square to the view's axes, from where the drag began: the delta is worked out in one place (`drag_move::delta`). Tests: `tests/family_drag_move.rs`, `family_constraint_tests.rs`.

**Ctrl+drag copies** (`editor/drag_move.rs`, `family/constraints/copying.rs`): Ctrl held as such a drag is let go copies the selection there
instead: the copies follow the pointer, selected in place of the originals while Ctrl is held (the
originals selected and moving while it isn't, so the preview says which), and once the button is up they are added as one step
of the history and stay the selection; the originals stay where they were. Ctrl may be pressed or let go during the drag: Ctrl as
the button comes up decides (`settle_drag`). Ctrl on an element not selected adds it first, as a move has it, and a Ctrl-click
without a drag still adds or takes away; with Ctrl, a lone plane of the family's own is copied by the same drag, not its own
(let go of Ctrl mid-drag, it moves as its own drag moves it, through `drag_plane` where a dimension measures to it, a label taking
the new length, and Constraints Not Satisfied asking where they hold it). `Family::copies` (`Copying`, `Copies`) makes the copies
where the originals are: a form with a new GUID and a new one for every line of its sketch, top and profiles (its formulas and
what is typed for it as they are, `FormText::copied`), a reference plane or line (a plane's name and a named reference, Left
through Top, being one plane's, the copy has neither), a symbol, a connector and a nested instance (the same type, a new GUID),
ids left to be given; what a copy is drawn on is the copy of it where that is copied too. A form's copy goes into the list right
after it, so the voids after it cut it as they cut the original; the rest go at the end. A dimension is copied where every
reference of it is, naming the copies: one selected (its copy selected too), or one that holds a constraint among what is copied
(a label, which keeps its parameter, so the copy is driven as the original is, but for a reporting parameter's, which holds
nothing and is one dimension's: a selected dimension's copy measures without it, and a label that would make two dimensions
report one parameter is refused where it is set, by `family`'s `dimension` and `dimensions` and by the Options Bar's Label,
while a file that holds two still opens and warns which it reads, the last, `Family::reported_twice`; a lock; EQ; an Align lock), while one that
reaches past the copies isn't, so a lock to what isn't copied is dropped. Parameters aren't copied. A datum or a
plane that defines the origin refuses the copy ("Center (Left/Right) is a datum: it isn't copied."), and so do what a pivot
turns and what is drawn on it (its copy would turn about the same point). A selection of which nothing can be copied (a
dimension alone, measuring what isn't selected) refuses it ("Nothing selected here can be copied."), the selection kept. The copies are then put
where they go by the move of them (`move_picked`), so its rules hold: edge-on, an extrusion's or a blend's Start and End
move, a revolve, a sweep and a reference line refuse; a number that would change and is a formula refuses (a copy across a box
whose x is `W`'s; north it keeps `-W` and moves its y), the refusal naming the original, not its copy: what is refused is said
from where each copy came from (`drag_move::Origin`: forms, planes, lines, symbols, connectors, nested instances and dimensions,
the core's `Named` and `Unsat::renumbered`), never by rewriting a translated message. A build's or a check's own words (free
text) are said as they are; a copy, placed rigidly, rarely meets one its original doesn't. Every type
must still solve and build and the family pass `Family::check` (one copy past `MAX_SYMBOLS` is refused). Refused, the draft and
the selection are as they were, with no step and no Unsaved mark. Escape, Undo, Redo and another view give it up as they give a
move up; let go where it began, it makes no copies and leaves no step, saying nothing (rather than stacking copies on the originals). Only what the
view shows is copied. Over something selected with Ctrl held, the status bar says a drag copies it, and while copying, that
letting Ctrl go first moves instead. The drag goes through `drag_move::delta` too, so Shift (Ortho) keeps a copy square as it keeps a move. Tests:
`tests/family_drag_copy.rs`, `family_constraint_tests.rs`.

The Modify panel's tools (`editor/modify.rs`, `family/constraints/transform.rs`), in a family that isn't adaptive. Outside sketch
mode, in a plan or an elevation, on what is selected and the view shows (a form Temporary Hide hides stays): Move and Copy by two
clicks, a start and an end, with Constrain (or Shift) keeping it square and Copy's Multiple making a copy at each click after
(each from the last, which is the original copied a step further); Rotate about the middle of what it takes (found where the view
draws it) or a centre Place Centre puts, by the angle between two rays clicked (snapped as the project's Rotate) or one typed on
the Options Bar's Angle and Enter, with Copy; Mirror - Pick Axis across a reference plane's trace, a reference line or a form's
edge clicked, and Mirror - Draw Axis across a line drawn by two clicks, Copy on at first; Scale of reference planes and reference
lines about an origin, in the view's plane alone (the depth it looks along held, a plane's up kept a way), Graphical (the origin,
a point, where that point goes) or Numerical (the origin, by the Options Bar's factor); Offset of a reference plane or a
reference line clicked, moved or copied (Copy) the Options Bar's distance square to its trace toward the side clicked, a dashed
preview where it goes. Move, Copy and Offset are the drag's move and copy (`drag_move_to`, `copy_picked`), so their rules and
refusals are those; Rotate, Mirror and Scale go through `Family::transformed` (`Transform`, `Transforming`): the planes,
reference lines and forms taken are drawn again where the transform puts them, a plane's ends and up (mirrored, its ends swapped,
so its normal is the mirror image of its own and what is drawn on it keeps its side), a line's ends, a form's sketch and top in
its host's axes, and what is drawn on what is taken goes with it (a form or a line on a plane rotated). A form whose host stays
and that the transform would take off it is refused ("would leave the plane it is drawn on"; drawn on a datum, which can't be
taken, the message says so): a form on Ref. Level turns in a plan, and in an elevation only by a half turn about a point on the
level line. Where the transform turns the host's normal over (that half turn, a mirror across the level, a form on a reference
line's face mirrored with the line), an extrusion's Start and End go to the other side (−End to −Start) and a Blend's base and
top each to the other side, a sweep refusing. In plans and elevations the points a tool takes snap to reference traces and
visible edges through `snap::among`, with the family's snap settings or the active override. Offset reads the side clicked.
Only the numbers that change are written. A formula refuses the change. A mirrored arc turns the other way
and a mirrored revolve turns from −End to −Start (a turn keeps a revolve's angles); a sweep isn't mirrored (its profile would
face the wrong way), and Scale leaves forms (a form is sized by its dimensions and parameters), its button greyed for a
selection with one, saying so. A dimension whose references are all taken goes with them; one holding a constraint between what
is taken and what isn't (a label, a lock, EQ, an Align lock), or a label or a lock whose length Scale changes, refuses it as
"Constraints are not satisfied: dimension 2 ties what is rotated to what isn't", the dimensions lit, whose Remove Constraints
takes theirs off and does it again (`Retry::Modify`), both one step; refused again, the constraints are put back and nothing is
left of either. A plain dimension between what is taken and what isn't whose references no longer face one way is deleted, as
it no longer measures. A datum, a plane that defines the origin, what a pivot turns and a form of a file's triangles stay, as on
a move; symbols, connectors and nested instances are moved and copied but not rotated, mirrored or scaled (the tool says to take
them out of the selection, or move them), and with only dimensions selected, or what is shown of the selection only dimensions,
they say what they take rather than do nothing. After each, every type must still solve and build and the family pass its
checks if it did; refused, everything is as it was and the status bar says why. Each is one step of the history. While a tool is
in hand the view shows its marks (the start, the centre, the axis, the rubber band) and the selection where the click would put
it, the status bar says what to click next, and the Options Bar has its options (kept for the session); Escape lets go of the
points clicked, then the tool; another view, Undo, Redo, and another selection (a click, Delete) start it again, Rotate's centre
found again (`modify_fresh`), and in a sketch so do Ctrl+Z, Delete and another pick (a boundary or a start that moved or went is
never used, `FormSketch::edit_seen`); a press doesn't drag or box. Rotate's Angle typed with nothing of the selection shown says
so. In sketch mode the same tools act on the lines picked (`FormSketch::edit`), in the plane's own axes: Move, Copy (Multiple),
Rotate (about the middle of the lines picked), Mirror (a line of the sketch, a reference or a form's edge, or one drawn), Scale
and Offset (a line clicked, toward the side clicked, Copy), Scale taking a circle's radius and an ellipse's radii with it
(`modify::scaled`), with Trim/Extend Single Element and Trim/Extend Multiple Elements (the boundary, then each line on the part to
keep, the project's `draw::meet` and `trim_to`) and Split Element (the line clicked cut there, the half from its start keeping
its GUID; a dimension or a lock to its end measures to the new half's end, `rebind_split`) beside Trim/Extend to Corner; a
copy is a new line with a GUID of its own, never the Axis Line. A line a sketch tool moves keeps its GUID, and its formulas go as
a moved line's do (the sketch dimensions' `driven`); a lock or an Align lock from it to what didn't move with it, added while
sketching or the form's, is released, the status bar saying how many. Outside a sketch Trim/Extend and Split Element are greyed,
saying they work on a sketch's lines; in {3D} those that pick from the view say they work in a plan or an elevation (below);
with nothing selected, what to select. None has a key yet: Find (Ctrl+K) lists each on a family tab (`modify::FIND`), and one that can't be used now says why
there, as its greyed button's tooltip does. Known: Rotate, Mirror and Scale don't take symbols, connectors or nested instances
yet, and a sketch tool doesn't refuse what a label holds while sketching (Finish solves it as before). Tests:
`tests/family_modify.rs`, `tests/family_edges_not_hull.rs`, `family_transform_tests.rs`.

In {3D} the tools whose clicks are points work on the view's work plane (Ref. Level until Work Plane > Set picks another, an
upright one to move up and down): Move, Copy, Rotate about what the plane faces, and Mirror - Draw Axis (`Tool::in_3d`). The
plane's frame is the tools' space as a plan's is (`Space::on_plane`), so `modify_3d`, called once from `family_3d`, puts a click
on the plane with `Camera::on` and hands it to the plans' `modify_click`: the edit, the typed distances and angles, the refusals
and the one step are the same. A click with a tool in hand selects nothing; a drag still turns the view. While a tool is in
hand the work plane is shown, and over the picture go the tool's marks, its rubber band and the box of each form taken where
the click would put it (`boxed`, from `family::views::form_corners`), worked out once for the draft, the selection and the
plane and only moved as the pointer moves (`Views::taken_3d`). The tool takes what {3D} draws of the selection, so a form
hidden in the view stays, and planes and lines selected in a plan before. A tool taken in another view starts again in {3D},
its points let go, or is put down there, saying why, where {3D} can't work with it. Scale, which leans on the view's depth,
is greyed in {3D}, saying so. Tests: `tests/family_modify_3d.rs`.

{3D} picks references too, though a tool's points there land on the work plane as clicked (no snap yet). Mirror - Pick
Axis, Offset and Align pick in the picture (`family::views::References3d`, made once for a draft and picked among for each
camera): a reference plane (a datum too) by the line it was drawn as, a reference line or a form's edge as drawn, near the
pointer, never one a form or a nested instance stands in front of there, and of a line partly behind the eye what shows.
The planes and lines, datums included, are drawn over the picture while a tool picks; the first near the pointer the tool
takes is lit and picked, and where it takes none the nearest says why. Mirror's axis is a plane's trace across the work
plane, kept to the line it was drawn as, or a line or an edge seen square on to it; a plane parallel to the work plane and a
line along what it faces are refused, saying why, and a line lying on it, however short, is an axis. Offset takes a
reference plane or a reference line, its trace on the plane, toward the side clicked, read where the click's ray meets the
plane through its drawn line and the way it moves (so a plane drawn upright off the work plane is clicked beside itself); a
datum or a form's edge says why not. Align (and the ribbon's) takes of each pick what a plan or an elevation would see edge
on through it (`constraints::align_ref_3d`): a plane itself where it stands square to the work plane (one level with it is
refused), a reference line its face square to the plane, a form's edge the side or end through it square to the plane, so
the move is the plan's (`align_through`: a side moved stretches the lines joined to it). Its padlock is offered where the
second pick was while a plan or an elevation sees the work plane flat (none on an oblique one), and locks the two with that
view's dimension, after Remove Constraints too. Tests: `tests/family_modify_3d_refs.rs`, `family_sketch_tests.rs`.

The Clipboard panel (`editor/clipboard.rs`, `family/clipboard.rs`) in a family that isn't adaptive, on the Modify tab and the
contextual tab: the project's panel (`crate::clipboard::panel`), Paste with its Aligned options, Cut to Clipboard and Copy to
Clipboard (a sketch's contextual tab has no room for it at 1600 pixels without folding Dimension and Work Plane, so while
sketching the clipboard is Ctrl+C, Ctrl+X, Ctrl+V and Find). Copy to Clipboard (Ctrl+C) puts what is selected on the
clipboard, Cut to Clipboard (Ctrl+X) too, taking it away as Delete does (one step of the history; what Delete refuses, Cut
refuses, nothing changed). What is held is a Ctrl+drag's copies (`Family::clip`, `Clip`), kept as a family of their own, so
the clipboard stays what was copied whatever the document does after: what a copy is drawn on is the copy of it where that is
copied too, else what the original is drawn on; a dimension comes along where every reference of it is copied (one selected,
or one holding a label, a lock, EQ or an Align lock among the copies), and one tying what is copied to what isn't is dropped and
counted (`Clip::dropped`); a datum, the plane that defines the origin and what a pivot turns refuse the copy as a Ctrl+drag
does. Each paste copies the clipboard again (`Family::paste`), so every paste has GUIDs of its own and the clipboard pastes
again and again; the copies are added at the end of each list (a form too, so a void pasted cuts what is listed before it) and
selected after, and the status bar says how many constraints were dropped. Paste from Clipboard (Ctrl+V) has the copies follow
the pointer in the plan or elevation shown, drawn as the view draws them (`paste_preview`, through `Scene::pieces`), held by
the middle of what has a size of its own (a plane's trace runs across the view, so with forms, lines or symbols it doesn't
count), drawn once for the draft, the clipboard and the view and only moved as the pointer moves (`Views::paste_ghost`); a click puts that middle where it is, through the drag's move of the copies (`move_picked`), so its rules hold: a
number the move would change that is a formula refuses it, as a Ctrl+drag's copy does; edge-on, an extrusion's Start and End
move. Refused, nothing is changed, the paste goes on and the status bar says why; Escape gives it up. Every type must still
solve and build and the family pass its checks if it did. Of the Aligned options, Aligned to Selected Levels and Aligned to
Picked Level are greyed (a family has one level, Ref. Level, which what is copied is on already); Aligned to Same Place puts
the copies where what was copied is (from any view, {3D} too, where Paste from Clipboard is greyed and Ctrl+V pastes Aligned
to Same Place); Aligned to Current View
and Aligned to Selected Views paste dimensions copied alone, without what they measure (`Clip::loose`, view-specific): each a
new dimension measuring the same references in the view shown, or in each view ticked in a dialog that lists the views that
can draw them (those where the family's checks pass with them), their labels, locks and EQ left behind (they hold in the view
copied from) and counted. Dimensions alone don't paste by the pointer or in the same place, and model elements don't paste
into views; each says so. While a form is sketched, the same commands copy, cut and paste the lines picked (`SketchClip`),
never the Axis Line, into the same sketch (the same form and part): new GUIDs, the locks and dimensions among them coming
along (to `FormSketch::dims`, an Align lock to `locks`), those to lines not copied dropped and counted, by the pointer (their
middle where the click is) or in the same place; one change the sketch's Ctrl+Z takes back. A command that can't be used now
is greyed with the reason as its tooltip (`clipboard_blocked`), as the Modify tools are.

It goes through the project's clipboard (`clipboard.rs`, [copy and paste](copy-paste.md)) where that fits. Ctrl+C, Ctrl+X and
Ctrl+V come as the window's Copy, Cut and Paste events, which `BimApp::clipboard_events` takes on a family tab as on a
project's (from `family_keys`), and the ribbon's paste asks the system clipboard for its text as a project's does
(`ask_paste`, the window's own copy once it has waited; a paste asked on one tab and answered on another is given up); `copy_to_clipboard` and `pasted_text` hand a family tab's to
`family_copy` and `family_pasted`. Find (Ctrl+K) lists Copy to Clipboard, Cut to Clipboard, Paste from Clipboard and the three
Aligned options a family can use (`clipboard::FIND`), done on the next frame as the right-click menu's are (`Request`). A copy
puts its text on the system clipboard, as a project's does: the core's (`family::clipboard::text`), marked as a family's
(`KIND`, apart from a project's, which a project's paste doesn't take for its own) with its family's name and the copy's GUID
(`Source`). A paste takes the window's own copy (`BimApp::family_clip`, `Held`) where the system clipboard's text is that copy
or isn't BIMCraft's at all; a project's copy made since is refused, saying to paste it on the project's tab (the family's
older copy isn't the clipboard's last), and a family's copy made in another window is refused, naming its family, and so is pasting into
another family's document: the copies name the first family's planes, parameters, formulas and nested families, which another
may not have, and nothing maps them yet, so a paste reads the text's source alone (`family::clipboard::source`). The clipboard
is the window's, so it outlives views, ribbon tabs and document tabs. Nothing of it is saved. Tests: `tests/family_clipboard.rs`,
`family_clipboard_tests.rs`.

### Snap overrides (FE-21)

Family tabs share the project's snap shortcuts. Type **SE** for Endpoint, **SM** for Midpoint, **SI** for Intersection,
**SC** for Centre, **SP** for Perpendicular, **SQ** for Quadrant, **ST** for Tangent, or **SN** for Nearest. **SO** disables
snapping for the next point and **SS** clears the override. Find lists the same actions, and Keyboard Shortcuts can assign a
sequence or chord to each. The status bar shows the override that is waiting.

The next point taken by a form sketch, a symbolic drawing tool, Reference Plane, Reference Line, Modify, or Measure uses the
override. In a plan or elevation, a selection or reference plane drag uses a pending override at its start. An override armed while a drag is underway applies
to the drop point. After the point is taken, the family's regular snap settings resume. Escape clears a pending override
before it cancels drawing or editing. Changing tools, views, or tabs clears it as well.

The available snap targets depend on the tool and the geometry it can see. Modify in {3D} takes its points on the work plane
as clicked. The Family Editor has no point-cloud or work plane grid override shortcuts. Tests are in `tests/family_snaps.rs`.

In a plan or elevation, Reference Plane and Reference Line snap their points to visible reference plane traces and reference
lines. The preview marks the snapped point and draws the segment to it after the first click. Hold Shift to keep the second
point horizontal or vertical from the first and snap where a reference crosses that axis. If the second point lands within
1 mm of the first, the tool keeps the first point and waits for another click. Tests are in `tests/family_draw_snaps.rs`.

**Measure** (`editor/measure.rs`; the Measure panel's button, in a plan or an elevation, not sketching) lays a ruler by two
clicks, snapped as the Modify tools' points are, Shift keeping it square, and reads it over the view and in the status bar: its
length, its angle from the view's across, and its parts across and up, in the project's units (`snap::ruler`, as the project's
Measure reads). It changes nothing; the ruler stays on show until the next first click, Escape (which lets a first click go,
then the tool) or another tool. Greyed in {3D} and while a form is sketched, saying where it works.

**Create Similar** starts the tool that makes the one thing selected, as it is: Create's Extrusion, Blend, Revolve, Sweep or
Swept Blend, solid or void as the form is; Reference Plane for a plane, a datum too; Reference Line for a reference line;
Aligned, Angular, Radial or Diameter Dimension as the dimension is; another symbol of the symbol's part; a connector of the
connector's kind; Component with the nested instance's family and type. With nothing or several selected it does nothing; a
form of a file's triangles says so, and so does a plane, a line or a dimension in {3D}, whose tools draw in a plan or an
elevation. Neither has a key yet: Find lists Measure (in a plan or an elevation) and Create Similar
on a family tab. Neither is a step of the history. Tests: `tests/family_measure.rs`.

The Work Plane dialog (T12, `editor/work_plane.rs`), as Revit's: Current Work Plane names the plane as `Planes::listed` does, with Show
(the ribbon's toggle) and Dissociate, greyed (a family's work plane is always one of its planes or lines, which forms are drawn on).
Specify a new Work Plane: Name, the family's planes as `Planes::listed` lists them; Pick a plane, a reference plane's or a datum's
trace; Pick a line and use the work plane it was sketched in, a reference line as the view draws it (`Staged::line_at`), whose host is
taken. The two Picks need a plan or an elevation, where planes and lines are drawn; in {3D} they are greyed. OK with a Pick closes the
dialog and the next click picks (the status bar says what to click; a click on nothing waits on); Escape brings the dialog back. The
view's work plane is set where the view shows the plane flat (`Which::faces`; {3D} takes any); else Go To View asks, listing the views
that do (`views::flat_views`: the two plans for a level plane, Front and Back or Left and Right for an upright one square to them) and
{3D}; Open View (or a double click) shows the one chosen with the plane set there, Cancel sets nothing. So a trace picked in a plan or
an elevation, always edge-on there, goes through Go To View, as in Revit. From a form's Edit Work Plane the dialog runs
`edit_work_plane` through the draft, as before, and the form moves with its plane; nothing is asked. While Preview Visibility is off, the solid forms the type hides are a second component of a
family of their own in the scratch model, drawn halftone, as {3D} ghosts them (not for a door or a window, whose wall holds one
opening); on, they are left out. Temporary Hide/Isolate leaves a form hidden for now out of every view; a selected plane can be
hidden (HH), isolated or hidden with every plane (HC). It keeps **one state for the whole family document**, every view showing
what it hides, a deliberate limit; Apply Hide/Isolate to View keeps it in the view shown for good (*View graphics*). An adaptive family's
plans and elevations show its test placement and nothing more (no selection, no Reference Plane, no drag); its tools stay in
{3D}, its modelling view. None of this is a field of the family or a step of FORMAT: what a view keeps is the session's.

## Sketches of forms

While a shape is drawn its numbers show by the pointer in the project's units, a line's length and angle or what the shape takes
(`editor/typed.rs`, the core's `draw::numbers`, as in the project's views): digits type the first, Tab goes to the other, Enter
or a click places the point, and Escape gives up the number before the chain. With one straight line picked its length shows on
it and in the Options Bar's Length box; a length typed there moves the end farther from the family's origin (both ends by
half where they are as far, so a centred shape stays centred; an arrow at each end that will move), and what joins it goes along
up to the first line that can take the change in its own length, so a rectangle stays one and square corners stay square
(`lengthened`). An end a label, a lock or EQ holds is passed over for the other; with both held the box is greyed. A sketch that is
there already (Edit Extrusion) opens in Modify, a click picking a line; a new one opens with Line.

F5, part of FORMAT 18. A form's profile is its `sketch` (`family/sketch.rs`): lines (`start`, `end`), arcs (`turn` degrees
counter-clockwise from start to end) and whole circles (`centre`, `radius`) in its host plane's own axes, each number a number or a
formula, each line a part of the family (an id and a GUID, `parts_now`'s "sketch line", kept by place when a form is given again,
`Form::keep_lines`) so F7 can dimension and lock it. A revolve's axis is a line of its sketch with `axis: true`, one at most. The
shorthands from before, `profile` (corners in turn), `circle` and `axis`, are read as such lines (`FormIn`), by a file of 17 or a
command, and never written; a `form` patch giving one replaces what it stands for. Built (`Form::loops`), a sketch that is one
loop of straight lines in order, or one circle, is built as a profile always was (the same triangles and IFC:
`family_sketch_tests` against `testdata/family_profiles.golden.json`, which the last build before sketches wrote); any other is solved as the
project's sketches are (`sketch::solve`: every problem named, each line by its id), arcs cut into chords 32 to a turn at the default tolerance: an outline
counter-clockwise with its holes clockwise, an island an outline again, several loops one form of several solids. A loop with holes
is capped by the constrained triangulation (`triangulation::constrained`), every ring gets its sides, and a revolve turns them all.
Only a lone circle is `round` in plan. `edit_work_plane`'s `keep` maps the sketch's points, a mirroring plane turning its arcs the
other way; `rename_parameter` and `every_formula` reach its formulas; the conservative bounds box an arc by its circle.

In the family's interactive 3D view, curves are refined after the camera settles. Clicking a form uses
the geometry shown in that view. Restaging the family after an edit preserves the chord bands of
surviving forms and nested instances.

In the family document (`editor/sketch.rs`), Create > Extrusion or Revolve, or Void Forms > Void Extrusion or Void Revolve, sketch
on the view's work plane: "Modify | Create Extrusion" and the like, its Mode (Finish and Cancel Edit Mode, green and red as
the project's: `finish_button` and `cancel_button`, which every edit mode's Finish and Cancel use), Draw (Boundary Line
and, for a revolve, Axis Line; Line, Rectangle, the polygons, Circle, the three arcs, Fillet Arc, Spline, Spline Through
Points, Ellipse, Partial Ellipse ([below](#ellipses-and-splines)) and, in a plan or an elevation,
Pick Lines: in a plan or an elevation a plane's or reference line's trace (where the type previewed puts it, as the view draws
it), or another form's edge; in {3D} another form's edge (`snap::creases`), a reference line or the line a reference plane was
drawn as, which {3D} draws while sketching, seen square on to the work plane, an edge square to it refused with a message), Modify (pick, Delete, a picked line's end dragged; Trim/Extend to Corner, TR, two lines trimmed or extended
to where they meet, each keeping the part clicked, `draw::corner`, F10a) and Work Plane (Set, the Work Plane dialog for the sketch: the plane taken, its lines go with it in the plane's own
axes; Show). The pointer snaps as a project's view snaps (`snap::among`, the same switches, guides, order and
markers, `canvas::snap_mark`) to the reference planes' traces across the work plane, where they cross, the other forms' edges
and their ends seen on it, the reference lines and the sketch's own lines (`Family::sketch_targets`). Holding Shift constrains
a line or a chained arc's endpoint horizontally or vertically in the work plane's own axes, including in {3D}; releasing it
restores free drawing. Other shapes' construction points and an arc's third point stay free.
The core's `snap::orthogonal_step` also constrains reference-plane drawing and dragging in plans/elevations, and adaptive
Line, Move/Copy and point dragging. Dragging keeps the press origin across frames and uses the work plane's axes, in the
parallel plane through that origin; a constrained snap never substitutes an off-axis point. New Line points and their preview
lie on the work plane even when the chain starts above it; Move/Copy preserves the original normal offset. Shift + middle-button
orbit remains navigation.
Chain, on the Options Bar
for Line and the chained arcs, is kept for the session: off, each starts afresh. A plan or an elevation that doesn't see the work plane flat asks Go To View, offering
those that do and {3D}: the Work Plane dialog's one Go To View (`FamilyEditor::on_work_plane`, `work_plane::Then`), the sketch
beginning in the view opened; {3D} draws on the plane where the pointer shows it. The lines are the project's sketch's
(`sketch::Sketch`, with its local Ctrl+Z), in the plane's axes. The Options Bar has Depth (End less Start), Sides, Radius and
Offset, and for Pick Lines Revit's Lock (F10a, kept for the session, off to begin with): a line picked with it on, with no
Offset and in a plan or an elevation, is locked to what it was picked from (a plane, a reference line, another form's line: what
Align would take there, `dimensions::reference_at`), the same lock Align's padlock leaves (`alignment`, written at Finish,
dropped by Cancel, its padlock shown closed beside the line, a click unlocking it); greyed with an Offset and in {3D}, where
Align isn't either. Properties the Start and End (a revolve's Start Angle and End Angle, as a selected one's Properties name
them), Material and Solid/Void. Finish checks the lines as the core does
(`family::sketch::finish_check`): open loops, crossing or overlapping lines, a revolve with no axis or a profile across it are
refused, said in the project's words with the lines shown red, the draft left as it was; then each type is built with the form,
and a fault of this form refuses it too. On success the form is in the draft, one step of its history, and selected. Cancel leaves
the draft (and so its Unsaved mark) as it was. A selected form's contextual tab has Edit Extrusion or Edit Revolve, as a double click on a form in a plan, an elevation or {3D}
(`views::form_at_3d`) does: its lines worked
out for the type shown, in the view shown if it sees the plane flat, else {3D}; a line that keeps its GUID and comes to where it
was keeps its formulas (`family::sketch::kept`), one moved holds numbers. A selected extrusion's Start and End show shape handles
in a plan or an elevation that sees its plane edge-on; dragged, they move along the normal, a step of the history; an end tied to a
parameter (a formula of one, or a dimension's label) drags that parameter, and one a lock or EQ holds (`Family::end_held`) has no
handle (below).

**Shape handles** (`family/handles.rs`, `editor/shape_handles.rs`): with one extrusion selected, solid or void, a plan or an elevation that
sees its plane flat shows a handle at the middle of each edge of its profile, outlines and holes alike, pointing out of the solid
(`handles::edge_handles`, which side by the profile's rings as built); one that sees the plane edge-on shows one at mid-depth on
each straight side it sees edge-on, unless another part of the profile hides it (`in_sight`), beside the Start and End handles.
A Blend shows its base's handles where its base is seen flat, none on its leaning sides; a revolve, a sweep and a swept blend
none. Dragged, a handle offsets its edge along its normal (`offset_edge`): each straight line at its ends slides along its own
line to meet it, one in line with it has its shared end moved with it, and an arc there still runs through its middle as
drawn and through its ends where they now are (a D's arc grows with its flat side); an arc's handle changes its radius about its
centre, its ends going out along their radii and the lines at them following them; a whole circle's, its radius. That side
alone moves: only the numbers that move are written, a number as a number and a formula as itself with the move added
(`handles::shifted`: the starter box's `Width / 2` side dragged 40 out is `(Width / 2) + 40`, folded into on the next drag and
back to `Width / 2` when it comes back to nothing), so its parameter still moves it; the rest keep their formulas. The form is
made again from what it was at each step of the drag (live, one step of the history), the pointer read through the view as the
drag began. A drag back where it began leaves the form as typed (no
step, nothing unsaved); Escape, Undo, Redo and another view or tab shown give it up, the form put back as it was (the Start and
End drag too); the form is followed by what it is known by while the document is open, never by its place. A click on an arrow
keeps the selection. Refused, the form left as it was and the status
bar saying why (an edge a dimension's label measures to drags its parameter instead, and one a lock, an Align lock or EQ holds
has no handle: below): a drag that leaves
no profile (a line turned back or of no length, or what `finish_check` refuses: lines crossing, overlapping, a loop open); one
the constraints would undo (where a family is constrained, the type previewed must flex the edge to where the drag put it, the
handles sitting where that type shows the outline); and one a type can't build, as Finish checks. Where a form's dimensions and locks put its outline,
Start or End otherwise for the type previewed than it is drawn, its Properties say so under a note naming the type (F10,
`held_forms`), its ends a dimension sets greyed as they come to: the drawn numbers stay, and its Edit tool or the dimensions
change them.

**Shape handles in {3D}** (`editor/handles3d.rs`): {3D} shows the same handles on the selected extrusion or Blend, drawn over the picture where the
type previewed puts them: an extrusion's at the middle of each profile edge at mid-depth, a Blend's base's at its base, and the
End and Start (a Blend's Second and First End) at the middle of the profile there (a Blend's top at its End), pointing out along
the plane's normal. Only those on faces turned toward the camera show (a way out that goes further from the eye is a face turned
away), and none on a form the view hides (Temporary Hide/Isolate, `temp_hidden_form`; so too in a plan or an
elevation). Each arrow has a rim of the canvas's opposite (dark on a light canvas, light on a dark one) so it reads over a
shaded form. A press on one holds it rather than turning the view (a greyed one too, doing nothing and saying why); the pointer is
read along the arrow as the view showed it when the button went down. {3D} writes nothing while the hand moves, so the scene isn't
made again under it: the held arrow follows the pointer, lit, and the status bar says what the drag would make (a parameter's
value, the End's number, the distance), and the drag is written once the button is up (a side's through the plans' own
`drag_edge_to`), one step of the history; Escape, Undo, Redo and a plan or an elevation shown give it up. A plan or an elevation
writes as the hand moves. A handle the view sees end-on (its way within about 75 degrees of the way the view looks,
`handles3d::SEEN`) can't be dragged along: it isn't drawn, as a plan draws none on a side it sees flat. Revolves, sweeps and swept
blends have no handles in any view: their shapes are their profiles' and paths', changed by sketching them again (Edit Revolve,
Edit Sweep). In every view the drag reads the pointer where the button comes up too, so a hand quicker than the frames still lands
where it let go.

**Lining up, and what stays** (`family/handles.rs`, `editor/shape_handles.rs`), what a drag lines up with and what stays where it is:

- **Lining up.** A side or an end dragged by its handle to within `shape_handles::SNAP` (8) points of something that faces its
  way lines up with it, mid-drag too: a reference plane (the datums too), or another form's straight side, Start or End
  (`Family::handle_targets`, the nearest within reach by `handles::snapped`, a plane before a side at the same place). The
  form's own sides are none of them, and nothing the view hides (Temporary Hide/Isolate) is either. A dashed line
  runs through the held handle while it is lined up, and the status bar says so. Let go there in a plan or an elevation, Align's
  padlock is offered, open, where the hand left it; a click on it locks the two, as Align's does, and the next click elsewhere
  lets it go. A drag through a parameter lines up but offers no padlock (its label holds it), and {3D} lines up with none.
- **An aligned face holds the face, not its corners.** Align and a lock write only the coordinate of a corner that moves
  (`apply_edits` through `shift_sketch_point`, as a move does): a face aligned to a plane keeps the formula that places each of its
  corners along it, so the side next to it dragged afterwards takes the corner along the aligned face and the solid keeps its
  square corners.
- **The view stays where it is.** Each plan and elevation is fitted to the room the family takes up when it is first shown at
  its size and when Zoom to Fit asks, and keeps its own frame while another view is shown (`Views::fitted`, one per view, over
  the core's `Staged::fitted` and `draw_lines_at`). While something is dragged the frame never changes, so a drag past the room
  doesn't zoom the view out under the hand; an edit that shrinks the family keeps it too. Once nothing is dragged, a family
  grown past the frame (a form sketched far off in a family that began empty, a step undone, a file reloaded) is fitted again
  (`views::holds`). Visibility/Graphics redraws the view at its existing scale and centre. Zoom to Fit frames the visible
  elements, and Previous Pan/Zoom restores the earlier frame as well as the zoom and pan. Repeating an unchanged fit
  keeps the previous step available. A move of the selection and a plane's drag wait until the hand leaves a click's few points
  (`select_box::still`), so a shaky click moves nothing.

Wherever a handle shows, it drags (`editor/handle_params.rs`). A side or an end whose place is a parameter's, through a
labelled dimension (`Family::edge_held`, `end_held`, which name a label before a lock or EQ on the same side, whichever dimension
is listed first), or an end whose number is a formula naming parameters (an End associated with `Height`), is dragged by changing
that parameter. A side whose numbers are formulas and that no label sets moves alone (above). Which is found by moving each (`drive`,
worked out once for the draft as it is): of the parameters the End's formula names, or the label on it,
those that move it over a widening range from their value (so one flat where it starts still counts), a label's first, then a
size (one that leaves the far side of the form that way where it is, or moves it the other way) before a position (one that moves
both sides one way: `Offset + Width / 2` with the box centred on Offset drags Width), then as the family lists them. A name that
isn't the family's (a door's `Wall Thickness`) is no parameter of it; where nothing the family sets moves the side, the handle is
greyed, saying so. The value is the one that puts the side or end where the hand is on the flexed family (a labelled dimension's
length after the drag, an End's new number), searched for (`solve`): secant steps from the last two places known, then a bracket
widened outward from the value the drag began at and halved, so a nonlinear formula, a continuous `if()` and one flat where it
starts are reached; an Integer parameter takes the nearer whole number, the rest a hundredth of a millimetre. A centred box's side
lands under the hand, so its Width changes by twice the drag; a side an EQ keeps the middle of moves with what the solver lets
give. The value is written as a labelled dimension's drag writes it (`Edit::Parameter`): a type parameter for the type previewed
alone, other types keeping theirs; an instance parameter its own value, the family's default for it. The status bar says the
value. Refused, the draft as it was and the status bar saying why: a parameter worked out by a formula, a reporting one, one the
instance previewed sets, a type parameter of a family with no type (these handles are greyed, and never lit), a value that turns
the profile inside out, leaves it nothing or the form no depth (whatever the parameter's kind: the profile is checked, not the
kind), one the search can't reach, and one a type that built as the drag began can't build with (which types built is read once,
at the press). Greyed handles are the only ones never lit; the handle under the pointer that a drag takes is drawn larger in the
hover colour (`handles3d::paint_arrow`, in every view). An unlabelled lock or EQ ordinarily hides the handle of the side or end
it holds. In a hosted opening's void, the held sides of its profile show grey handles. Trying to drag one says which constraint
holds it. Pinning a form hides all its handles.

### Ellipses and splines

A sketch line may be an ellipse or a spline (`FormCurve::{Ellipse, Spline, Fit}` in `family/sketch.rs`), in the fields a project's
sketch lines have (`curves.rs`), each number a formula where wanted: `{centre, radii: [a, b], angle?, span?: [from, to]}`, whole or
the part from one angle round to the other; `{control: [[a, b], …], knots?}`; `{fit: [[a, b], …], start_tangent?, end_tangent?}`,
up to `MAX_SPLINE` points. A radius below zero runs its axis the other way, a mirror's. Every form's sketch takes them: an extrusion's, a
void's, a blend's base and top, a revolve's, a sweep's path and profile, a leg of a [path on planes of
its own](#paths-that-follow-edges), a profile family's outline (Convert Lines takes them to symbolic lines and back). A whole ellipse, and a spline
that ends where it starts, is a loop, or a closed path, by itself.

They are cut into chords as they are built (`fineness::chorded`, `Curve::chorded`): each turns no more than an arc's do and strays
no more of its length, so small bends get short chords and flat stretches long ones. A finer view takes more ([curves at the view's
scale](#curves-at-the-views-scale)), and the pieces are kept as every form's are: turning the view builds nothing.
Where a line joins others into loops, a curve's chords stay longer than what a sketch joins (`JOIN`, a thousandth of a
millimetre; `sketch::outline`), its ends kept. A chord beside a corner may be shorter than `TOL`, so each edge of a loop is keyed
by the line nearest to it (`faces::Traced`), and paint on a small curve covers all of it.

**What they follow.** The ends of part of an ellipse and of a spline are vertices, joined with the lines that meet them. A dimension,
a lock or Align also takes an ellipse's centre and the ends of its axes, `Spot::Q0` to `Q270` by their angle from the first axis: an
oval's four sides, an arch's crown. In a solve, the parts of an ellipse are its centre, its two radii and its ends, tied linearly
(`Problem::oval_rows`); it keeps its angles, so half of one keeps its springing points level, and what asks otherwise is refused,
saying so. The planes and lines go where they would without it, and it follows them: jambs moved apart widen an arch and keep its
rise; its crown held to a plane, it rises; one side of an oval held carries it, two sides size it. A spline goes with its ends
(`sketch::stretched`): it stretches along x and y as they part, or, where they are too near in line on an axis they part along,
along the line between them. A side dragged by its handle takes the curve at its end along the same way. What a solve or a drag
moves is written as numbers, or added to a formula, on the curve itself (`Edit::Curve`, `FormLine::follow`).

An arch with a rise of its own: a reference plane at the springing, half an ellipse over it, and a dimension from that plane to the
ellipse's `q90`, labelled Rise (two points alone, its centre and its crown, take no dimension, as any two points don't).

In the window, a spline takes points until Enter or a double click ends it; its first point again closes it, and Finish Edit Mode
ends one still being drawn. Not there yet: Align to a curve's points while its form is being sketched (finish it first).

**Handles.** A finished extrusion's or Blend's curve has shape handles of its own (`handles::spots`): an ellipse at the ends of its
axes, which a drag moves by its radius, its centre staying (`Side { line, spot }` says which), and a spline at each point between
its ends, up to `SPOTS`. Where part of an ellipse ends at an axis, the line beside it has the handle. In a sketch a picked curve's
handles are `Curve::handles`, dragged by `draw::drag`: the lines that meet a moved end go with it; a springing point of half an
ellipse widens it, the other staying and both level; another end of part of an ellipse slides round it.

**Trim/Extend** (`draw/crossing.rs`, which `draw::meet` and `draw::trim_to` call for what isn't a line or an arc). Where two curves
cross is found between their chords, then worked out on the curves themselves. Extended, part of an ellipse goes on round its
ellipse, a spline straight on from its end, and a polyline by its last segment; where they cross as drawn comes before where they
would. A whole ellipse or a closed spline can be met but has no end to trim: the message says so, and Split opens it. A spline cut
is written through as few points as keep its shape (`curves.rs`'s `refit_with`). Detail lines, floor and region sketches use the
same code.

**In linework.** A symbol's `curve` (`family/linework.rs`, `SymbolCurve`) is an ellipse, whole or part of one, or a spline, in a
sketch line's fields with no id of its own: a component's plan and an annotation family draw it as a `line` through its points, and
its numbers may be formulas. In the window the line tool (`editor/line_tool.rs`: Symbolic Line, or an annotation family's Line) draws them
among its shapes, a spline taking points until Enter, a double-click or its first point again. **Edit Lines** (`editor/linework.rs`), on
selected symbolic lines, arcs and curves, sketches them again together on Ref. Level, with the whole Draw panel, Trim/Extend and
the handles; nothing has to close. One that comes back where it was keeps its formulas, one
changed keeps its line style, subcategory, colour and visibility, its formulas now numbers (the status bar says how many), and one
drawn takes the first's line style, subcategory and colour. An annotation family's curve also
drags by its grips where it stands, and Properties show an ellipse's numbers, each with `=`, or a spline's points. In a group or
an array a curve is moved, turned, mirrored and scaled as a line is, and a region's outline may have ellipses and splines in it.
A curve with an upright `host` is drawn in elevations and sections as a line there is, by the line tool in an elevation too; Edit
Lines takes the plan's alone. Model lines (`model_lines`) are straight still, so Model Line offers the straight shapes only.

**Join into Polyline.** A family holds up to `MAX_SYMBOLS` symbols, 256 (a title block, 20,000), and the family browser's Symbols
heading counts them, "Symbols (212 of 256)". A `line` is through up to 64 points, so a drawing of many short lines fits once those
that meet end to end are one symbol: `Family::join_lines` (`family/join.rs`), which the `family` command's `join_lines: true` runs before the
family is checked (on a family's file as well), `import_cad` runs by itself on a drawing of more lines than the family holds, and in the
window Join into Polyline does, beside Edit Lines for the lines selected and in the heading's right-click menu for all of them. It changes nothing of how the family looks: the lines are
alike in all but their points, solid with round ends, none drawn over by what is between them in another colour, and the corner a
polyline mitres stands no more than 0.06 mm of paper past the round ends it replaces (a right angle in pens up to 0.28 mm). A line
pinned, in a group, or measured to by a dimension or a lock stays as it is, and so do arcs and curves. Points that are formulas
meet where they are the same words, and the corner is held to in every type. Past the limit a family is refused, with how many
symbols it has.

## Blends, sweeps and swept blends

F6, part of FORMAT 18 (`family/forms.rs`). A form's `sketch` is always drawn in its host plane's axes: an extrusion's or a revolve's
profile, a Blend's base, a Sweep's or a Swept Blend's path. What a form is follows from what it holds (`Form::kind`,
`FormKind`): a `top` (lines in the host's axes) makes it a Blend, its base at `from` (First End) and its top at `to` (Second
End) along the normal; a `sweep` (`{profile, end?}`) a Sweep, or with `end` a Swept Blend. A profile is drawn in the profile
plane's axes (`forms::profile_frame`): x to the right of someone looking along the path, y the host's normal, its origin on
the path, so it is the same at every point of the path and the plane it is shown on is only where it is drawn (a Sweep's at
the middle of the path's first line, Revit's default; a Swept Blend's at the path's start and end). `twist` (Edit Vertices'
Twist) moves the top's, or the second profile's, first vertex on. `Family::check` (`forms::check_kind`) refuses a `top` with
a `sweep`, either with an axis or a mesh, a twist on anything but a blend or a swept blend or past `MAX_TWIST`, and a swept
blend's path of more than one line. Every line of `top`, `sweep.profile` and `sweep.end` is a part ("sketch line"), kept by
place within its group (`Form::keep_lines`); `rename_parameter`, `every_formula` and the formula checks reach them
(`Form::all_lines`). A build that reads up to 17 would drop the three fields and build a Blend as an extrusion of its base, so it
must refuse 18 as newer; a file of 17 holds none, and the step to 18 has nothing to do for them.

Built (`forms::build`, from `Family::solid`): a Blend's ends and a Swept Blend's profiles are one loop each (several, or a
hole, refused, as Revit's); a Sweep's profile may have several loops and holes. `forms::mapped` pairs two rings: each starts
at its vertex nearest the angle (about its middle, from +x) of the first ring's least-angled vertex, the second moved on by
`twist`; equal counts pair vertex to vertex, others are walked together taking the shorter diagonal each step, measured
as the turn between the two vertices about their own rings' middles (not as a length, which pairs a ring off the other's
middle across it and folds a swept blend's sides), a vertex of one held while the other's run past it (a fan, as Revit's
square-to-circle blend), so no vertex is added. A Swept Blend's end stations are its profiles exactly, so a held vertex
stays one point there. The path
(`forms::path`) is the sketch's lines chained end to end, open or closed, or one circle; a gap, a branch, two pieces, a line
of no length or a crossing are refused, naming where. Arcs are chorded 32 to a turn. At each vertex of the path the profile
is mitred along the bisector (`stations`); where a bend's set-backs either side of a segment (the profile's reach on the
inside times tan of half the turn) are longer than it, or the path turns back, it is refused ("would fold over itself").
A Swept Blend's rings are interpolated along the path's length. Every solid is closed and turned out by its signed volume
(no volume refused), capped where the path is open. A sweep's plan outline is what it covers (`forms::plan`):
along a level path the band between the profile's farthest corners to each side, whichever way it stands, else its segments
taken together (`Piece::holes` carries the hole of one round a closed path, which `render::component` draws). Any other form
not flat on a level plane has the hull of its triangles; a solid a script makes has its triangles' own outline seen from above
(`family/silhouette.rs`: an H column's flanges, a tube's hole), or their hull where it hangs over itself. A component's symbols
draw in the line style they name, in the category's pen when the project hasn't it. IFC writes the triangles as every form's (a closed face set).

Constraints (F7) reach a Blend's base and top and a sweep's path: they are `Form::plane_lines`, the sketch then the top,
whose vertices join within one group only (a base corner and a top corner over each other stay two); a Blend's First and
Second End are measured as an extrusion's Start and End. A sweep's profile lines (a Swept Blend's two profiles') are
`plane_lines` too, groups 2 and 3: each is read in its profile's plane as the path is drawn for the type
(`forms::profile_frames`, `Layout::profiles`, `Seen::profile`), which moves with no unknown, so a profile's lines are
measured among themselves alone (`check_dimensions` refuses one with what lies off its plane: the plane follows the path, as
nothing else does). Labels, locks and EQ on them flex the profile in its own axes; no FORMAT change, `{"form", "line"}`
naming a profile line as it names any other. Older builds: a project file's such dimension is left out and listed in
`left_out`, as one measuring to nothing; a family file holding one isn't filtered there (`read_family_file`), and Load into
Project refuses it (their sweep-profile check, which no `invalid_dimensions` passes), so such a family can't be loaded from
an older build until the shared FORMAT 19 to 20 step marks it. `edit_work_plane`'s `keep` maps a Blend's top too (and
swaps base and top on a plane facing the other way) and refuses a sweep on a plane facing the other way or mirrored.

In the family document (`editor/sketch.rs`), Create > Blend, Sweep and Swept Blend, and Void Forms' Void Blend, Void Sweep
and Void Swept Blend, open sketch mode with every part of the form: `FormSketch::part` (`Part::Main`, `Top`, `Profile`,
`End`) is on screen, the others wait in `parts` and are drawn grey on their own planes (`other_parts`). A Blend's tab is
"Modify | Create Blend Base Boundary" with Edit Top ("… Top Boundary", drawn on the plane at its Second End) and Edit Base;
a Sweep's "Modify | Sweep > Sketch Path" with Sketch Path, Pick Path (Pick Lines on the path), Edit Profile, Select Profile
and Load Profile (Profile families, below); a Swept Blend's the same with Profile 1 and Profile 2. A Sweep and a Swept Blend are
made a mode inside a mode (`FormSketch::nested`): Create > Sweep opens "Modify | Sweep" (or
"Modify | Swept Blend"), which draws nothing itself (no Draw, Modify, Dimension or Work Plane panel; a click in the view adds
nothing, and Find leaves out Delete, the dimension tools and the Modify panel's tools); Sketch Path and Pick Path open "Modify | Sweep > Sketch Path", Edit Profile (Profile 1, Profile 2) "… > Edit
Profile", each with the Draw panel and its own Finish Edit Mode (the path checked to chain, a Swept Blend's to have
two ends; a profile to close into loops) and Cancel Edit Mode (its lines as it began), both back to the sweep's own mode;
Ctrl+Z inside one never goes back past where it began. The sweep's own Finish makes the form, one step of the history; a part
at fault is opened in its own mode. A profile can't be edited before the path chains (said in the status bar); its plane
faces along the path, so where the view shown doesn't see it flat Go To View is asked (`enter_part`, `work_plane::Then::Part`),
listing only the views that do ({3D} where none does). Each profile's plane is marked where it crosses the path, a red dot
and its two axes (`profile_planes`), in every view. The profile is
sketched or a profile family's, a Swept Blend's two each its own (`FormSketch::profiles`; Profile families, below). Edit Vertices' Twist Left and Twist Right step `twist`. The
Options Bar's Depth is a Blend's Second End less its First; Properties show First End and Second End, a sweep no ends.
Finish checks each part (`finish_f6`), putting the part at fault on screen with its lines red, then builds the form with
every type as F5 does (`commit_form`); Edit Blend, Edit Sweep and Edit Swept Blend (and a double click) sketch it again,
each part keeping its lines' formulas where they don't move.

Left out, each a task: Edit Vertices' connecting chosen vertex pairs by hand (F6b); dimensions between a sweep's profile and
what lies off its plane; drawing a path's own lines on several planes in the window (the engine takes them; there, reference
lines or a hidden form's edges lay such a path out).

### Paths that follow edges

`family/route.rs`. A Sweep's or a Swept Blend's path may be legs in place of its sketch: `sweep.path`, each a part with an id
and a GUID (`PathLeg`), joined end to end in any order. A leg runs along an edge of another form of the family (`edge`), a
reference line (`line`), or a line, an arc, a circle, an ellipse or a spline drawn on a plane of its own (`on`), so a path may leave its plane.

- **An edge is named by the two faces that meet along it** (`EdgeRef`), by the face keys paint uses, so it is found again
  whatever size a type gives the form. `after` tells two edges between the same faces apart (an arc closed by one line): the
  face whose edge comes before, counter-clockwise round the first. Only a form's own edges can be named: not those a void or a
  join makes, nor a mesh's or Model by Code's. A form followed is built before anything cuts it, and needn't be shown.
- **How the profile stands** is the first leg's to say: its y out of `on_face`, one of the edge's two faces (the first named,
  without it), its x out past the edge. From there it is carried along the path by the least turn at each bend, mitred on the
  plane that halves it. Once the path has left its first plane it may no longer stand square on the faces further on, which
  `validate` warns of, a line a form, with the legs, the angle (`Route::leans`) and whether standing on the first edge's other
  face would lay it flat all the way, as a roof's slope does for its eaves and rakes. A closed path that would come back turned is refused, saying
  where and by how much, as is one that crosses itself, turns back or follows itself through other sweeps.
- Moving or copying a sweep alone leaves it on the edges it follows; copied with them, its copy follows theirs.
- **In the window** (`editor/path_edges.rs`), Pick Edges on Modify | Sweep and Modify | Swept Blend opens a mode of its own in
  {3D}: the edge under the pointer lit, a click adds it or lets it go, Tab takes the whole edge of one of its faces, then of
  the other. Reference lines are picked the same way, drawn while there are any, so one drawn on each of several work
  planes lays out a path across them. The first edge's upper face carries the profile, drawn there at once; Other Face
  changes to the other. A first edge let go leaves the profile standing as it did (`keep_standing`). Each of a Swept Blend's profiles stays at the end it was at, also where its first edge is let go and the
  path then runs the other way. Lines drawn for the
  path go once an edge is picked. The Options Bar counts the edges and says how far the profile leans; the status bar says when
  Other Face lays it flat. A form or a reference line a sweep follows can't be deleted without it. The edges and the
  path are worked out once a change (`refresh_path`): the pointer and the camera only read them.

A **Swept Blend's** path is any open chain, drawn or followed: its profile changes evenly along the whole length
(`Run::parts`), mitred at each bend at the size it has there, which is also the size checked against folding. A closed path is
refused, having no ends for two profiles. A side only the second profile makes has one key along the whole path
(`FormFace::TopSide`), so it is painted whole and no path can follow the corner between two stretches of it.

FORMAT 22 holds them. Tests: `family_route_tests.rs`, and the window's `tests/family_path_edges.rs`.

## Profile families

`family/profile.rs`. A family of category `profile` is a flat cross-section and nothing else, as Revit's Profile families are:
its `profile` lines, arcs, ellipses and splines (`FormLine`s, numbers or formulas over its parameters) drawn in its own x and y, mm, closing into
loops round its origin. The orientation is fixed for every user: the host's face lies along y and the shape stands out
toward +x, away from the host, +y up. It carries no material (whatever sweeps it names one), and `Family::check`
(`check_profiles`) refuses forms, connectors, nested instances and the component options on it, and a type that
sizes it into no loops or no area, naming the type. An empty profile is one being drawn and is refused only where it is
swept. An arc or circle is cut into chords none shorter than twice what a sketch joins (0.002 mm) where it allows
(`sketch::chorded`), so a CAD detail's 1/16" eased edge or 1/8" hole isn't refused as points too close to tell apart. Its lines are parts of the library, as a form's are (`Family::sketch_lines`); `rename_parameter` and the formula
checks reach them. No other family has `profile` lines. The Family Editor carries them (`FamilyEditor::profile`), through its
undo too, so a profile family opened there and loaded back keeps its outline; a project never places one as a component.

`Family::profile_regions(type, seeds)` works its loops out for a type, its parameters seeded, as a sketched profile's are
(`forms::profile_loops`). Its users:

- **A family's Sweep** names one in place of profile lines of its own: `sweep.family` (`ProfileUse`) is `{family, type,
  params?, offset?, angle?, flip?}`, the profile family nested in the host (`nest`) by its name there, one of its types, its
  parameters set by numbers or formulas over the host's (as a nested instance's are, `Family::seeds`), and where its origin
  goes on the profile plane: mirrored across its y axis when `flip`, turned `angle` degrees counter-clockwise about the
  origin, moved by `offset` (x across, y up the plane). `Family::used_profile` works it out for the host's values and
  `forms::build` sweeps it as it sweeps drawn lines. A sweep has its own `profile` lines or a `family`, never both. A Swept
  Blend's second profile is its `end` lines or a family's too, `sweep.end_family`, each of the two one outline; two sizes of
  one profile family are paired line to line, so equal corners run straight (`forms::check_kind`). The family named must be nested, a profile family, of that
  type, and set only parameters it has; a profile family is swept, never placed as a nested instance.
  In the Family Editor (`editor/sweep_profile.rs`), Select Profile on Modify | Sweep (Select Profile 1 and 2 on Modify |
  Swept Blend) lists <By Sketch>, the profiles the
  family nests and the active project's, with a filter over a long list. One of the project's is copied into the family at
  Finish, or by Edit Profile, which opens the family's copy over the sweep being made, never the project's; Cancel, or
  another pick, takes an unused copy out again. Where the family nests a profile of the name otherwise, the project's is
  listed too, Properties say they differ, and picking it asks Family Already Exists with the count of sweeps. Load Profile
  reads a file and picks it. A pick that can't be worked out is refused with the reason; its outline shows on the profile's
  plane, its origin ringed, before Finish. Lines drawn wait while a profile is picked (`FormSketch::profiles`, a step of the
  sketch's own history) and go at Finish, which says so. Properties' Profile group, while the sweep is made and on a
  finished one, sets the offsets, angle, flip and the profile's own sizes, each number with "=" (`nested::NestedRows`). A
  profile loaded again without a size a sweep sets lets it go and says so (`profiles_reloaded`).
- **Wall sweeps** name a profile family of the project (`walls/sweeps.rs`, [levels, walls and roofs](levels-walls-roofs.md)).
- **Mullion types** may name a profile family's type in place of a rectangle (`MullionProfile::Family`, [curtain walls](curtain-walls.md#profiled-mullions)).
- **Rails** of a railing type name a profile family of the project and its type (`RailPart.profile`, `railings.rs`,
  [levels, walls and roofs](levels-walls-roofs.md)); Edit Railing picks one from the project's profile families.

**Balusters and Newels** (category `baluster`) are what a railing type's posts and balusters are shaped by (`PostPart.family`,
`railings/uprights.rs`, [levels, walls and roofs](levels-walls-roofs.md)), never placed as components. New Family starts one as
a square base, a turning (a revolve) of its own length and a square top that takes up the rest of `Height`, which the railing
sets.

### Picking a profile

A profile is universal: any tool that takes a profile may take any profile the project has. A family records nothing of what
it is for, the template it was started from least of all, so no tool leaves a profile out of its list. One function lists them
for every tool, `family::profile::choices`: each type of each profile family as a `Choice` (family, type), by family and type
name, one not drawn yet included (it is refused where it is used, with the reason). A profile reads as `Family : Type`
(`Choice::label`), and a label is turned back into its profile by looking it up in the list (`family::profile::named`), never
by splitting it, so a family's or a type's name may hold ` : `. Whether the project has a profile is asked without the list
(`family::profile::has`).

The window picks a profile through one module, `crates/ui-egui/src/profile_pick.rs` (`Profiles::of` a model): a tool's Options
Bar (`bar`: `Profile:` and a drop-down whose list is as wide as its longest name), a row of a type's
properties (`row`, under a first entry where the row may have no profile, as a mullion type's Default (Rectangular)), and a
placed piece's type selector in Properties (`card`). Wall: Sweep's Options Bar, a wall sweep's Properties, a fascia type's
Profile and a mullion type's Profile use it; a tool that takes a profile adds a call, never a list of its own. A Sweep in the
Family Editor names a profile nested in its own family, so its list is its own.

### A profile's dimensions, Align and locks

A profile family's outline is dimensioned, aligned and locked as a form's sketch is (F7b), so a profile is made parametric
the way Revit's Profile family is: its lines locked to its reference planes, the planes dimensioned and labelled with its
parameters, and each type flexes it. A dimension names a line of the outline `{"profile": guid}` and a point of one
`{"profile": guid, "point": "start" | "end" | "centre"}` (`DimRef::Sketch(PROFILE_SKETCH, line)` and `DimRef::Point`;
`PROFILE_SKETCH` is the same GUID in every profile family, as a datum's is). The solver never sees a profile as such:
`Family::profile_twin` is the family with its outline the sketch of one form, an extrusion on Ref. Level of GUID
`PROFILE_SKETCH`, so the profile's x and y are the plan's, and `check_dimensions`, `check_dimensions_for`, `solve` and
`flexed` of a profile family are its twin's (their words say "its profile" where the twin's say "form 1"), the flexed twin
coming back through `Family::from_profile_twin`. `profile_regions` reads the flexed outline, so a wall sweep and a family's
Sweep of the profile take each type's (and each sweep's `params`') size. Nothing solved is stored: the file keeps the outline
as drawn. A line the `profile` given again no longer has (by GUID; given by place, lines keep theirs) takes its dimensions
and pivots with it (`forget_profile_lines_gone`), and `dangling_dimensions` reads the outline's lines.

The Family Editor opens a profile family as its twin (`FamilyEditor::of`), so its outline is one form in the plan view and
every sketch tool, the Dimension tool, Align and the padlocks reach it; `FamilyEditor::stored` gives the outline back when
the family is saved or loaded into the project (`command`). Tests: `family_profile_constraints_tests.rs` (a 1x board locked
to its planes, 3/4" by 3-1/2" and by 7-1/4"), and the editor's in `editor.rs`.

Formats: a profile family, `sweep.family`, a wall's `sweeps` and a dimension's `profile` reference are FORMAT 22's, which a
build that reads up to 21 refuses as newer. A file of 21 holds none of them and needs no step.

### A profile's symbolic lines and CAD

A profile family's `symbols` are its symbolic lines (Revit's lines a profile draws but never builds: a cornice's blocking,
a mullion's detail): lines and arcs, numbers or formulas over its parameters, which `profile_regions` never reads. A section
whose line cuts a wall sweep square to its run, within its length and not where a door or a window stops it, draws the
profile's symbolic lines there, placed as its outline is (its offset and flip, sized by the sweep's type), in its
line style and colour, or the projection pen without one, over the cut (`walls::sweeps::symbolic`, drawn by `render::section_base`). A cut that isn't square, a plan, the 3D view
and a vertical sweep draw none.

`import_cad` with `family` (Import CAD in the Family Editor) explodes a DXF into a family: `as: profile` adds its lines, arcs
(kept arcs) and circles to a profile family's outline, which builds, and `as: symbolic` adds its lines and arcs to the family's
symbols; its polylines and splines come in as runs of lines, a symbol's of up to 64 points each, and more lines than a family holds have those that meet joined. `layers` picks the layers brought in, `at` and `angle` place
the drawing's origin, `units` or `scale` read it as a plan's import does, and points and texts are left out and counted. It
goes through `family`, so each line gets its id and GUID and the whole is checked: a drawing whose lines can't make the
outline is refused and nothing changes. Tests: `profile_cad_tests.rs` (a board drawn in inches, and, ignored, a user's
cornice by `BIMCRAFT_CORNICE_DXF`), and `wall_sweep_tests.rs`.

`convert_lines` is Revit's Convert Lines: the GUIDs given, of profile lines or of symbolic lines and arcs, each become the
other kind, their numbers and formulas kept (an arc's worked out for the family's first type, or `type`); the dimensions
and locks on a line converted go, a symbolic line leaves its group (one left empty goes, with its array), and an outline that no longer closes is refused in a user's words ("converting this
line would leave its outline open"), not the sketch's. `dxf_layers {path}` reads a drawing's
layers (each one's entities and lines, and whether its file shows it) and brings nothing in.

A profile's symbolic lines go with its outline as its dimensions and locks size it (`Family::symbols_following`, applied by
`flexed` to the profile and to its twin): a point drawn as numbers on a corner of the outline stays on that corner, and one
on a reference plane of the family's own that moved goes with the plane (with each, where moved planes cross); a corner
moved by a formula rather than a lock doesn't carry it; a point drawn by a formula is the formula's, and an
arc, a text, a dot or a fill stays where it is drawn. Sections draw the symbolic lines so flexed. A profile's views are
framed on its lines, its own planes and its origin, a quarter of their size round them (an inch at least), so a 3/4" board
fills the view (`views::profile_room`).

On screen a profile's Create tab is Revit's Profile template's: a Detail panel with Line and its Subcategory beside it
(Profiles, the outline: Line opens its sketch, a new one of GUID `PROFILE_SKETCH` when the profile has none; Symbolic Profile
Lines: Line draws a symbolic line in the plan), Detail Component and Detail Group greyed, then Dimension (Aligned, Angular,
Radial, Diameter), Text (a note in the plan, which a sweep's section doesn't draw), Datum and Work Plane, and no Forms, Model
or Connectors panel. A click on the outline picks the one line under it (`Family::profile_line_at`), before a plane lying under
it, Ctrl adds lines and Shift takes them away, and only the lines picked show their arrows; a click on a symbolic line picks it. Lines selected are Modify | Lines: the Subcategory drop-down
(blank for a mix; choosing one converts the lines of the other kind), Edit > Convert Lines (every line selected) and Edit
Lines (the outline's sketch again, Modify | Place Lines), and the outline's Visibility Settings, all running on the draft
(`editor/document.rs`, `editor/extrusion.rs`). Properties reads Lines (n) and their Subcategory. None of the outline's twin
shows: no Extrusion Start or End, Depth, Work Plane, Material, Solid/Void, Cut, Join or Paint; the family's own Properties
keep Shared and OmniClass, without Work Plane-Based, Always Vertical, Cut with Voids, a room point, Cut in Views or Default
Elevation; the browser lists Profile Lines and Symbolic Profile Lines.
Insert > Import CAD opens a dialog (`editor/cad_dialog.rs`) listing the drawing's layers by `dxf_layers`, each Profile
Lines, Symbolic Lines or Don't Import (a layer with lines starts as Symbolic Lines, as an import lands on Symbolic Profile
Lines; one with none, or hidden in its file, is left out), and its units; OK runs `import_cad` for each kind, origin to
origin, as one step of the draft's history. Tests: `tests/profile_align.rs`.

### Profile templates

A new profile starts from a template, as Revit's New Family offers its profile templates (`profile::PROFILE_TEMPLATES`,
`template_notes`, `template_family`; the wording is BIMCraft's own). `family` with `template` makes one: category profile,
one type, Standard, unless `types` gives others, and the template's notes; it refuses a family of that name already, another
category, `symbols` given with it, and a template loaded from `path` or `definition`. No template draws an outline or adds a
plane: each one's notes stand beside the centre planes, which cross at the origin a sweep places, and are text, which a
sweep's section never draws (it draws lines only).

| Template | Notes |
|---|---|
| Profile | none: blank |
| Profile - Hosted | Host Face on the vertical plane, above and below; Host to its left (the host on the left, the profile toward +x) |
| Profile - Reveal | Wall Face on the vertical plane; Wall to its right (a reveal is cut into the wall) |
| Profile - Mullion | Center of Mullion (the grid line, x = 0) beside Center (Front/Back), the panels' plane at y = 0, which the datum names; Interior above, Exterior below, and that curtain panels stop where the outline crosses Center (Front/Back) |
| Profile - Rail | Rail Centerline and Rail Top |
| Profile - Stair Nosing | Tread Surface and Riser Face, and "Draw the nosing in this quadrant" below the tread, in front of the riser |

The Family Editor frames a template's notes as it frames an outline (`views::profile_room`). In the desktop, New Family lists
Profiles among the categories; picked, its templates follow under it, indented, Profile first, and OK opens the one picked
(`BimApp::new_profile`). The start page's New Family menu gives them as a menu of their own under Profiles. Tests:
`profile_template_tests.rs`, `tests/family_open.rs`. Revit's Profile Usage, which each template also sets, has no field here.

Left out, each a task: a profile family's usage (Revit's Profile Usage, which filters pick lists);
a profile's own type parameter on the host (a Family Type parameter of category profile); a CAD file kept whole in a profile
(one insert, not exploded) and detail items nested in one; symbolic lines' constraints and their own Visibility/Graphics
subcategory; symbolic lines aligned and locked themselves (they follow corners and planes, as above); Arc Length
dimensions; placing the drawing elsewhere than origin to origin from the dialog.

## Truss families

`family/truss.rs`. A family of category `truss` draws a truss's webs and nothing else: the roof gives a truss its outline, the truss
type its lumber, the family where the webs go ([trusses](structure-and-mep.md#trusses)). It is never placed, swept or nested.

`webs` are `[{bottom, top, repeat?}]`, parts of the library with ids and GUIDs: how far along the truss a web's foot is on the bottom
chord and its head on the top one, each a number or a formula. How high an end is, is never said: it is where the chord is. So a web
from one chord to itself can't be written. Without `repeat` a web is drawn once and measured from the truss's start; with it, it is laid
in every panel and measured from the panel's lower end.

Every truss family has four length parameters, which each truss sets for itself as it reads the family (`webs_drawn`) and which take no
formula: `Span`, bearing to bearing; `Peak`, how far along the top is highest; `Height`, how high it is there; and `Panel`, the length of
the panel being laid. That is not the truss type's Longest Panel, which is the most a panel may be. Their values in the family are the
sample truss it is drawn against. A family's own parameters and types work as any family's do. A web that is off its truss, or its panel, at the family's own values is refused
(`check_webs`); one that is off a truss in the project is left out of it, and the truss has a note.

In the Family Editor (`editor/truss.rs`), New Family > Trusses opens the sample truss in its plan, drawn as seen from its side. The core's
`family/truss/sketch.rs` turns the webs into lines (`truss_twin`) and back (`from_truss_twin`), as a profile's outline is. **Web** draws lines, and In
Every Panel beside it says whether they are drawn once or repeated. A line drawn, moved, mirrored or pasted is held to the chords
(`settle`): each end goes to the chord it is nearer to, at its share of the stretch it is on, so a line to the middle of a slope is
`Peak / 2` and ends there on every truss. Near a quarter, a third or a half it takes that, and near another web's end it takes that web's. A repeated web is drawn
in the panel next to the peak, tinted, and shows thin, grey and dashed in the others. The view is the plan to the program, and is named Elevation: Front. A web's Properties are its two ends, where a number typed stays the
number, and In Every Panel. Another Span, Peak, Height or Panel in Family Types shows the webs on another truss: a Peak equal to the Span, one slope.

FORMAT 85 holds them. A truss type of a file of 84, which named one of four built-in layouts, takes the ready-made family of that
layout, and its project is given all four. They lay what the layouts did, but for a Fink or a King Post where the roof has no single peak (a level
top, a hip end): the layouts drew a Howe there, and the families go by where the top is highest, with a note. Tests: `truss_tests.rs` (which lays the old layouts beside the families), `family/truss/sketch.rs`, and the window's `tests/truss_family.rs`.

## Face tags

Every triangle of a built piece knows which face of its form it is (`Piece::faces`, one per triangle, each an index into
`Piece::keys`; none, untagged), so a face can be named across flexes and edits that keep the sketch's lines. The keys
(`FormFace`, `family/faces.rs`) are keyed by the sketch: `"start"` and `"end"` (an extrusion's `from` and `to` caps, a blend's
base and top, a path's start and end, a part revolve's two ends), `{"side": L}` (the side profile line `L` sweeps, by its GUID:
an arc or a circle is one face, every chord its line's), `{"side": L, "along": P}` (a Sweep's or a Swept Blend's side as it
goes along path line `P`), `{"top_side": T}` (a blend's side made by top line `T` alone, where the vertex mapping holds a base
corner), `{"edge": i}` (a profile whose lines have no GUID, by the line's place), `{"cut": G, "face": …}` (a face made by a void or solid
cutter `G`, with its original face key inside) and `"all"` (a mesh form, an adaptive one, a door's generated equipment's sides, or a side no line
is found for). Where the shapes have no key, a face is `"all"`: a blend's or a swept blend's top line without a GUID (there is
no top edge by place), and the faces a cutter without a GUID makes (two such cutters couldn't be told apart). A swept blend's
`{"top_side": T}` carries no `along`: its path is one line. A piece lists only the keys its triangles use (`faces::prune`): a
full revolve has no `"start"` or `"end"`, a flush void's face that made none of the slab's is not listed. A host's voids cut the
host's own forms. Nested pieces keep their own keys. A nested cutter's opening is keyed by the placed instance and the void
inside it. These face tags are derived from the triangles on each build.

Where they come from: `Form::loops_tagged` (and `forms::profile_loops`, `one_loop`) key each ring edge by the line it lies along
(`faces::Traced`, by `sketch::along` on the chorded lines); a path's segments know their line (`forms::Path::lines`). The
builders (`family::sweep`, `family::revolve`, `forms::blend`, `forms::sweep`, `forms::swept_blend`) return a `kernel::Mesh` with
`faces` and `keys`, tags filtered in step with what has no area. A cut goes through `csg::subtract_tagged` (each polygon keeps
its triangle's tag through every split; `subtract` is it untagged, the same triangles): `MeshKernel::cutter` wraps a void's keys
as `Cut` under its GUID. `MeshKernel::solid_cutter` does the same for a solid's original faces. `MeshKernel::cut` joins
them to the piece's. An untagged cutter's faces are `"all"`. An untagged
piece leaves the result untagged. Placed, mirrored or nested pieces keep their tags (their triangles map one to one). Tests:
`family_face_tests.rs`.

## Painted faces of a form

A form's faces may be painted, each by its key: `Form::paint`, a list of `{face, material}` (`FormPaint`, unknown keys
refused), written only where a form has some. `face` is a `FormFace` and `material` a material of the library or a material
parameter of the family, the same rule as the form's own `material` (a type's value of the parameter is what a build paints).
`Family::check` refuses a face painted twice, an empty or unknown material, and more than `MAX_PAINT` faces; the `paint`
edit refuses a void, and paint a form has when it becomes a void is dead, dropped as below.
The materials go wherever a form's material goes: `Family::materials` (so a favorite family, Insert from File and
`adopt_materials` bring them), `material_refs_mut` (a file holds the material's GUID), `rename_material` and
`rename_parameter`, and a material painted on a face is in use.

A build never splits a piece, which would open the closed solids sections and plans cut: `Piece::paint` holds one material
per entry of `Piece::keys` (an empty name, unpainted; an empty list, nothing painted), set at the end of `Family::build`
(`Family::paint_of`), and kept in step with the keys wherever they go: placed, mirrored, nested (a nested instance's pieces keep
their own family's paint), and a void's `{"cut": G, …}` faces alike. Paint is surface only: the 3D view's `Solid::Mesh` takes a
colour and a texture per triangle (`skins`, from `view3d::piece_skins`), so the processor's picture, the card's mesh and glTF
show it, and a project's paint of a whole component lies over it. Cut patterns and edges, IFC and schedules keep the form's
material; a painted face's surface pattern in projection is below.

A face key must still match its role in the form (`Family::has_face`). A profile side names a profile line, and a sweep
side can also name the path line it follows. A top side names a line of the second profile. A positional edge names a
profile line without a GUID. A mesh has only `all`. A blend's unnamed top lines and a cutter without a GUID can also
produce `all`. A cut face requires a void or solid that still cuts the form by order or by an explicit relationship.
The face named in the key must belong to the cutter's original geometry. What a build makes hangs on a
placed instance's values too, so a face only some instances have (a void an instance parameter lowers into the form) keeps its
paint, and Paint lays it from a click on that instance; paint on a face no instance has paints nothing. Paint on a face the form
no longer has is dropped, never kept: the engine drops it after any command that changed a painted family
(`Family::drop_dead_paint`), in that command's step, so deleting a sketch line or a void takes the paint of its faces with it
and one undo brings both back; `Model::read` leaves it out of a file and lists it in `left_out` (`/families/Box/forms/0/paint/1`),
and so too an entry whose material the file doesn't hold, or one this version can't read (a face key or a field of a newer
build's: `family::unread_paint`), each by its place in the list as the file had it (`Family::drop_paint`). A command's paint is
still read strictly. FORMAT stays 22. Readers through 21 refuse the file. Earlier readers of 22 report the paint fields
as left out. Saving there drops the paint.

`family {name, paint: {form, face, material}}` paints one face (the form by id or GUID; refused unless the form has that face),
`material: null` takes that face's paint off and `face: null` with it all the form's; a form patch's `paint` gives the list
whole. Paint the engine drops from a family is said in the command's reply, as a component's is: `paint_dropped` holds
`{family, at}`, `at` the paint's place (`/forms/0/paint/1`). Paint that names a face the form has but no build of it shows is
kept, by the rule above: `"all"` on a form that isn't a mesh (whose faces are its caps and sides), or a side of a line whose
form became another kind that makes no such side. `Model::component_face` names the face of a component under a point on its surface (its nearest triangle facing that
way), what a click in a 3D view finds. The family document has Paint (PT) and Remove Paint on the Modify tab's Geometry panel
(`editor/paint.rs`): {3D} opens, the Options Bar picks the material, and a click on a form's face paints it (a part {3D} stages
keeps its form's GUIDs), one step of the document's history. Tests: `family_paint_tests.rs`, `tests/family_paint.rs`.

## Painted faces of a placed component

A component's single faces may be painted in the project (`paint.rs`): `Component::face_paint`, a list of `{form, nested?,
face, material}` (`FacePaint`, unknown keys refused, written only where a component has some). `form` is the form's GUID,
`nested` the GUIDs of the nested instances from the component's family down to the family the form is of (none, the family's
own form), `face` its key and `material` a material of the library, which a file holds by its GUID (`lib_refs_mut`). Each built
piece knows its form's GUID and its whole nested path, shared or not (`Piece::form`, `Piece::path`; `Piece::nested` is still the
shared part of it), and `Model::component_face` names all three of the face under a point. `params["Paint"]` is as it was:
`all` for a whole component, named faces for a system element.

- **The command.** `paint {id | ids, form, nested?, face, material}` paints one face of each (the form by GUID, or the id of
  one of the family's own forms), again on the same face replaces it, `material: null` takes it off and `face: null` with it
  all that form's; a face the form hasn't (`Family::has_face`), a void, a missing form or nested instance, or a key it doesn't
  take is refused. `Model::check` refuses a face listed twice, an empty or unknown material, a void and more than
  `MAX_FACE_PAINT` (`MAX_PAINT`) entries (`paint::check_faces`).
- **Shared nested instances.** A shared nested instance is an element of its own
  (*Shared nested instances in a project*, below), so its faces are painted on it: `paint {id: <the nested element>, form,
  face, …}`, `nested` then from it down. What it paints is held by its host, the component, under the whole path (the element
  itself is never written to a file), so it is there after the file is read again. The host's own path through a shared
  instance is refused, naming the element to paint. `Model::face_owner` gives the element a click's face is to be painted on,
  and the rest of the path below it.
- **Which paint shows.** In the 3D view (`view3d::component_skins`) and glTF, a face the project paints wins over the whole
  component's `all`, which wins over the family's paint, which wins over the form's material. `view3d::painted` leaves
  components to it.
- **What paint follows.** It is a field of the element, so copies, arrays, model groups placed from a type and Insert from File
  carry it; a mirror keeps it (its keys are GUIDs). Whether a face is still there is read from the family alone
  (`paint::face_alive`): a type change within the family keeps it (a face no type builds paints nothing); another family, or a
  reload or an edit that takes the form, its line or its void away, leaves a face it no longer has, and the engine takes that
  paint off in the same command's step (`Session::drop_dead_face_paint`), so one undo brings both back, and the command's reply
  says what went: `paint_dropped: [{id, form, nested?, face}]`, and a model group type's component as `{model_group, member,
  form, nested?, face}` (the member by the id it has in the type), whether or not a group of it is placed. `{"edge": i}` names
  a line without a GUID by its place in the form's sketch, so where a command leaves that form's lines otherwise than they were
  (one put in or taken out, the order turned, or one moved: `Family::edge_print`), the paint keyed so, a project's
  (`paint::edges_moved`) and a family's (`Family::drop_paint_since`), is dropped in the same step, rather than kept on what may
  be another line. The desktop doesn't show a command's reply, so `paint_dropped` is for scripts and agents.
- **A file.** `Model::read` leaves out, and lists in `left_out` by its place in the file's list (`/elements/100004/face_paint/1`),
  an entry it can't read (a face key or a field of a newer build's: `paint::unread_face_paint` makes it an entry naming nothing
  first), whose material the file doesn't hold, whose form, nested instance or face the family hasn't, that repeats a face
  before it, or that comes past `MAX_FACE_PAINT` (`Model::drop_dead_face_paint_read`, a model group type's members too). FORMAT
  stays 21 (its note in `model.rs`).
- **The desktop.** In a project's 3D view, Paint (PT) on a component paints the face clicked, on its shared nested element
  where the face is one's (`orbit.rs`, `paint_component_face`); Remove Paint takes that face's paint off, and where the face has
  none of its own, the whole component's `all`, as it did. IFC writes no paint, as before.

## Painted faces in projection

Cut patterns stay the form's material's, and an unpainted face shows none, as before. A face a component's paint covers (its
own paint, `all` or its family's) shows its material's surface pattern where it faces the view within a degree:

- *Plans*, at Fine detail, as a floor's top shows its own (`render::PaintedTops`): a face facing up between the cut and the
  view depth, the fill pattern (or the material's built-in surface hatch) over it, less what a higher piece of the component
  (its triangles that face up and reach over the face, so a hole through it covers nothing, and an island in that hole still
  does; a piece of no triangles, its outline less its holes), or a higher face of its own piece, covers
  (`component_geometry::up_faces`). An upright component's lattice starts at its family's zero and turns with it.
  A plan checks the material and the view range before clipping. During a single draw it can reuse visible rings in family
  coordinates for upright copies with the same shape, base elevation and paint. When the view omits a piece, the component tilts or a project void cuts it,
  the plan uses the placed pieces. The cache holds at most 128 entries and 64,000 points.
- *Sections and elevations*, as lines of the drawing over the hidden-line picture, as walls' and roofs' are
  ([surface patterns in elevations](views-and-graphics.md#surface-patterns-in-elevations)). Each triangle of a component carries the
  material its face is painted (`Tri::paint`, one more than the material's place in the library; 0, none), set with its colour
  from the same per-face skins (`view3d::component_skins`), so the frontmost triangle says it itself, and copies, cuts and the
  scene's updates keep it with the triangle. It lies in what was `Tri`'s padding (a triangle is still 128 bytes), and the
  card's mesh doesn't read it. A ready-made surface pattern of lines shows there as a fill pattern does.
- *Known limit*: a face sloped more than a degree from the view's (a roof-like top, a chamfer) shows no pattern in a plan; a 3D view's surfaces show the material's texture, not its pattern.

Tests: `component_paint_tests.rs`, `component_paint_plan_tests.rs`, `tests/component_paint.rs`.

## Family options

A family's options are those of Revit's Family Category and Parameters dialog (`family/options.rs`), each a flat field of
`Family` left out of a file while it holds its default, so no `FORMAT` step: an older build leaves a field it doesn't know
out of the file (`lenient.rs`) and opens it, the family then as it was before the option was set (cut by its category, its
room its insertion point's, no classification). `family {name, options: {…}}` merges what it is given over what the family
has, `null` taking one back to its default, and every reply that shows a family carries `options` with all eight, defaults
too (`Family::options_json`); a dry run lists the ones it would change in `changes.options`. A family file holds them flat,
as a project does, and `path` reads them back into `options`. **Cut Host with Voids** belongs to a host's loaded nested entry
(see *Nested families*). The family document edits them (T5b, `editor/options.rs`) in Family Category and
Parameters' Family Parameters table (Parameter | Value, Revit's order, under the category list and its filter) and in
Properties' Other group when nothing is selected, both in the draft, so the dialog's visit is one step of its history and
Cancel puts back what it began from; it sends them back whole when it loads or saves. Room Calculation Point turned on
starts at the insertion point, 300 mm up (so the room is the insertion point's until it is moved); a coordinate a formula
gives is shown, not typed over. Enable Cutting in Views is a tick beside By Category: ticked, the category's rule decides
and the tick shows it, greyed. OK or Apply runs `Family::check_options`, and what it refuses (an OmniClass number that
isn't digits and dots) is said in the dialog, which stays open. Turning Work Plane-Based off while a component of the
family is on a plane is refused by the project on Load into Project, said in the document.

- `work_plane_based` (off) lets a component of the family be hosted on a reference plane of the project, and
  `always_vertical` (on, Revit's default, and allowed off without `work_plane_based`: a wall-hosted family has it too) keeps
  one on a sloped plane upright; off, it tilts with the plane (*Work planes*, below). A door's or a window's family is never
  work plane-based, and the option can't be turned off while a component of the family is on a plane.
- `line_based` (off), a detail item's alone (a Generic Annotation with `scale_with_view` off): its instances are placed by two points and its instance `Length` is the
  distance between them ([detail items](detail-items.md#line-based)).
- `default_elevation` (0, mm): the height over its level a component of a family that isn't work plane-based is placed at
  when `component` is given no `offset` (Revit's Default Elevation); finite and within `MAX_COORD`. A component placed keeps
  its offset, so changing it moves nothing. An adaptive one (`Model::placed_by_points`, by `component` or `adaptive_place`)
  never takes it: Revit places it by its points alone.
- `cut_with_voids_when_loaded` (off): its components' voids that cut a host may cut a selected project element, once Cut Geometry
  names them (*Cut Geometry in the project*, below); while it is off, the cuts made sleep. The loaded-entry option
  **Cut Host with Voids** controls nested cuts inside the family.
- `shared` (off) makes the family a shared nested family when another nests it (*Nested families*, below).
- `cut_in_views`: none, a section cuts the family's forms as its category says (`Category::cut`); `true` or `false`
  overrides that. `Family::cuts_in_views` is the one place that decides, for a component's solids in the 3D scene
  (`view3d.rs`), the components a section cuts (`render.rs`) and a family door's or window's forms, which their category
  always cut before.
- `room_calculation_point`: `[x, y, z]` in the family's axes, mm, numbers or formulas that read only its length
  parameters (a door's or a window's `Wall Thickness` too), worked out for each type by `Family::check` (finite, within
  `MAX_COORD`) and renamed with them. `Model::component_room_point` places it with the component (mirrored, turned, moved,
  its height included), else takes the insertion point, and `Rooms::component` finds the room on the component's level
  whose volume holds it, as Revit's point has to fall inside the room's volume: its boundary at its walls' centre lines
  holds it in plan (whatever the project measures areas at, as #280 counts components too), and its height lies from the room's bottom (its level plus `base_offset`) up to its top (its
  `top_level`, else its own, plus `limit_offset`), both ends included (`Rooms::room_holding`; the first by id; none outside
  every room, or over or under it, as a ceiling luminaire hung over a room's top). The starter wall devices
  (the outlets, the switch, the distribution board, the data and voice outlets, the patch panel: `fixtures.rs`) have a
  point as Revit's do, `ROOM_POINT_OUT` (150 mm) in front of the wall's face at the middle of their height, so one on a
  wall's face is in the room on its side however rooms are measured; a component without a point is where its insertion
  point is, as before. It is the one rule for which room a component is in: `elements` (and `element_json`) gives each
  component's `room` (its GUID; left out outside every room) with its `room_number` and `room_name`, schedules show them
  as Room Number and Room Name, and `load_points` counts outlets and luminaires by it. IFC keeps every component contained in its storey, as before, and
  adds one `IfcRelReferencedInSpatialStructure` for each room's `IfcSpace`, listing the components in it, after every other
  entity, so the rest of the file is as it was (`ifc::export_with` without them is the test's oracle); the import finds the
  storey by containment and passes the references over. Doors and
  windows have no From Room and To Room: a door's or a window's point is stored and checked but placed nowhere.
- `omniclass`: `{number, title}`, plain text, no table bundled: the number digits in groups between single dots
  (`23.30.20.17`), at most 64; the title one line of at most `MAX_TEXT`. `elements` shows it on each element of the family,
  and IFC writes one `IfcClassification` named OmniClass, an `IfcClassificationReference` for each number and title, and an
  `IfcRelAssociatesClassification` to the type objects of the families that have it (to the occurrence where IFC4 has no
  type object for its class). The import doesn't read it back yet.

## Work planes

Revit's Edit Work Plane and work plane-based families (T4, T13). In a family, `edit_work_plane {family, form | ref_line,
host, keep?, dry_run?}` puts a form or a reference line on another of its planes (a `host` by name, id or GUID, as forms take
it), building a `family` patch, so its checks, dry run and one undo step are the `family` command's. By default it moves with
the plane, as Revit's does: a form keeps its profile and its `from` and `to` in the new plane's axes, a line its ends (taken
from the old plane's axes to the new one's), and what is drawn on the line's planes follows. With `keep` it stays where it is:
a form only on a plane parallel to its old one (facing either way), its profile mapped and its depth moved by the distance
between the planes (negated and swapped facing the other way; a formula is kept and wrapped, `(…) + d`); a line only on a
plane it already lies on. A mesh form has no work plane to change. `host` may also be a name, as the Work Plane dialog lists it
(`"Reference Line 1 : Vertical"`, `"Reference Plane : Left"`) or a plane's own (`Planes::by_name`).

The project has reference planes (`hosting.rs`, `ReferencePlane`, category `refplane`): drawn by `reference_plane {start,
end, up?, name?, level?}` as a family's are, along a line with an `up` (the vertical by default, so a line drawn in plan makes
an upright plane), their own axes x along the line, y `up` made square to it, z the normal, the origin `start`, so what they
host moves and turns with them. A plan draws an upright one as a dashed line; `move`, `copy`, `rotate` and `mirror` take its
ends and its `up` (each end keeps its height). A name is one plane's.

A component of a work plane-based family may be hosted on one (`Component::host`, a `Hosted`: the plane, `uv` its insertion
point in the plane's axes, `offset` its Offset from Host along the normal). The host is a `HostRef` tagged by kind
(`{"plane": guid}`), and a face is another kind beside it (*Place on Face*, below); one on a level has no host, its level
its work plane. `uv` is the truth: after every command `Model::settle_hosts` works the component's `at` and `offset`
(Elevation from Level, over its `level`, its Schedule Level) out from it, so whatever reads a component's `at` reads where it
is, moving or turning the plane moves it, and a level moved under it changes its Elevation from Level and leaves it on its
plane. A command that moves the component itself (`move`, `copy`, `rotate`, `mirror`, `modify` of `at` or `offset`) moves its
`at`, which is taken onto the plane (straight down or up, along the normal for an upright plane) as its new `uv`. `component
{…, host: {plane: name | id | GUID}}` (Place on Work Plane) takes `at` [x, y] straight onto the plane (an upright plane needs
[x, y, z], taken along its normal), `offset` as its Offset from Host and `level` as its Schedule Level (by default the
highest level at or below it; Revit lets it change, and the component stays where it is); `edit_work_plane {ids, host}` puts
components on a level (at their plan point, on it) or a plane (taken onto it; from another plane, its Offset from Host kept).
Deleting a plane deletes what it hosts. Turning a plane about the vertical turns what it hosts with it (`settle_hosts`
adds the turn of the plane's line in plan to the component's `angle`, unless the same command turned the component too).
`Model::check` refuses a host that isn't a reference plane and one on a family that isn't work plane-based.

`Model::component_placement` is the one place a component's family axes are put in the model, for the plan, the 3D view and
its graphics card's copies, sections, bounds, rooms and IFC: upright, turned `angle` about z, unless it is on a plane that
isn't level and its family isn't Always Vertical; then it tilts by the least turn that takes the vertical to the plane's
normal, so on a level plane both are the same and `angle` still turns it about its own z. Tilted, its plan outline is the
hull of its triangles seen from above and it draws no plan symbols; a hosted component isn't banded by height
(`derived.rs`), since its family says whether it tilts. Adaptive components (`Model::placed_by_points`: frames of their own, or an adaptive family's
test placement) take their frame from their own points: `component_placement` places them upright, as before, whatever they
hold, `settle_hosts` never moves them, and `Model::check` refuses a `host` on one ("adaptive components take their place from
their points"), so `component` and `edit_work_plane` can't put one on a plane. `elements` gives each component's `work_plane` (`Level : Level 1`, `Reference Plane : Ramp`) and `offset_from_host`
(its host's offset, or its height over its level), which `modify` also takes; component schedules have Elevation from
Level, Work Plane and Offset from Host besides Level, its Schedule Level. IFC keeps it in its Schedule Level's storey, its
`IfcAxis2Placement3D` taking the tilt as its Axis and RefDirection; the project's reference planes aren't exported. FORMAT
18 holds this change: a build that reads up to 17 would stand a tilted component upright and lose its plane; a file of 17
holds neither.

A component on no plane may lie tilted too (`Component::tilt`, two unit directions square to each other: its family's x and z
in the model before `angle` turns them about the vertical), as an imported bolt through a brace does. `component_placement`
reads it first, so the plan, the 3D view, sections and IFC place it as they place one on a plane; none, the component stands
upright, and an upright one writes nothing. `Model::check` refuses a tilt that isn't two square unit directions and one on a
component with a `host` or placed by its points, which tilt it themselves. Rotate turns it with `angle`; Mirror reflects it
(its directions' y the other way, beside `mirrored`). `Model::shape_key` keys a component's shape by the values its family
reads only, so a plan of thousands of tilted copies of few shapes builds each shape once and places its corners
(`Components::corners`) for its heights and outline, and the 3D view takes its placed triangles without an outline
(`Components::solids`). FORMAT 21 holds it: a build that reads up to 20 would leave it out and stand the component up.

The desktop's Component tool, placing a work plane-based family, shows Place on Work Plane and a Placement Plane (the plan's
level, or a reference plane of the project) on its Options Bar, and for any family Rotate after placement, which selects what
it placed and starts Rotate about its point. Properties shows a work plane-based family's component's Schedule Level,
Elevation from Level (read only on a plane), Work Plane and Offset from Host; another's, as Revit's level-based ones, its
Level and Elevation from Level (the same `offset`). Selected work plane-based components (not adaptive ones) have Revit's
Work Plane panel on their contextual tab: Edit Work Plane opens the Work Plane dialog (T12) on them, naming the first one's plane,
and runs `edit_work_plane {ids, host}`: Name puts them on a level or a named reference plane, Pick a plane on the face of a wall,
a floor, a ceiling or a roof clicked in the 3D view (`Model::face_role`), Pick a line on the level of a line clicked; their
Offset from Host is kept, and there is no Pick three points, Offset or Dissociate for them. One component is moved to the point
clicked on another host with Pick New Host (below). The Reference Plane tool (`Tool::ReferencePlane`: RP, the `reference_plane`
command's alias, as Revit's; Architecture > Datum's Ref Plane, beside Set, where Revit's Work Plane panel has it; Find or
Create Similar) draws an upright plane through two clicks in plan. A 3D view's work plane may be a reference plane of the
project, which it then follows (T12, [views and graphics](views-and-graphics.md)). Picking a sloped plane in plan and drawing
planes in sections are not here.

### Place on Face

Revit's Place on Face (T16): a work plane-based family's component hosted on a face of a wall, a floor, a ceiling or a roof,
`host` `{"face": {"element": guid, "face": role}}` (`HostRef::Face`). No option of its own: Revit lets a work plane-based
family take a face as its work plane, and its face-based families' voids that cut the host are read from the voids
themselves (below). A face is named by what it is to its element (`FaceRole`, paint's names): a wall's `exterior` (to the left of
start to end) or `interior` side, a floor's, a ceiling's or a roof's `top` or `bottom`; never by its triangles, which every
join, opening and shape point renumbers. `uv` is in the face's own terms (`Model::face_at`, `face_uv`): on a wall's side
`[along, up]`, mm along its location line from its start (as a door's offset) and up from its own base (as a sill), the
face found at that station (out from the centre on an arc), so a wall moved, turned, made thicker or of another type takes
it along; on a floor's, a ceiling's or a roof's face `[x, y]`, the plan point, the face's height found again under it (the
piece of a shaped floor, the roof's slope, the underside by its type's thickness or variable layer), so a change of offset,
slope, thickness or type lifts and tilts it. `move`, `rotate`, `mirror` and `copy` of a floor, a ceiling or a roof take what
is on its faces with it (`relocate` and `duplicate`, `face_hosted`); a wall's need nothing, but a mirrored or copied wall's
are put as far from its other end, turned and mirrored (`side_mirrored`), and a flipped wall's go to its other side, the
same face. Deleting the host deletes them. One its face no longer reaches (the floor's outline made smaller, an opening
cut there, a wall shortened) stays on the face's plane carried on (`HostAt::on`) and `Model::warnings` names it, as Revit
warns of a lost association; `check` refuses only a face its element doesn't have. `settle_hosts` looks at what a command
changed, what points at it and what the walls, floors, ceilings and roofs among those host, so a level moved moves what is
on its walls.

Always Vertical is one rule, `hosting::vertical_z`: on, z stays up on every host, a ceiling's underside too; off, z is the
face's normal, so it tilts with a slope, stands out from a wall and hangs from an underside. On a floor's, a ceiling's or a
roof's face it then tilts as on a plane; on a wall's side `angle` turns it from the face's level direction (`HostAt::across`,
to the right of someone facing the wall), about z or the normal, so it turns with its wall, and following the face its y
goes up it. `component {…, host: {face: {element, face}}}` takes `at` [x, y] onto a floor's, a ceiling's or a roof's face
and [x, y, z] onto a wall's side ([x, y] alone is refused there), with `offset` along the face's normal.
Past a wall end, placement and moves follow the continuation of the line or arc. The component keeps its position
and the off-face warning above applies. On an arc the station follows the turn nearest the middle of the wall.

`edit_work_plane {ids, host: {face: …}}` puts components on one. Work Plane reads `Floor : Generic - 200mm : Top`, `elements`
gives `host_element` and component schedules a Host field. Always Vertical is a component option: an annotation family is 2D
and has no sloped host to stay upright on, so its row is shown greyed.
IFC keeps the placement and writes no host relation (IFC4 has
none for an element that fills nothing). FORMAT 18 holds this change: a build that reads up to 17 knows no `host`, and a file
of 17 holds none.
The desktop's Component tool offers Place on Face beside Place on Work Plane: in plan it places on the top of the highest
floor or roof of the level under the click, in a ceiling plan on the underside of the lowest ceiling (`Model::face_in_plan`),
in the 3D view on the face clicked (`Model::face_role`). A wall's top and ends, the faces of other elements and of linked
models are not here.

A face-hosted component's voids cut its host (T16b), as a Revit face-based family's do: each void of its family that cuts
the host (`cuts` `both`, the default, or `host`), whatever its place in the family's list and whatever it overlaps (F10d's
rule, as a door's in its wall; `Family::face_voids`), and reaches into its host makes an opening, a recess or a penetration
there; a `forms` void cuts the family's own forms alone. Before, a `both` void listed after a solid it overlapped cut the
face no more (T22's order rule, which F10d dropped for walls only); Place on Face came with 18, so no file needs a step.
There is no option: any face-hosted component's such voids cut, whatever
`cut_with_voids_when_loaded` says, which permits an explicit project Cut Geometry tie to a wall. A nested family's host switch is on its loaded entry
(*Nested families*, below); and a work plane-based family's
void that cuts none of its forms is not warned of as cutting nothing. `Model::face_voids` gives a component's voids placed
where it stands (mirrored, on its face's frame), `Model::hosted_voids` those of everything on a host's faces (found through
the lookup's referrers, so an edit of the component or the host makes the other again in the 3D scene). A wall's go with its
doors' and windows' (`walls::host_voids_in`) through `view3d::wall_solids`; a floor's, a ceiling's and a roof's solids
(`view3d::slab_solids`) go through the same `cut_by_voids`: each solid a void's box reaches becomes its triangles less the
voids (`csg::subtract`), a `Solid::Mesh` a section cuts, and every other host and solid is left as it was, so only hosts
with such voids pay for csg; should cutting fail, the host is drawn uncut. `view3d::layered` splits a cut slab's piece into its
type's layers (each the piece within that layer of the uncut slab), and a section draws the layers of a cut piece that still
has two upright sides (`render::quad`). A plan, which sees a floor's or a roof's top, draws the hole a millimetre under its
top face (`render::slab_holes`), its edge and the floor's surface pattern left out of it; a ceiling plan likewise just over a
ceiling's underside; a plan's cut through a wall clears it where it passes through the voids, as a door's do. IFC writes an
`IfcOpeningElement` for each component whose voids reach its host (`view3d::reaching_voids`), its body the voids as closed
face sets in the host's frame, and an `IfcRelVoidsElement` to the `IfcSlab`, `IfcRoof`, `IfcCovering` or `IfcWall`. Nothing
new is in a file for an automatic host cut. Cut Geometry in the Family Editor edits relationships between forms.

### Cut Geometry in the project

In Modify > Geometry choose Cut Geometry (GU). In a plan select a wall, floor, roof, ceiling or component, then the
component that supplies the voids. The tool draws the cutters' outlines and insertion marks so that a family made only
of voids can be picked. Uncut Geometry removes a cut even when the cutter no longer intersects the target. Esc releases
the first pick, then exits the tool. Cut Plan keeps its shortcut CU.

`cut_geometry {target, cutter}` takes element ids or GUIDs. Enable Cut with Voids When Loaded in the cutter's family
and give it a void whose `cuts` is `host` or `both`. Together the voids must remove more than one cubic centimetre of
the remaining material. A void already cutting its face host needs no explicit cut. Curtain walls and walls used as
curtain panels cannot be cut this way. Changing a cut wall to a curtain type suspends the cut until the wall
has a plain type again. You can still remove a suspended cut with Uncut Geometry.

The target stores each cutter's GUID once in `void_cuts`. Moving a cutter away or disabling that family option suspends
its cut until it applies again. A component supplies its own authored voids even when another component cuts its solids.
`uncut_geometry {target, cutter}` or deleting either element removes the relationship. Copying both elements together
links the copies. Saving, reopening and undo preserve the relationship.

If a project void splits a painted component face, the surviving pieces keep that face's paint. A new surface inside the
opening has no family face key. It uses the form material unless the whole component has project paint (`all`).

IFC writes an opening on each product whose material the tool removes, including shared parts of an assembly. Import
keeps the opening on that product even when another occurrence occupies exactly the same space.

## Column families

A family of category `column` is a column of any shape, such as a porch column with a base and a cap, filed with the project's
own columns. Its check asks for a length parameter named `Height`, each instance's own (no formula, not reporting): what its
levels make. New Family > Columns starts one with it, its shaft locked to both of its levels.

A column family has two levels, seen in its elevations: its base level, which is Ref. Level (shown as Base Level), and its top
level (`Family::top_level`), a plane of its own marked `level`, `Height` over the first by a labelled dimension. What is locked to
the top level, or reads `Height`, stretches with it; dragging it changes `Height`. `Family::settle_levels` gives one to a family
drawn without it (a plane `Height` already holds there becomes it), when a command makes it and when the Family Editor opens it. The
Family Editor doesn't delete it, and a list of `ref_planes` that leaves it out keeps it.

- **Placed** by the `column` command with `family` (and `type`), which the Column tool passes when the Type Selector's pick is
  `Family: Type`; the Component tool doesn't offer it. It is an `Element::Component`, so shapes, sections, the 3D view, picking and
  painting are a component's, kept by the same caches.
- **From level to level.** `Component::top_level` and `top_offset` hold its top; `offset` over `level` is its base (`base_offset`
  in `modify` and in its JSON). `Model::settle_hosts` (`hosting.rs`, `column_settled`) sets its `Height` after each command that moved
  a level or changed it, so instances of one height share one shape. Held to a level, `Height` is refused in `params`; `height`
  lets the top go and sets it. Levels and offsets are each column's own, never a type's; schedules list them (Level, Base Offset,
  Top Level, Top Offset), for the project's own types of columns too. A family filed as something else later lets its columns' tops go, each as tall as it stood.
- **Filed as a column**: `Model::filed_category` says `column` for schedules, takeoffs, `elements`, `tag`, `clash`, Filter and the
  desktop (whatever picks elements by category asks it, not `Element::category`; its own JSON still says `component`);
  `graphics::component_category` for Visibility/Graphics and Object Styles. IFC writes `IfcColumn` and `IfcColumnType`.
- **Cut in plan** at the cut plane with the walls and the other columns (`family_column_cuts`, `render.rs`): poché, one outline
  with a wall it stands in, a wall's layers stopping at it. What stands out from the cut under it, a base or a plinth, is seen
  (`under_column_cut`); a cap over the cut isn't. Both are worked out once for a shape and a height of cut (`ColumnCut`), kept with
  the shape (`Derived::column_cut`) and placed for each column.
- **To a family and back**: `modify {id, family, type}` puts a column of the project's own types on a family, `{id, family: null,
  type}` takes it off; it stays the same element, id and GUID.

Not yet: attaching one to a roof or a floor, its bounding rooms, the arrows at its ends in a 3D view. A family of category
`structuralcolumn` is a component as tall as its own parameters say, held to no top level: the Structural Column tool, the steel
list and the rebar are of the project's own structural columns. Its project parameters are the `component` category's.

## Plan symbols

A family's `symbols`, of any category, are what its plan draws besides its forms, in its own axes: each is exactly one of a
`line` (up to `MAX_PROFILE` points), an `arc`, a `text`, a `dot` or a `fill`, with `visible` (a yes/no parameter or a formula)
and `color` for any. `Family::marks` works them out, for a type's values, as `Mark`s: a `Mark::Line` (an arc as chords of
`ARC_STEP` degrees; a label as a `Mark::Label`, lettered with `font.rs` by `lettering` where it is drawn), a `Mark::Dot` or a
`Mark::Fill`; `Family::marks_tagged` gives each with its subcategory and its colour (`Tagged`). A `text` is `{at, height, value, align?}`: capitals `height` mm
tall, `at` the middle of the line, started, centred or ended there (`Align`); `{Parameter Name}` in `value` reads that parameter
(`said_text`: a number as plainly as it reads, a material by its name), an unknown name or an unclosed `{` is refused by
`Family::check`, and the lettered text is at most `MAX_TEXT` characters. `at` is the middle of the line of text vertically, and `align`
sets the horizontal anchor. A `dot` is a `Circle`, drawn solid in ink. Everything
numeric is checked finite and within `MAX_COORD`; a label's height and a dot's radius must be above zero.

A `fill` is one filled area, `{sketch, type?, pattern?}`: its `sketch` is the lines round it, each a form's sketch line
(`FormLine`: `{start, end, turn?}`, an arc when it turns `turn` degrees, or a circle, `{centre,
radius}`; numbers or formulas, each with its id and GUID). It is a drafting filled region's sketch held in the family's
expressions: `Fill::shape` evaluates the lines to the project's `SketchLine`s and solves them with the project's own
`sketch::solve`, so a family's region closes, nests and is refused exactly as a project's (the same 0.001 mm `sketch::JOIN`
for ends that meet; an arc stays an arc). An older file's `rings`, closed rings of points, is read as the straight lines
round them (`FillIn`). Which of the other two it takes depends on what the family draws on, and `Family::check` refuses the
wrong one:

- A **component** family's is a plan mark. It takes `pattern`, the project's fill pattern by name (drafting or model, as a filled
  region type names its patterns), or none for solid; one the project lacks (a family loaded into a project without it) is filled
  solid and the view notes it (`Drawing::notes`). Up to `sketch::MAX_SKETCH` lines, nested as a drafting filled region's
  sketch is: a loop inside another is a hole in it, a loop inside a hole an island; lines that don't close, cross or enclose
  nothing are refused for each type, naming the symbol and the project's problem (`symbol_region_tests` holds a family's
  region and the `filled_region` command to the same answers). A model
  pattern starts at the family's origin and turns with the component. A plan draws a family's fills first, under all its lines
  (`render::marks`), each outline less its holes, painted by the drafting region's own painter (`render::paint_regions`: the
outline less its holes in `triangulation::pieces`' triangles, as a floor's top, corner to corner so no crack or sliver shows
round a round hole, triangulated scaled up for details under a millimetre); SVG,
  PDF and DXF (a solid fill as a HATCH) take them from the drawing as they take a filled region.
- An **annotation** family's is drawn on its paper (`family::annotation`, `render::annotation_marks`). It takes `type`, the
  project's filled region type (`Solid Black` without one, `Masking` to hide what is under it), solved and painted by the same
  code as a component's and a project's.

A region's `style` (the symbol's line style) draws its sketch's lines as its boundary, as a drafting region's lines are; without
one the boundary is Invisible lines, as Revit's default is.

A symbol's `color` (`[r, g, b]`, as a filled region type's colours) draws its lines, lettering, dot or fill in that colour
instead of ink; in an annotation family, instead of its line style's, filled region type's or text type's. A view's override of
the element, its category or its subcategory (Visibility/Graphics or a filter) still wins where it sets a colour
(`Look::dress`): its line colour recolours lines and lettering, its fill colour a dot and a solid fill, and halftone fades them
all; a patterned fill's lines, as a filled region's patterns, take only halftone. So a luminaire draws its quadrants yellow
under a black outline, and a filter that colours sockets red still does.

A symbol's `line` and `arc` may name one of the project's line styles (`style`, as `Hidden Lines`): a plan draws them in its
pattern, pen and colour, the symbol's own `color` over the style's. A style the project lacks, or none, is the category's line.

A symbol may name the subcategory of its family's category it is drawn in (`subcategory`, by its English name, any case:
`Opening` for a door or a window, or one the family defines; `Family::check` refuses a name neither has, saying which there are);
a view hides and restyles it apart from the rest (Doors > Opening, [views and graphics](views-and-graphics.md)). The starter
doors' swings and the windows' opening lines are in Opening. A selected symbol's Properties pick it from the category's
subcategories and the family's own.

A solid form may name one the same way (`Form::subcategory`, a built-in one of its category or one of the family's own, any
case); `Family::check` refuses a name neither has, and refuses one on a void, which is never drawn (made a void in the Family
Editor, a form leaves the one it had). Its pieces carry the key (`Piece::sub`, a nested family's under its own category), and its
lines take that subcategory's object style and a view's row of it, under the filters and the element's own override, as a
symbol's do: its outline in a plan, its cut in a section (outlined on its own, not run together with the component's other
cuts) and in the family's own plan (`render::family_plan`, in the subcategory's cut pen where the rest keep the cut pen). A view
that hides the subcategory leaves that form out of the plan, a section's cut, and the 3D view's and sections' and elevations'
pictures, and draws the rest of the component; its category hidden hides all of it. In those pictures (hidden line, shaded) a
form's solid takes the view's row of its subcategory for its edges' colour, as its element's row colours them; they draw no pens
or line patterns, a category's or a subcategory's, so the Object Styles' pens, colour and pattern don't reach them, nor shaded
faces. IFC export doesn't write a form's subcategory. A selected solid form's Properties (Identity Data) pick it from the
category's subcategories and the family's own, and a rename or a Delete in the family's Object Styles follows into the forms
drawn in it as into the symbols (`family_form_subcategory_tests.rs`, `tests/family_subcategories.rs`). It rides format 21.

A family defines subcategories of its own (`subcategories`, `crate::subcategory`), as drafting tools do: each `{name,
projection?, cut?, color?, pattern?}`, its pens (none: its category's), its colour (none: ink) and its line pattern (one of the
family's own line patterns by name; none: solid) the style it starts with in a project that hasn't got it. `Family::check`
refuses a blank name or one of more than 100 characters or lines, a name twice in any case, a name of one of its category's
built-in subcategories (a door's Opening), a pen that isn't one, a pattern the family hasn't got, and more than 64.

Line styles and subcategories share the family's `line_patterns` table. File > New > Family starts it with the project's
starter patterns in the project's language, excluding the grid patterns. A family can carry up to 256 patterns. In Object
Styles the picker uses single-line names without surrounding spaces and reserves Solid for a line without a pattern.

When loading a family, `family::styles::bring_in` imports the patterns needed by its line styles. `Model::merge_line_patterns`
also imports patterns named by subcategories, including those of nested families. The project keeps its definition when a
name already exists. Unused patterns stay in the family, so loading a family cannot restore an unused pattern that the
project deleted. A subcategory merged from a family the project got any
other way (a library insert, a scratch project) brings the pattern its style names the same way (`Model::merge_subcategories`),
so nothing a style draws with is lost. Its key is its category's and its name in lower case (`lighting:lens`,
`subcategory::key`); `Family::subcategory_key` finds a built-in one first. A nested family's are its own, under its category.
When a family is loaded or reloaded (any command after which a family defines one the project hasn't got: the engine's
`Model::merge_subcategories`), its subcategories merge into the project's (`Model::subcategories`, `{category, name}`): one the
project has of that category, by name in any case, keeps the project's style and its name as first brought; one it hasn't is
added with the family's style, kept among the Object Styles where it isn't its category's. So two families naming Lens share
one Lighting Fixtures > Lens, and reloading a family whose Lens changed leaves the project's Lens as the project set it. Undo
takes a load's subcategories back with it. A family deleted leaves its subcategories in the project; nothing purges them yet.
The family document's Object Styles (Manage) edits them: its own rows are under its category's, a name to type and Delete on each, the name typed, the
pens, colour and pattern picked (Solid or one of the family's patterns; the category rows, which change the project, pick among
the project's); New adds one by the name typed, Delete takes one away and a symbol or a form drawn in it goes back to
its category, and a rename follows into the symbols and forms drawn in it. They are a step of the family's history, not the project's,
and reach the project on Load into Project (`family_subcategory_tests.rs`, `tests/family_subcategories.rs`).

### Flip arrows

A symbol may be a flip arrow (`flip: {way, at}`, `crates/core/src/flips.rs`): it says that the family's instances turn over that
way, `hand` left to right or `facing` front to back, and where the arrow a person clicks stands. `Family::symbol_read` gives a
mark for it only in the Family Editor's own drawing (`Family::samples`), so no plan, sheet or export meets one. It takes `at` and
`visible` alone, one a way; a 2D or an adaptive family has none, and `Family::check_flip_arrows` refuses the rest.

What an instance turns (`Family::flips`) is the ways of its family's arrows. A door's or a window's family with none turns both
ways, as families made before arrows did or should have, with the usual ones (`FlipArrow::usual`, the starters' and New Family's too); its option
`flip_arrows: false` says it turns neither, which the Family Editor sets when the last arrow is taken out, and which a family
with an arrow is refused. A door of a project type turns both ways (a sectional or a roller one, its face), a window its face.
An opening turned a way its family has since lost can still be turned back (`Model::opening_flips`), and is no error. An arrow
whose `visible` hides it for a type isn't shown on it, but the type still turns that way.

An opening's flips are its `flip_hand` and `flip_facing`. A component's are its `mirrored`, which turns its front to its back,
and half a turn: left to right is both (`flips::turn_component`), always about its insertion point, which stays where it is, so a
family drawn from a corner jumps its width. One placed by adaptive points or lying tilted turns nothing over, and one on a wall's
face left to right alone: front to back would put it through the wall.

An arrow on the line it turns the family about (x 0 for `hand`, y 0 for `facing`) stays under the pointer when it is clicked: the
starter doors and windows and the New Family templates place theirs so, clear of the wall by a formula over `Wall Thickness`, and
the Family Editor's Annotate > Control > Flip Arrow keeps to that line near it, drawing it dashed. What looks the same left and
right (a double door, a fixed window) has the `facing` arrow alone. The first arrow placed in a door's or a window's family that
turned both ways brings the other way's with it, so nothing is lost unsaid. The editor's plan shows each on the project's disc,
which a click selects and a drag moves over the plane it stands on; a formula keeps its wall, what it moved by added to it. Copies
leave arrows out, as a family takes one a way.

`Model::component_marks` places a component's marks (mirrored, then turned and moved) and `Model::opening_marks` an opening's,
and `render::marks` draws them: lines in the category's pen (`BY_CATEGORY`, so Object Styles and Visibility/Graphics apply; a
symbol given a `color` is marked `BY_CATEGORY_OWN_COLOUR`, which takes the style's pen and pattern and keeps its colour, whatever
it is, the ink's too), dots as filled discs. Coarse detail leaves them out, unless their Visibility Settings tick Coarse (F8, *Visibility Settings*). A label's anchor is placed with the component (turned, mirrored, moved) but its
letters never are: they are always drawn at 0 degrees in the view, left to right with a horizontal baseline, however the component
stands (the simplest rule; no flipping by quadrant). Symbols are annotation of the component's level: they draw in that level's
plan and its ceiling plan whatever height the component's forms reach (a ceiling light shows its symbols in the floor plan) and
on no other level's; the forms are outlined by the old rule (whole while any of them is between the view's depth and cut plane,
and not in ceiling plans). A component with no forms draws its symbols the same way. IFC export ignores symbols (they are plan notation, not geometry); the Family Editor's Annotate > Detail makes
the lines, arcs, texts, dots and fills. Library parts: a symbol of any kind has its own id and GUID (`HasPart`, `keep_parts`). A file written with
`text` or `dot` symbols, or symbols on a category other than a door or a window, is read by an older version only with them left
out or refused, so the file format is unchanged. A component's `fill`, `color` and a family's `subcategories` and `line_patterns` came with format 21 (see `FORMAT`): a project of 21 is
refused by a build that reads up to 20, and a family as a project or a command's `definition` holds it is refused by an older
build's strict reading (an unknown field). A family file loaded by `path`, which has no format, keeps opening in an older build
with the field left out and a warning naming it (`\`line_patterns\` in Lamp.json is not a family's and was left out`), as every
family file field has always been treated, so it is never lost without a word.


## Symbol sets

A symbol set (`symbol_set.rs`) is families drawn as plan symbols, loaded on demand and never part of a new project: the
starter fixtures (`fixtures.rs`) are in every project, and 54 more would crowd every family list. The
`symbol_set {set, names?}` command adds a set's families to the project (the Electrical tab's Symbols > Load IEC 60617 Symbols
button runs it); a family the project has by that name stays as it is, so loading twice changes nothing and an edited family is
never overwritten (`loaded` and `kept` in the reply). The families are read from `crates/core/data/iec-60617-symbols.json`,
their symbols in the family `symbols` schema (mm, y up, the origin at the symbol's own origin): a switch is in category
`switch`, a socket in `outlet`, a data socket in `dataoutlet`, a light point or luminaire in `lighting` and everything else
(appliances, consumers, sources, domotics, protection) in `generic`, so the Device and Lighting Fixture tools list their own
kinds and the others are placed with the Component tool.

Switch, Push button, Socket, Heater and Water heater are parametric: what the source draws as separate symbols are their types
(single-, two- and three-pole, two-way, intermediate, with locator or signal lamp, dimmer, pull cord, delayed; a socket's
count, protective contact, child protection and switch), the strokes switched by the type's values through each symbol's
`visible`; the other families have one type, `Standard`. Every family has three instance parameters `symbol_set.rs` adds:
`Circuit` (text) and `Show Circuit` (yes/no), a label of the circuit drawn beside the symbol when shown, and `Label Position`
(0 right, 1 above, 2 left, 3 below), where it goes (in the desktop, Ctrl+Space steps it round for the selected symbols, and
Space does where it has nothing else to do: [shortcuts](shortcuts.md#fixed-keys-in-modify)); a switch has a second label,
`Circuit 2` and `Show Circuit 2`, for a
switch that serves two. A device's label follows its circuits (`circuit_labels` and `write_labels`, which the engine runs
after every command, after `resolve` has made the circuits' devices GUIDs, so it is part of the command's undo step): whenever a command
makes, changes, renames, renumbers or deletes a circuit (`circuit`, `modify`, `delete` of the circuit or of the board, which
takes its circuits), each device that circuit held before or holds now gets `Circuit` set to its circuits' names (a circuit's
number where it has none), in order of number and parted by `, `, at most `MAX_TEXT` characters; one on no circuit any more
has its own `Circuit` taken off (the family's `-` shows). `Show Circuit` is turned on only where the device holds no value of
it, so a label turned off stays off. Only the circuits the command changed are looked at (`Elements::changed_since`, the
lookup's `referrers` for the device's circuits), so a device never on a circuit keeps what was typed, and nothing in a
command's path looks at every element. `Circuit 2` is never written, and nor is a group member (its values are its group
type's: writing one would be a group conflict that refuses the circuit command).
Every family also has `Symbol Offset X` and `Symbol Offset Y` (instance lengths, 0 mm), which move the
plan symbol, its labels with it, off the component's point (a device's symbol clear of the wall it is on, say), in the
component's own axes (`family::symbol_offset`; x along it, y to its left), so they turn with it and y flips when it is
mirrored: `Model::component_marks_at` adds them before the marks are mirrored and placed. Everything that reads the marks
follows: the plan's drawing and so its picking and highlight, the plan's extent and snaps (`Model::symbol_origin` lets a snap
find a component whose symbol is far from its point); the component's point, 3D forms, connectors and host stay. A family
without a parameter by either name is not moved, and a distance past `MAX_COORD` is refused by `Model::check` as an unusable
symbol point is (a component the checks never saw, a tool's preview, draws unmoved).
An appliance drawn with a lead has an instance `Lead` (0 none, 1 left, 2 right, 3 up, 4 down). The
socket and the large appliances (washing machine, tumble dryer, dishwasher, refrigerator with or without a freezer compartment,
freezer upright or chest) have 3D forms sized by their parameters and a power connector with their load; the rest are symbols
only, and a family without a connector raises no warning in `inspect`.

`iec60617` is IEC 60617's graphical symbols for installation plans as Table 2.23 of the Belgian AREI/RGIE (FOD Economie,
Book 1) prints them, redrawn originally; `arei`, the set's old name, still loads it. The names are those printed in the
AREI/RGIE's Dutch and French versions (`name_nl`, `name_fr` in the data), the English ones are working names. The symbols
are drawn at about 30 mm per drawing point, so a socket is about 25 cm wide on a plan. `names` (`en`, `nl`, `fr`) picks the
language of the family names; as given none, a French project gets the French wording, a Dutch project the Dutch and every
other language the English.


## Nested families

T6a (`family/nested.rs`). A family may nest families, as Revit's Insert > Load Family in the Family Editor does: `nested` holds
each one's name and whole definition (`NestedFamily`), carried inside the host, so a family file and a project's family hold what
they nest. `nested_instances` (`NestedInstance`) place their types: each on a plane of the host (`host`, a `PlaneRef`, Ref. Level
when none) at `at` in that plane's axes, `offset` along its normal and turned `angle` degrees about it, `visible` a yes/no or a
formula, and `params` setting the nested family's parameters, type or instance: a number, or a formula over the host's
(Associate Family Parameter: `{"W": "Width"}`); a material, a text or a URL parameter names one of the host's of its kind, or
holds the material's name or the words, as a form's `material` does. A parameter the nested family works out by a formula, a
reporting one can't be set; a family type is set by associating it with one of the host's (*Family type parameters*, below). Both are parts (`HasPart`: ids and GUIDs, kept by place); the definition
inside is the nested family's own, its forms' and planes' ids and GUIDs not the project library's (a nested copy of a project
family holds the same GUIDs). Every walk that names a parameter or a material reaches them: `rename_parameter`, `every_formula`,
`material_refs_mut`, `materials`, `rename_material` (into the definitions, at every depth), `hosted_on`, `rehost` and
`resolve_hosts`; deleting a plane an instance stands on is refused, naming it.

`Family::pieces_at` adds each visible instance's pieces (`nested_pieces`): the nested family's values for its type, the
instance's `params` worked out over the host's values and seeded over the type's (`Family::values_seeded`), built (its own nested
instances too), then placed on its host plane's frame, flexed with the host's type, so an instance follows a plane a label moves.
Plans, sections, the 3D view, the family's own views, `render` and IFC all read `pieces_at`, so the nested geometry is in the
host's triangles and in its IFC body with nothing else to do; an instance standing upright on a level plane adds its plan
symbols to the host's marks. By default a nested family's voids cut only its own forms. `Family::check` builds every type with them and checks each definition in turn: no
family nested in itself or in one it is nested in (`Model::check` knows the project family's name), names unique, at most
`MAX_NESTING` (5) levels, `MAX_NESTED` (32) families and `MAX_NESTED_INSTANCES` (256) instances to a family, `MAX_NESTED_TOTAL`
(128) definitions in a tree, and a build meter of `MAX_NESTED_BUILDS` (2048) instance builds shared by the tree, so a hostile
file ends in an error.

In the Family Editor's Families browser, right-click a loaded family and choose **Cut Host with Voids**. Each visible instance
of that entry places its visible `host` and `both` voids into the direct host. Those voids cut the host's solid forms in their
flexed positions. A child with an adaptive definition contributes no cutters, including any conventional void forms
authored alongside that definition. A family type parameter uses the switch on the entry it actually selects.
Enabling the switch checks the available Family Type choices at the authored placement, with the instance's parameter bindings.
Changing a placed component checks the selected tool against that component's host geometry. If the cut fails, the error
identifies the choice and the project retains the previous component.
The cut is local to each direct host's conventional forms. Arrays use each placed item's position, including repeated host
forms, repeated nested instances, and repeated voids in the child. Wall openings and project Cut Geometry apply to project
hosts. Two host families can make different choices for the same shared definition, including after a reload.

An authored invisible instance or void makes no cut. Temporary Hide/Isolate and view graphics affect the display only, so
the hole survives them. Sections through the opening and the project's IFC body carry the same cut. Below the plan cut plane
the existing projected outline convention still applies. In the family document, a face pick in plan or elevation can pass
through the opening. Raw 3D geometry references can still reach the host form there. Select by ID or an existing plan symbol
can reach a void-only nested instance. A generic void-only family checked on its own may still warn that its void cuts
nothing because the host owns the switch. Faces made by a nested cutter carry the instance and inner void GUIDs for identification.
These faces cannot store separate face paint.

Project format 72 stores `cut_host: true` on a nested entry only when enabled. Older projects and family files omit the
field, so the switch starts off and the geometry stays as drawn. A reader through format 71 refuses the newer project
before it can drop the switch and rebuild the host whole. Standalone family files have no project format number.
An older family reader rejects a file that contains the new field.

The `family` command accepts `nest {name, cut_host: true | false}` to change one loaded entry. With `dry_run`,
`changes.nested.cut_host` lists each changed entry as `{name, from, to}`. Choosing the current setting produces an empty list.
A load can take the choice too.
`nest {path | definition, name?, overwrite?, shared_nested?, cut_host?}` loads a family into the family
(`nested::nest_with_instances`), refused over one it nests defined otherwise unless `overwrite` says `version` (its values kept where they
fit, through the reload rules above) or `version_and_values`; `nested` replaces the list, `delete_nested` takes families away
(refused while an instance places one); `nested_instance` patches one by id or GUID (none adds one; a `host` may be the Work
Plane dialog's name), `nested_instances` replaces the list, `delete_nested_instance` takes them away; `dry_run`'s `changes` say
`nested` and `nested_instances`.

A nested family whose `shared` option is on is shared. Loaded into a target (the project's families, or a host's nested list),
a family brings the shared families nested in it, reached through shared ones only (a family that isn't shared keeps what it
nests to itself, `Family::shared_within`): one the target hasn't is added to it; one it has otherwise is asked about
("Shared Family Already Loaded", `nested::reconcile_shared`; `shared_nested: {name: project | family}` in the command): `project` gives the family loaded the target's (the default when
unanswered), `family` overwrites the target's with the family's, its values too. One definition of a shared family is kept
across the target: after one changes in the project, every family of the project that nests it, at any depth, takes the same
(`Family::replace_shared`). Within the family loaded, too: before it is reconciled, every copy of a shared family nested in
it is made the first one met going down its nested families in order (`Family::unify_shared`: two branches P and Q each
holding Leaf, defined otherwise, load with P's Leaf in both and in the project's), and what the target takes is read once
the answers are applied, so no definition taken brings back a copy another replaced. A shared nested instance is built into its host as any other, and is also an element of its own in the project (T6b,
*Shared nested instances in a project*, below). A nested family's type chosen by a family type parameter
is *Family type parameters*, below. A door's leaf on a hinge (T26) is a nested instance on a pivoted line's face or on a pivoted plane, placed on its
host's flexed frame, so it turns with the pivot (F7d, *Dimensions and constraints*): `family_pivot_tests` swings a nested leaf
by an instance `Swing Angle` and finds it, and the door's IFC body, as drawn by hand at 45°. An instance's `angle` may also
read an instance parameter.

In the family document (`editor/nested.rs`): Insert > Load Family loads a family file into the family, asking Family Already
Exists and Shared Family Already Loaded against its nested families (`exists.rs`'s `After::Nest`); Create > Component (CM) places
an instance of one, picked in the Options Bar, by a click in a plan or an elevation, on that view's work plane (from {3D} the floor
plan opens); a click on an instance selects it ("Modify | Nested Instance"), its outline drawn, and Delete takes it away. Its
Properties: the type (any nested family's), the Work Plane, X, Y, Offset and Angle, Visible, and its family's parameters under
their groups, each with Revit's "=" (`Field::Nested`, `NestedRows`). The Project Browser's Families lists the nested families
and their types, with Edit Family and Delete on the right-click. Edit Family (also on the instance's contextual tab) opens the
nested family's own document over the host's (`BimApp::family_hosts`): its Load into Project and Load into Project and Close load
it back into the host, asking Family Already Exists in the family's words; Close Family goes back without loading. The project is
untouched until the host is loaded. A nested instance is moved by its Properties, or dragged in the family's plans and
elevations as its other parts are (*The family's views*). FORMAT 18 says an older build would leave both fields out of a file.

### Shared nested instances in a project

T6b (`nested_elements.rs`, `Family::shared_instances` in `family/nested.rs`). Each component whose family places
an instance of a shared nested family exposes that instance as an element of its own (`Element::Nested`, a `NestedElement`),
and so does each shared instance placed inside a shared nested family, reached through shared ones only; an instance of a
family that isn't shared stays part of its host and nothing more. It is derived from its host and omitted from ordinary project files:
`Model::sync_nested` (after every command, in the engine beside the library's sync, and when `Model::read` opens a file)
makes one for each such instance, brings what it says of its host up to date (its family and type, the host's level, its
family's axes in the model, left-handed under a mirrored host) and takes away those whose instance is gone, with the tags on
them. It is named by `host` (the component's GUID) and `path` (the GUIDs of the nested instances from the host's family down
to it); its GUID is worked out from those (`nested_elements::guid_of`), so a tag or anything else that holds it finds it
after the file is saved and opened again, and FORMAT is unchanged; its id is given anew each time, as an element from
another file's may be. Its geometry is its host's: each piece says which shared instance it is part of (`Piece::nested`),
and `Model::nested_pieces` reads the host's pieces that are its own. Its values and its class are its family's as its host's
family nests it, with what each host on the way binds (`Model::nested_definition`, `Family::nested_values`), never a family of
the project's that has the same name: schedules, the element's reply and IFC read them there.

After a command that changed elements only, only the components it touched, and those pointing at what it touched (their level,
the plane or face they stand on), are worked out again (`Model::nested_changes_since`); a family or a setting changed, every
component is. With 401 cabinets each with a shared handle, in a debug build, working out every cabinet took 0.9 ms; a
move of one cabinet, which works out only that one, took 10.6 ms for the whole command, nearly all of it the move itself,
since placing a note, which works out none, took 10.3 ms. Tests hold each command's result to what working out every
component makes (`engine.rs`, under `cfg(test)`).

Where some of a host's shared instances can't be worked out for now (a shared instance's values or place fail, or the
nested builds run out: `Family::shared_instances_whole` says which paths), the rest are made and brought up to date as
usual (a shared instance that stands though what it nests can't be placed is brought up to date), and the elements under
the failing paths are kept as they were, with their tags; one whose instance is really gone, or its `visible` off, goes. A
failing instance of a family that isn't shared is none of these. Where a component's own values fail, all of its elements
are kept but those whose instance its family no longer places. Such a state only passes: a command that leads to it is
refused by the model's checks, which build each component (a value under which a nested instance can't be worked out is
refused, and the elements and tags stay as they were), so a file, and what a Co-Work host sends whole, never holds it.

- **Selection.** A plan draws it as part of its host, which owns the primitives; the drawing lists it beside them
  (`render::NestedPick`: the outlines of its solids, and the lines of its plan symbols, so a family of symbols alone is
  picked by them as a component of symbols alone is), and `Drawing::pick_all` puts it right after its host, so a click takes
  the host and Tab, over it, reaches it. Sections, elevations and the 3D view do the same
  (`nested_tab.rs` in the window): the core works out what such a view sees of a host's shared instances
  (`Model::nested_seen`, through `render::section_px` or the 3D camera; the outline round each solid's corners), and Tab over
  the host steps to the one under the cursor (`render::nested_at`), which a click then takes. Each view outlines it in the
  hover or the selection colour. A box doesn't take it. Its Properties are read only: its family, its type and its host
  (by family and type). Edit Family opens its family as the project has it loaded (loading the host loads its shared
  families too); where the project hasn't it on its own (a file from elsewhere), the button is greyed, saying to edit it from
  its host's family.
- **Schedules and counts.** It is of the component category (`Element::category`), with its family and type (`Element::family`),
  so a component schedule lists and counts it (Family, Type, Level, Count) and its rows pick it.
- **Tags.** `Model::anchor` is its family's origin in plan, and a tag shows its fields as a component's, drawn the same
  size as a tag on a component at the view's scale (annotation is sized by the view's scale, so at 1 : 100 a tag is large
  beside a small piece of furniture; furniture plans are usually drawn at 1 : 20 or 1 : 50).
- **Phases and design options.** It reports its host's `Phase Created`, `Phase Demolished` and `Design Option` as its own
  parameters (`NestedElement::params`, worked out from the host and never set on it), so schedules, phase filters and
  visibility read them as they read the host's.
- **Insert from File and links.** Its GUID is made from its host's, so where Insert from File gives the host a GUID of its
  own (a copy), its element takes the copy's (`insert.rs`), and a tag on it follows; a link's elements are worked out again
  where the link puts their hosts (`link::bring`).
- **IFC.** `ifc.rs` writes it as an element of its own of its family's class, named `Family:Type`, placed with its host,
  its body the pieces that are its own (taken out of its host's body), and aggregated into its host with the
  `IfcRelAggregates` that reinforcing bars use; a part isn't in the storey's `IfcRelContainedInSpatialStructure`.
  When shared parts supply all the geometry of a host or nested assembly, the assembly keeps its placement, type and
  children and omits its own representation.
  The occurrence's `BIMCraft_FamilyParameters` property set carries its evaluated values, including bindings from its host.
  A child without authored parameters carries its family and type names in `BIMCraft_NestedFamily`. Where the IFC schema
  provides a type class, `IfcRelDefinesByType` links occurrences to the shared type object. Its `HasPropertySets` carries
  the family's declared type values. A host binding can give two instances of that type different values.
  Multiline Text carries its line breaks and whitespace in `IfcText`. Currency travels as an exact signed four-place
  decimal in `IfcText`. Embedded Image values are portable in native families. Generic IFC reimport stores scalar
  family properties as project parameters, whose text fields hold up to 256 characters.
- **Edits.** It goes with its host: a move, a rotation or a mirror of the host takes it along, and deleting the host deletes
  it and its tags. Moved, turned, mirrored, deleted, changed (`modify`), pinned or copied apart from its host, it is
  refused, saying it is part of it; named with its host, deleting or copying the host takes it along, and a copy of the host
  has its own worked out. Copy to Clipboard leaves it and the tags on it out, saying why.
- **Co-Work and Central.** A host sending a guest the whole model sends these elements too, by its ids
  (`Model::to_json_with_derived`), so the guest's copy holds the host's ids and the next delta fits; a guest works out only
  their plan marks, which never travel (`cowork::apply`). Central leaves them out of what a batch conflicts by: they follow
  from their host and its family, which conflict on their own.
  Central folder checkpoints and linked models exchanged by Co-Work also keep the assigned IDs. Reading a checkpoint
  rebuilds the plan marks. For an older checkpoint without derived rows, the host and path restore the stable GUIDs
  and tag references. Numeric IDs omitted from that checkpoint cannot be recovered.

- **Three levels and deeper.** A shared family nested in a shared nested family (a knob on a cabinet's handle) is an
  element too, its path the handle's instance's GUID then the knob's. So each instance inside a nested definition holds a
  GUID of its own: where one holds none or repeats one before it in its definition (a definition written by hand, a file
  from before), `Family::give_inner_guids` gives it one, made from the definition's name and the instance's place, so the
  same each time and in every copy of one shared definition. The `family` command, `nested::nest_into` and `Model::read`
  give them (the family's own instances are the library's to give, `Library::sync_parts`), and `Family::check` refuses a
  shared nested definition whose instances don't each hold one, naming it. Tab reaches the shallower first (the handle, then
  the knob: `NestedPick::depth`, in `Drawing::pick_all` and `render::nested_at`); Properties says what one is `Nested in`
  (`Model::nested_parent`, by `guid_of` of its path less its last); IFC aggregates each into the shared instance it is
  nested in, the nearest written, else into its host (cabinet, handle, knob: two `IfcRelAggregates`). A shared family
  inside one that isn't shared stays part of it, as before. No FORMAT change: a file holds the GUIDs it held.

A component's plan marks now include those of
its nested instances standing on its level planes even when it has no symbols of its own (before, a host without symbols
dropped them).

Tests: `family_shared_nested_tests.rs` (core: placement turned and mirrored, schedules and counts, a tag through save and
read, IFC aggregation, a file from before, the plan's pick order, an instance not shared; three levels: schedules and counts,
the GUID through save and read, inner GUIDs given and repeats refused, the IFC chain, the pick order), and
`tests/shared_nested.rs` (the window: Tab-select in a plan, an elevation and {3D}, three levels deep too with `Nested in`,
and Edit Family on a shared nested instance).

### Family type parameters

T24 (`family.rs`, `family/nested.rs`). A parameter of kind `familytype` names a category (`of`) and holds a family the family
nests of that category and one of its types, `{"family": "Knob", "type": "K"}` (`Val::Choice` worked out), or null for none:
as its default, in a type, or, an instance parameter, in a component's `params`. `Family::choices` lists what it may hold, and
`family {name}` replies them as `choices`; `Family::choice_ok` refuses anything else, naming the parameter and what would do
(`Family::check_choices` for the family's own values, `Model::family_values_ok` for a component's). A nested instance's `label`
names one, of its own family's category (`Family::check_nested`): it then shows the family and type that holds
(`Family::chosen`, read where the instance is built, `placed_instance`), so plans, 3D, IFC, schedules and the elements of
shared ones swap with it; where it holds none, the instance shows its own `family` and `type`. Labelling fills the parameter's
values that hold none with the instance's own (`Family::fill_labels`), so nothing changes until a value does: only on the
command that sets or changes the label (a value taken back to none afterwards stays none, the instance showing its own),
and never for a label of another category's parameter, which the check then names. A labelled
instance's `params` may name parameters of any family its label may pick (one kind in all that have it); one the family shown
hasn't is left out. Its formula picks another of its category, `Long Handle`, or `if(condition, one, other)` of them, nested
(`family::choose`, `choice_arms`); a literal, a number or another category's is refused, and one coming back to itself too.
Three levels down, a nested family's own family type parameter is set by associating it with one of the host's of its
category (`{"Handle": "Handle"}`), whose every choice the nested family nests too (else refused, naming what it lacks), so
the cabinet's type picks what stands on its shared plate. The element of a shared instance keeps its GUID through a swap
(its path is instance GUIDs, `guid_of`), with its tags, which show its new type; one shared inside it that the new family
hasn't goes, with its tags; a swap to a family that isn't shared takes its element and tags away. Renaming the parameter renames
labels and formulas (`Family::rename_parameter`); deleting it while it labels, or a nested family a value holds, is refused.
FORMAT 22 holds `label` and these values. Readers through 21 refuse the file as newer. Earlier readers of 22
refuse a file in which a family type parameter holds a value or a formula. A labelled instance supplies a value.
See `family_type_param_tests.rs`.

The family check tries each Family Type choice with the parameter bindings of the visible nested instances it controls
(`Family::check_bound_choices`). It follows the active branch of choice formulas and tests one selector at a time, sharing
the family's build budgets; types whose authored inputs are the same share one trial. A project component checks the choice it
actually uses with its own overrides. A failed build names the nested instance, its label, the chosen family and type, and
the part that failed, and the command keeps the family or component as it was. Tests: `family_type_param_tests/bound_choice_tests.rs`.

In the family document, Parameter Properties lists the nested families loaded for the selected category. In Family Types,
choose `<None>` or a `Family : Type` in that category, or enter a choice formula.

Select a nested instance to show **Label** in the Options Bar. Choose a Family Type parameter of the instance's category,
choose `<None>` to remove the label, or use **Create Parameter…** to create and assign a type or instance parameter.
When labelled, the instance's disabled **Type** field and selection name show what the label picks for the previewed type.
Properties shows `Labelled by …` below the Type field. Removing the label keeps the family and type from the preview and
removes bindings for parameters the chosen family lacks. Use **=** to associate a nested family's own Family Type parameter
with one of the host's parameters of the same category.

In the project, Properties edits a component's instance choice through `modify {params}`. Type Properties sends changed
Family Type values when applied. Closing Family Types or Type Properties with **OK** and no edits leaves the values as they are.
`tests/family_type_params.rs` covers these workflows. Set `BIMCRAFT_T24_UI_DUMP` to a directory to record screenshots of the
Label and Family Types pickers, the labelled instance's Properties, and the project's Properties before and after the swap.

## Reloading a family

`family {path, name?, overwrite?}` can choose how to load over a family already in the project:

- `no` keeps the project definition and adds no undo step (`overwritten: false` in the reply).
- `version` replaces the definition but keeps compatible project parameter defaults and existing type values.
- `version_and_values` replaces the definition and takes its defaults and matching type values from the file.

Shared parameters match by GUID across a rename. Two ordinary parameters match by their case-sensitive name.
Both parameters must have the same kind and Type/Instance setting.
Reporting parameters never carry values over. Family Type parameters also require the same `of` category, and a value is kept
only where the new version still nests that family, of that category, with that type; else it takes the new version's. A
component's own value naming a family the new version doesn't nest refuses the reload, naming it. Neither compatible version is driven by
a formula. Incoming formulas always belong to the new definition. Project-only types remain, keeping compatible values;
new parameters and types use the incoming values. Placed instances keep their explicit values under the new shared name,
as do parameter associations on nested instances. A reload is refused if a held value would move to an incompatible
parameter or its destination already holds another override. The project library entry keeps its id and GUID on a shared rename.
`family/reload.rs` matches parameters and moves values for project and nested instances.
Optional definition fields omitted from an explicit replacement are reset, rather than retained from the old definition.
Parts keep identities through the existing `keep_parts` rule. Model validation refuses an incompatible reload atomically;
the normal undo restores a successful reload. `dry_run` previews the change without writing it.

An explicit reload of an identical definition is skipped with `overwritten: false`, without adding an undo step.

A reload keeps what stands on the family where it is: components hosted on a reference plane or on a face of a wall, a floor,
a ceiling or a roof (`host`) keep their host, place and Offset from Host, and adaptive components keep their points. A file's
`adaptive` definition is loaded with the rest of it; a version that is no longer work plane-based, or no longer adaptive,
while components rely on it is refused as a whole. The incoming family's formulas are checked as any edit's are: one that
names a parameter the incoming family doesn't have refuses the reload (`no` never reads the file's formulas).

The option is only accepted with `path` or `definition` (the family as such a file holds it, given in the command, read
strictly), and is the caller's decision: a field named `overwrite` inside a family file cannot choose the policy. With no option the original merge behaviour is preserved, including partial definitions. A family not
yet in the project is loaded normally under all three policies. This changes commands, not the saved file format.

Dimension references to family forms and reference planes are not supported yet; reload does not silently delete project
dimensions.

In the desktop (`editor/exists.rs`), Load into Project, Load into Project and Close and the Component tool's Load Family ask
as Revit's "Family Already Exists" does when the project has a family of that name defined otherwise: Overwrite the existing
version (`version`), Overwrite the existing version and its parameter values (`version_and_values`), or Cancel, which keeps the
project's (as `no`) and changes nothing. The dialog only picks `overwrite`: the family document loads its draft as a
`definition`, a file by its `path`. A family the project hasn't, or one that would load unchanged (the draft as the project's
family opens, or the core's dry run saying `overwritten: false`), asks nothing and the unchanged one adds no undo step. A
document renamed renames the project's family as before, asking nothing. Load into Project and Close closes only once the
family went in; on Cancel or a refusal the document stays open, a refusal said in it.

A load asks its questions in turn (`Question`): the family's own, then "Shared Family Already Loaded" for each shared family
nested in it that the project has otherwise (keep the project's version, or overwrite it with the family's), as the core's dry
run says them (`shared_conflicts`); the answers go into the command as `shared_nested` and are kept as the load's `Decided`. Loading
into a family (Insert > Load Family in a family document, or Load into Project from a nested family's document) asks the same
two questions against that family's nested families, in the family's words (*Nested families*).

Load matches family and type names exactly, including case. The caller's `name` overrides the file's name. A new family name
creates a separate library definition; imported part identities are reconciled by the normal library sync and do not rename
or replace an existing family by GUID. A renamed type is added while the old type and its placed instances remain. Switching
instances to the new family or type is a separate explicit edit.

## Multiline Text, Image and Currency

Family Types and instance Properties support three additional parameter kinds, written in file format 26.

| Kind in a command | Value | Editing and portability |
| --- | --- | --- |
| `multilinetext` | A string up to 4,000 characters | Enter inserts a line break. CRLF and CR become LF. Blank lines and leading and trailing spaces are retained. Other control characters are rejected. |
| `image` | An embedded picture identifier such as `img-…`, or null | Choose an existing picture, browse for a PNG/JPEG, or select **(none)**. Family files carry one copy of each referenced picture, including images used by nested families. A project stores one canonical picture and shares it among parameters and materials. |
| `currency` | A signed decimal string such as `"132.4950"` | The amount is stored in ten-thousandths, from `-922337203685477.5808` to `922337203685477.5807`. Whole JSON integers also work. Formulas use the family's numeric evaluator and round the result at assignment, with halfway values rounded away from zero. A typed amount uses a decimal point and shows four places; a calculated one is shown in the project's Currency format (its places, grouping and symbol), rounded on the exact decimal. |

For example, a type may set `"Unit Price": "89.9500"`, while an instance supplies its own installation instructions or photograph. The family's shared-parameter dictionary can declare these kinds as `MULTILINETEXT`, `IMAGE` and `CURRENCY`. Existing Text fields retain their single-line rules.

## Exit test (F10)

0.8's exit criterion: a parametric window drawn from blank and taken all the way through, as a user does it. The desktop test removes
the starter's three solids, void, Left, Right and Head, keeping the Sill lock before drawing its own window. Two twins build the
same window: reference planes Left and Right (the opening's sides) and Head, and the blank's Sill, on Ref. Level and locked to it,
since a window's axes rise from its sill; an Aligned Dimension Left to Right labelled Width with EQ about Center (Left/Right), and
Sill to Head labelled Height (a door or window family always has Width and Height, so the labels take them); a frame extruded on
Center (Front/Back), 80 deep, its outline locked to the four planes (picked from them with Pick Lines' Lock and trimmed to
corners, F10a) and its light dimensioned and locked 50 mm inside them; and a void extrusion there through the wall, its outline
Align-locked to the planes, listed after the frame: it cuts the wall wherever it is listed, and Cuts: Host keeps it off the frame
(F10d). Three types (900 x 1200, 1200 x 1500, 600 x 600), loaded, placed in a wall, flexed through its types, a window
schedule, IFC.

- **The desktop** (`crates/ui-egui/src/tests/family_exit.rs`): every step through the window, from File > New > Family… > Window
  to File > Export's IFC: the Reference Plane tool and Properties' Name, Aligned Dimension (Tab onto Sill) and the Options Bar's
  Label, EQ, Extrusion with Pick Lines, its Lock and Trim/Extend to Corner, Rectangle, Void Extrusion with Rectangle and Align's
  padlocks, the dimensions' padlocks, the void's Cuts in Properties, the void picked in the browser's Forms, Family Types, Load into Project and Close,
  the Window tool and the Type Selector, View > Schedules. At each type it measures what is
  built: the frame's pieces (`Model::opening_pieces`) and a picture of the 3D view probed across the opening's edges (the wall
  just outside, the frame just inside, through the light). The IFC is read back for each IfcWindow's size, its
  IfcOpeningElement, the IfcRelVoidsElement to its IfcWall and Width and Height in `Qto_WindowBaseQuantities`.
  `cargo test -p bimcraft-ui-egui family_exit`; with `BIMCRAFT_F10_DUMP` set to a folder it also saves the screenshots
  (`f10-*.png`: Pick Lines with Lock, Tab onto Sill, the family's plan and Front elevation, Family Types, the project's plan,
  elevation and 3D view at two types, the schedule) and its IFC (`f10-window.ifc`) there.
- **Commands** (`ci/family-window.txt`): the same family through the `family` command, placed, flexed with `modify` and
  scheduled; `the_exit_tests_window_flexes_as_built_schedules_and_goes_to_ifc` (`crates/core/src/tests.rs`) checks it, and CI's
  IFC job writes it (`bimcraft-cli run --script ci/family-window.txt --save family-window.ifc`) and validates it with
  IfcOpenShell (`python ci/validate_ifc.py family-window.ifc`: the EXPRESS rules and a shape for every product).

What it found and fixed: Ref. Level, drawn as a level in an elevation, couldn't be picked as a reference (`Staged::plane_of`); a
window stood `Sill Height` above its planes in its document's views (its scratch model now places it on Ref. Level); a frame
extruded across the wall was outlined whole in plan instead of cut as its jambs (`view3d::level_slice` of each piece the cut
plane crosses, in the project's plans and the family's); a void straight through the wall lost its jambs in plan (an edge from
one face to the other is a jamb, not the face's); the Delete key did nothing to a selected form or plane in the family
document; the Forms tab's Delete left dimensions measuring to the form gone (Load into Project refused them), and its row ran
past the palette's edge; it showed a locked form's corners as drawn, not as the type previewed puts them.

The follow-ups it left open, done after it: Pick Lines' Lock and Trim/Extend to Corner in sketch mode (F10a,
`family_sketch_locks`' `pick_lines_with_lock_…`); a window's forms below the cut seen in plan (F10b, `family::views`'
`a_window_familys_plan_sees_its_forms_…`); planes on one another, Tab and the blank window's Sill (F10c, `family_views`'
`a_sill_plane_on_ref_level_…`); a void cutting the host whatever its place in the list, and Cuts (F10d,
`host_void_tests`). What they found: in a plan or an elevation, Pick Lines put a line where a plane is drawn rather than where
the type previewed puts it, as the view shows it; it takes the one shown now.

## Model by Code

A form may be made by code that reads the family's parameters (Rhai, `family/code.rs`): Create > Model by Code in the
editor, or the `model_by_code` command. Its solids, each of its own material, or one or two open surfaces, flex with the
family's types as any form does; it stands where its code puts it. The language card, the limits and the code window are in
[Model by Code](model-by-code.md).

## Imported 3D models

`import_mesh` (Insert > Import 3D Model) brings in the models other programs make: an OBJ, with the colours of the MTL it
names, or a glTF 2.0, as `.gltf` with its buffers beside it or as a `.glb`. `mesh_in.rs` reads both from their public
specifications, with no library, and caps what it reads (`MAX_BYTES`, `MAX_VERTICES`, `MAX_OBJECTS`, the depth and visits of
a glTF's node tree). Each OBJ object (or group), and each glTF mesh under the place its nodes give it (translation, rotation
and scale or a matrix, a mirrored node's triangles turned back outward), becomes a Generic Model family of one type,
`Imported`, with a form for each of its materials. The family stands on its base with its box's centre on its origin, and a
component of it goes where the object was, plus `at`, on the level, its base as the offset, so a file's objects come in where
they stood. An object of more triangles than a form holds (`MAX_TRIANGLES`) comes in as pieces, `Name 2`, `Name 3`. A
family name the project has already gets a number, `Box (2)`.

Lengths are millimetres, centimetres, metres, inches or feet (`units`; a glTF is metres, an OBJ is guessed from its size), and
an OBJ may be y-up (`up`; a glTF always is). A material's base colour (an MTL's `Kd` and `d`, a glTF's `baseColorFactor`,
turned from linear to sRGB) colours the material the project doesn't have yet, its alpha its transparency; a material the
project has keeps its own look. A buffer or an MTL is read only beside the file, never by an absolute path or `..`, and a
data URI is decoded. What the reader can't use (textures, lines and points, sparse accessors, Draco and meshopt compression,
which refuse the file) is listed in `left_out`; a file with nothing to bring in is an error that says what was left out.
Generic components go to IFC as `IfcBuildingElementProxy`.

## Zooming the family's views (FE-3)

The zoom commands work in each of the document's views, plans, the ceiling plan, elevations and {3D} (an adaptive family's
modelling view or the preview), on the view shown and never on the project's (`editor/zoom.rs`, over the window's own
`zoom.rs`). The view control bar has three beside Zoom to Fit. Zoom to Fit (and its keys, ZF, ZE and ZA, and Find) fits the
view shown afresh: before, it left a plan or an elevation as it was. Zoom Out (2x) halves the view about its middle. Zoom In
Region arms a drag over the view, drawn over it so the view's own drag neither turns, pans nor selects, and the view fits the
rectangle let go (a drag under 4 points either way is a click, and leaves it armed); while it is armed the status bar asks for
the rectangle, the wheel and the middle button (and Alt with the primary button, which then draws no rectangle) still zoom, pan
and turn the view (handed to its own navigation from the region's widget, about what the picture shows), and Escape, another view shown, another tool picked or the tab left gives it up (and a drag of the middle button with it). Previous Pan/Zoom steps
back through a short history each view keeps, a step left by each of those commands that changes the view (Zoom to Fit on a
view fitted already leaves none) and none by the wheel or the middle button. Previous in {3D} gives up a fit still being worked out (`Orbit::cancel_fit`), so the fit never
comes back over the camera it restored. The three new commands have no keys yet: the project has no such commands, so they
are not in `shortcuts::ACTIONS` or `SHORTCUTS`, and their keys (ZR and ZZ, ZO and ZV, ZP and ZC) wait for a family document
to have keys of its own. Tests: `tests/family_zoom.rs`.

What a fit shows: the document's plan, elevation and {3D} are drawn in the view's pane below the tabs that float over its top
(`family_central`, from where the tabs were last drawn, on a whole pixel; the canvas above; the window's `view_rect` is that
pane), so an elevation's plane names, which run along its picture's top, and the top of {3D}'s box are never under them. A plan
or the ceiling plan keeps the room's frame unless it leaves out an elevation mark or cuts one at its edge, its name with it (a
narrow view's, the BIMCraft profile's between its palettes): then it shrinks about the room and all four marks until each is
wholly in (`Staged::fitted`, a few passes, as lettering keeps its size on paper as the frame shrinks), so a default plan shows
FRONT, BACK, LEFT and RIGHT. An elevation keeps the room's frame, with room for its levels' names, as its planes run from edge
to edge whatever the frame. That fit draws the view a few times, so the editor works it out again only when the room, the
view, its size or its graphics change (`Views::room_fit`), and not while a drag keeps the frame anyway; the kept frame
(*The view stays where it is*, above) is held against it. Tests: `tests/family_canvas_clear.rs`, and
`a_fitted_view_shows_every_elevation_mark_whole` in `family/views.rs`.

What floats over a view keeps clear. A family view is drawn between the Options Bar's row and its view-control bar: the row
(`OPTIONS_CARD` and the gap above it) is kept under the tabs whether or not a tool's card is on it, so the view never moves as
a card comes and goes and a plane's name along an elevation's top is never under one, and the view ends above the bar, by how
far up it reached when last drawn (`FAMILY_BAR`, one row of it, at first), so {3D}'s box fits clear of it. The Options Bar's
card is drawn only round something: a tool with no name and no options shows none. The
Error/Note card at the view's corner stands above the view-control bar, a family's or, where it floats over the view, the
project's. In a plan an elevation mark is in a reference plane's name's way as another name is: a name it blocks beyond the
trace's end slides in along its own trace, which is cut under it, before trying the other end or beside it, so CENTER
(FRONT/BACK) stops short of RIGHT and a plane drawn close to a mark is named clear of it; a form's outline is in its way too,
so a name never lies over a form's lines in a narrow plan. A project's plan with a named reference plane places that name
the same way. Tests: `tests/canvas_overlaps.rs` (with screenshots, `BIMCRAFT_CANVAS_OVERLAPS_DUMP`),
`no_plane_name_runs_into_an_elevation_mark` and `no_plane_name_lies_over_a_forms_lines_in_a_narrow_plan` in `family/views.rs`.

## Window commands

The View tab's Windows panel works on a family's tabs, never on its draft. Close Inactive Views keeps the view in front and one
tab of every other open family (the view it shows, else its last tab), floating ones included, and closes no document, so
nothing asks to save (`BimApp::close_inactive_family_views`). Tile Windows shows this family's open views together, the
document's own layout for the session (`Views::tiled`; Tab Windows goes back to one at a time): the view in front takes its
input as ever, the others are pictures (`tile_view_2d`, `family_tile_3d`) each with its own cache, drawn again only when the
draft's revision (`document::State::revision`, a step done, undone or redone) or the tile's size changes and never while a
button is held or a field typed in, and a click on one brings its tab to the front. An adaptive family's modelling view keeps
the whole canvas. Repeat Last Command picks the last tool the document picked up again, as it began (Reference Plane and
Line, the dimension tools, Align, Measure, the Modify tools by their names in Find, Component with the type last placed); it
never does an edit again, works outside a sketch and a dialog, and says why where the tool can't be used now. None has a key
in a family yet; Find lists each on a family's tab. Tests: `tests/family_windows.rs`.

## Curves at the view's scale

Family forms use 32 chords per turn by default. A plan, section, or elevation that shows the curve up close asks for a
smaller chord error, about half a pixel at the drawing's scale (`Fineness::for_view`). The tolerance is rounded down to a
power of two, from 128 mm to 1/16 mm. Nearby zoom levels share builds. Each arc, circle, or revolve uses the number of
chords its own radius needs, between 32 and 2048 per turn. Nested geometry uses its host build's tolerance.
`Family::pieces_fine` builds at a specific tolerance and falls back to the default if finer geometry exceeds the cut budget.

Project and family plans refine components that reach the displayed area. Their default boxes are expanded to account for
how far refined curves may extend. Project plans use the displayed geometry's heights for projection and view depth, so a
curve that rises above the view depth or dips under the cut plane can appear at close zoom. Section and elevation windows
also account for the crop and near and far clip planes. Their raster, cut, and picking use the drawing's tolerance at any
display pixel density, including the projected outlines used to Tab-select shared nested elements. The section worker uses
the software renderer for refined geometry and for painted fronts with surface line patterns.

The default geometry cache records which tolerances change each shape's chords. The finer geometry cache keeps up to four
family-map generations and 256 MiB of shapes, evicting the least recently used first. It keys shapes by family-map identity,
component geometry, and tolerance. It also retains the default result for an attempted fine build that exceeds the cut budget.
Each snapshot applies the current project cuts to its occurrences. Project cutting tools use their default geometry. If the
refined target exceeds the Boolean budget, the view uses its default cut result.
Tests in `family_fineness_tests.rs`, `plan_fineness_tests.rs`, and `section_fineness_tests.rs` cover chord error, the expanded
bounds, view-depth filtering, picking, cache reuse, and the fallback.

The family editor's floor plan and elevations use the geometry of the displayed view for face and edge picks, box selection,
and selection outlines. Picks follow curves at the displayed zoom and respect cuts and view range. An edge crossing selects
only exposed segments in elevation. With Select Elements by Face on, a crossing can include overlapping family faces,
even when a nearer form covers one. A point click picks the nearest visible face. In plan,
`render::family_plan` records the drawn strokes and cut outlines for each piece. A hosted door or window contributes the
parts of its geometry that the plan shows through or below the opening. In elevation, `render::family_elevation` records the
scene's triangles, including the host wall, so a covered edge is picked only along an exposed segment. `family/views/displayed.rs`
associates the displayed pieces with their forms or nested instances. The parts Tab steps through (`views::PickGeometry`) come
from the same pieces, those behind another part included; a ceiling plan, which keeps nothing of what it drew, builds them from
the family. Core tests are in `family/views/pick_tests.rs`
and desktop tests are in `tests/family_view_picks.rs`.

## Where the code lives

Moved from the root `CLAUDE.md`'s module map, which names the files and points here for what each owns.

In `crates/core`: `family.rs`, `family/validate.rs`, `csg.rs`, `fixtures.rs`, `favorites.rs`, `shared_parameters.rs`:
families, what's wrong with one and what's worth knowing about it (its formulas, its checks, its forms' boxes), solids cut
from solids, the starter fixtures, the user's favorites, the shared parameters file. `hosting.rs`: the project's reference
planes, components hosted on them or on faces (Place on Face), and where a component's family axes are. The rest of
`family/`:

- `family/planes.rs`: reference planes and lines, forms' hosts.
- `family/elevation.rs`: symbols on upright planes, which elevations and sections draw.
- `family/truss.rs`: a truss family, its webs as formulas along the chords and their checks; `family/truss/sketch.rs`: the sample truss, and the webs as lines and back.
- `family/host_faces.rs` resolves the implicit wall faces for dimensions of doors and windows.
- `family/origin.rs`: its origin, the insertion point it stands by, and its instances kept where they stand when it moves (O1).
- `flips.rs` (beside `family.rs`): flip arrows: which ways a door, a window or a component turns over, where its arrows stand, and a component's turn ([flip arrows](#flip-arrows)).
- `family/connector_section.rs`: a routed connector's section, the outline of what joins it square to the way it faces ([routing](routing.md#shaped-connectors-and-the-fitting-categories)).
- `family/options.rs`: Family Category and Parameters' options.
- `family/styles.rs`: a family's own line styles, line patterns, fill patterns and filled region types, brought into a project when it is loaded ([annotation families](annotation-families.md#styles-a-family-carries)).
- `family/revision_table.rs`: the table of a sheet's revisions a title block draws ([revisions](revisions.md)).
- `family/title_block.rs`: title block families: each type's paper (its Sheet Width and Sheet Height), the drawing area, folding marks, the canvas's outlines and the starter ([annotation families](annotation-families.md#title-blocks)). `family/title_block/labels.rs`: its labels on a sheet, whose value each says, and their values changed there ([title blocks](views-and-graphics.md#title-blocks)).
- `family/suggest.rs`: what a formula being typed may go on with, parameters then functions.
- `family/views.rs`: a family's plans and elevations.
- `family/views/displayed.rs`: displayed geometry for picking in the family editor's floor plan and elevations.
- `family/sketch.rs`: forms' sketches. `family/handles.rs`: shape handles on a profile's edges. `family/linework.rs`: ellipses and splines as symbolic lines. `family/join.rs`: lines that meet joined.
- `family/fineness.rs`: chord tolerances for plans, sections, and elevations.
- `family/forms.rs`: Blend, Sweep and Swept Blend: their kinds, paths, vertex mapping and triangles.
- `family/faces.rs`: face tags: `FormFace`, the key table a piece's triangles index, and the lines ring edges lie along.
- `family/paint.rs`: painted faces of a form: what a build paints, which faces a form has, dead paint dropped, the `paint` edit,
  and the face under a point and the element it is painted on. A placed component's own face paint is in the project's `paint.rs`.
- `family/kernel.rs` defines `FormKernel`. Each backend receives the original form sketch and builds its solids in
  family coordinates. The mesh backend keeps just the triangles of each void and spends the family's shared CSG budget
  on the earlier solids it cuts. Adaptive families and project-view cuts call CSG separately.
- `family/constraints.rs`: its dimensions, labels, locks and EQ, solved as a type flexes; `family/constraints/pivot.rs`,
  lines and planes that turn about a pivot; `family/constraints/turn.rs`, Align turning a plane or a line onto a reference that
  isn't parallel; `family/constraints/moving.rs`, what a drag moves together through them; `family/constraints/copying.rs`,
  the copies a Ctrl+drag makes; `family/constraints/transform.rs`, what Rotate, Mirror and Scale do.
- `family/clipboard.rs`: what the clipboard holds, its text, and what each paste adds.
- `family/nested.rs`: nested families and their instances, built into the host.
- `family/visibility.rs`: Visibility Settings: which views and detail levels draw a form, a symbol or a nested instance.
- `family/select.rs`: what a family document selects (`Picked`), and what its selection's commands find: Filter's kinds,
  Select by ID's parts and the names of one (FE-20).
- `family/purge.rs`: what Purge Unused offers in a family, and taking it out (FE-19).
- `family/code.rs`: Model by Code, a form made by a script ([model by code](model-by-code.md)): the parameters it reads, run
  on a thread of its own under its limits; `family/code/api.rs` the Rhai engine and the functions a script calls;
  `family/code/shapes.rs` the profiles and solids they make, closed and turned outward. `commands/model_by_code.rs`: the
  `model_by_code` command.

In `crates/ui-egui`, the Family Editor:

- `editor.rs`: family drafts. `editor/document.rs`: the family document every family opens as. `editor/tabs.rs`: the documents open, as tabs beside the project's, and the rules for closing them.
- `editor/association.rs`: parameter associations. `editor/extrusion.rs`: a selected form's Properties.
- `editor/exists.rs`: Family Already Exists. `editor/types_dialog.rs`: Family Types. `editor/formula_cell.rs`: its formula cell's
  list of suggestions.
- `editor/temp_hide.rs`: the document's Temporary Hide/Isolate. `editor/views.rs`: its plans and elevations.
  `editor/view_graphics.rs`: each view's graphics for the session: Visibility/Graphics, visual style, Graphic Display
  Options, View Range, Selection Box, Hide in View and Override Graphics.
- `editor/line_tool.rs`: Line and Symbolic Line, the project's Detail Line in the family's plan: the Draw panel's shapes made
  into line, arc and curve symbols as their points are clicked, the Line Style panel and the Options Bar.
- `editor/groups.rs`: Create Group, Edit Group, Ungroup, the group's Properties, and Array with its dialog, clicks, preview
  and Number; `family/groups.rs` in the core holds groups and arrays, their checks, `arrayed` and `regroup`.
- `editor/rest_marks.rs`: the project's rest ring and marked points in a family's plan, and the alignment guides they lend.
- `editor/symbol_edit.rs`: Offset, Trim/Extend (Single, Multiple, to Corner) and Split Element on the symbols' lines.
- `editor/own_styles.rs`: Manage > Additional Settings, the project's Line Styles and Fill Patterns dialogs on the family's own
  ([styles a family carries](annotation-families.md#styles-a-family-carries)).
- `editor/cad_dialog.rs`: Insert > Import CAD's dialog, what each layer of a drawing becomes.
- `editor/revision_table.rs`: a title block's revision table: placed by its corner, and its Properties ([revisions](revisions.md)).
- `editor/find_replace.rs`: Find/Replace on the family's text. `editor/text_types.rs`: an annotation family's own text types in
  its document: a text's Type Selector and Edit Type, the types taken in when it opens ([annotation families](annotation-families.md#text-types)).
  `editor/writing.rs`: a text written where it stands on the canvas, as a note is, through the note's editor (`notes::NoteEdit`).
  `editor/edit_label.rs`: Edit Label, a label's parts picked from the family's parameters, and New Parameter ([annotation families](annotation-families.md#family-editor)).
  `editor/text_box.rs`: a text's and a label's box: its corner and side grips, its size given from its lettering's, and
  Align stretching a side of it onto a line ([annotation families](annotation-families.md#family-editor)).
- `editor/zoom.rs`: the zoom commands in the document's views and their Previous Pan/Zoom history, over the window's `zoom.rs`.
- `editor/sketch.rs`: sketch mode. `editor/path_edges.rs`: Pick Edges, a sweep's path along other forms' edges. `editor/sketch_dims.rs`: the dimensions while a form is sketched. `editor/shape_handles.rs`: a selected form's profile handles; `editor/handles3d.rs`: the same and its ends in {3D}; `editor/handle_params.rs`: a handle's drag through the parameter its place is. `editor/dimensions.rs`: their dimensions and Align.
- `editor/starter.rs`: the forms, planes and dimensions of a new family. `editor/truss.rs`: a truss family's sample truss, its webs and their rows.
- `editor/work_plane.rs`: its Work Plane dialog and Go To View.
- `editor/options.rs`: the family's options (Family Category and Parameters, Properties' Other).
- `editor/nested.rs`: its nested families (Load Family, Component, Edit Family). `editor/sweep_profile.rs`: a sweep's profile family, picked, placed, edited and loaded. `editor/pivot.rs`: its pivots and grips.
- `editor/connectors.rs`: a family's connectors in the document, placed from Create > Connectors, listed in the browser, typed
  in Properties. `editor/connector_marks.rs`: their symbols and arrows over {3D}, plans and elevations, lit and picked (an
  overlay drawn through a view's projection alone).
- `editor/origin_mark.rs`: the insertion point's mark over plans and elevations and, as a point in space, {3D}; Defines Origin ticked on a plane.
- `editor/lit3d.rs`: {3D} staged for the project's 3D view (`FamilyScene`), its selection and hover highlight. `editor/visibility.rs`: Family Element Visibility Settings.
- `editor/select_box.rs`: the selection, one set (FE-1), and the box a plan or an elevation selects with, window or crossing.
- `editor/selection.rs`: the selection's commands (FE-20): Filter, Select Previous, Select by ID, IDs of Selection, Select
  Elements by Face and Drag Elements on Selection.
- `editor/purge.rs`: Manage > Purge Unused in the family document (FE-19).
- `editor/paint.rs`: Paint (PT) and Remove Paint on a form's faces in {3D} (tests `tests/family_paint.rs`).
- `editor/drag_move.rs`: the selection moved by a drag, or copied with Ctrl.
- `editor/modify.rs`: the Modify panel's tools, in a plan, an elevation and a sketch.
- `editor/measure.rs`: Measure and Create Similar.
- `editor/linework.rs`: Edit Lines (symbolic lines sketched again), Join into Polyline, and an ellipse's or a spline's grips and rows.
- `editor/clipboard.rs`: the family's Clipboard panel, Ctrl+C, Ctrl+X and Ctrl+V, Paste Aligned.
- `editor/code_window.rs`: Model by Code's window, its numbered and coloured lines, Save and Close ([model by code](model-by-code.md#the-code-window); tests `tests/family_code.rs`).

## Pick New Host for an existing opening

`pick_new_host` takes `{id, wall, offset}` for a door or a window, below, and `{id, host, at?}` for a component, in the section
after; keys of the one given to the other are refused. `pick_new_host {id, wall, offset}` changes an ordinary door or window's host and its insertion-point distance from the target
wall's start, in millimetres (the opening centre while the family origin is at its datums). Both references accept an id or GUID. It delegates to `modify`; `Model::check` remains the
single source of fit, overlap and family-parameter validation. One successful call adds one undo step. Refusal preserves
the model and history. The element is never deleted/recreated: its id/GUID, mark, family/type, instance/project parameters,
sill and hand/facing flags remain. Tags and references continue to name the same opening. Families evaluate against the
new wall's thickness. Old/new wall cuts and their derived graphics follow the changed host reference.

The integrated family-origin semantics apply unchanged: `offset`/`sill` place the family's origin; `opening_middle` derives
the physical opening centre/bottom. A moved origin can give a valid door a negative stored sill. Rehosting keeps that sill,
the family origin and both flips, so its physical height is preserved on equal-base hosts. It neither recentres the family
nor settles an origin a second time. Mirrored and rotated targets use the existing placement transform.

`rehost.rs` limits eligibility to unpinned, ungrouped ordinary openings with ordinary straight source/target walls on the
same level and at the same `own_base` elevation (within 0.000001 mm). Curtain walls, panel replacement walls, curved, slanted or profiled walls,
grouped source or target walls, and any Edit Group session are refused. The original wall is not a new host: use Move
for same-wall changes. Different levels/bases are deferred rather than silently changing the sill datum. Existing policy
permitting a head above the wall top is retained. Flips stay relative to the target wall's interior/exterior faces;
reversing its axis may reverse the opening's world orientation. This is the agreed behavior, not a claim of native Revit parity.

The desktop exposes this in plans only ([desktop](desktop.md)); CLI and MCP execute the same command. No saved fields or
FORMAT change. `rehost_tests.rs` covers identity, parameters, flips, fit/refusal, group/curtain/curved controls, raised bases,
read-only, history, save/open, tags/dimensions, family thickness and fresh/incremental geometry. Source-backed external
family evaluators are not part of upstream main and need their own compatibility replay.
Slanted and profiled walls are supported by the model but remain outside this tool's scope. Both source and target
eligibility reject nonzero `slant` or a nonempty `profile`; tests verify atomic refusal and ordinary-wall controls.

## Component geometry in plans

Interactive plans use a grid of placed component envelopes, with 4,096 mm cells and a window that includes the rotated
viewport and the existing pan and pick margin. The grid crosses storeys. Each plan checks its own depth, cut and top,
so a tall component can appear on another storey. The grid also tracks model-line bounds, including families without
solids. Floor plans apply each line's visibility settings and check whether it reaches their depth and cut planes. Large
envelopes and unknown bounds stay eligible for a direct check.
Plan symbols remain eligible on their own level, even when their forms are too high or far away. Exports and sheets draw
through their full view.

The index lives in the model's derived cache, alongside the default shape cache. It retains geometry keys and local
envelopes for live components. Edits refresh changed entries and those that depend on the edited level, host or a host's
references. Type edits refresh hosted placements, and family edits use a new generation. The generation's lock serializes
index updates, including when several views ask together. Undo, redo and branching use the elements' revision snapshots.

Missing default shapes build on a dedicated pool of up to eight workers. The cache keeps their pieces, bounds and heights
under a shared 384 MiB budget and evicts least-recently-used shapes. Upright project plans use placed outlines and holes.
Draws retain the triangles needed for project cuts and painted surfaces, and the outlines retain shared nested identities
for picking. The shared shape cache keeps uncut family geometry. Each draw evaluates project cuts using the cutters in its
model snapshot. Model lines have a separate cache. Family editor plans reuse the same local build for projection and cut
outlines. Sweeps along a path, nested instances and adaptive geometry can require a build before their placed extent is known.

The ignored `zoomed_plan_bench` test measures a cold draw, redraw, pan, edit and fit. Set `PLAN_BENCH_SIDE` to change the
grid side length and run it with `cargo test --release -p bimcraft-core zoomed_plan_bench -- --ignored --nocapture`.


## Pick New Host for a component

`pick_new_host {id, host, at?}` moves one component of a work plane-based family (Place on Face, Work planes, above) to another
face, reference plane or level: `host` as `component` and `edit_work_plane` take it, `at` the point on it ([x, y, z] on a wall's
side or an upright plane, [x, y] elsewhere). It is the same element, changed in place: its id, GUID, type, parameters,
`mirrored`, `angle`, Offset from Host, Schedule Level, phase and design option, face paint, panel data and Cut Geometry ties
stay, tags and dimensions keep naming it, and it is one step to undo; the same place on the same host is none. From then on it
follows the new host and is deleted with it, its voids cut that one and the old one closes up.

`rehosted` (`commands/work_plane.rs`) is the one placing of a component on a host, which `edit_work_plane` runs with no point:
without `at` both take the nearest place on it. A point given is where the insertion point goes, then Offset from Host lifts it
along the face's normal; coming from a level that offset is 0, since the height over a level is no offset from a face; on a
level the component stands on it, which becomes its Schedule Level. The angle is measured from the new face (a wall's level
direction; east on a slab or a plane, tilted with it), so a move between a wall and a floor may change its heading in the
model. Another side of the same wall and another slope of the same roof (one face, `top`) are new places like any.

Where Edit Work Plane is lenient this is not: a point off the face (past a wall's end or height, outside a slab's outline or in
its opening: `HostAt::on`) is refused, so a component picked onto a face is on it; only the insertion point has to be, not the
family's whole outline. A wall's face counts as long as its location line, so the strip its exterior has past a corner is off
it. Refused too: a slanted wall (`Model::face_at` places on it as if it stood upright, off the face drawn), a component or
a host in a group, any Edit Group session, a pinned or an adaptive component, a shared nested instance (its host moves), and
a family that isn't work plane-based. Of a wall with an edited profile only the length and the height are looked at. A host's
phase and design option aren't, as in Place on Face. Several components at once are Edit Work Plane's.

`rehost.rs`: `component` (eligibility), `placed` (the component the command would leave, which the preview draws), `in_plan`
and `in_space` (what a pick in a plan or the 3D view asks for), `own` and `Scene::surface_past` (what the 3D pick looks through,
and what is behind it) and `corners` (the box of the preview). Tests: `rehost_component_tests.rs`; the window's, *Pick New
Host* in [desktop](desktop.md).
