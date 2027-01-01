# Revisions

What was issued, in order, and the clouds round what changed. Code: `crates/core/src/revisions.rs` (the model's part),
`commands/revisions.rs` (the commands), `crates/ui-egui/src/revisions.rs` (the window),
`revisions/on_sheet.rs` (Revisions on Sheet), `revisions/add_to_sheets.rs` (Add to Sheet: a revision's sheets searched for
and ticked, all in one step). Tests: `revision_tests.rs`, `revision_table_tests.rs` and the window's
`tests/revisions.rs`.

## The list

`Model::revisions` holds the project's revisions in order. Each is a part of the project with an id and a GUID; whatever points
at one (a cloud, a sheet) holds the GUID, so moving a row or giving it another number changes nothing else. A row has a number,
a date (kept as typed), a description, whom it was issued to and by, Issued, and what of it views draw (`show`: the cloud and
the tag, the tag, or neither). `revision` makes and changes one row, `revision_move`, `revision_merge` and `revision_delete`
do what they say, `revisions` lists them all or one sheet's. No command takes the whole list, so two people's edits of
different rows both stand.

A number is worked out from the row's place by its numbering (`Model::revision_numberings`, library entries): numbers from a
start with a least count of digits, letters without those left out, or a list of values, between a prefix and a suffix. Each
numbering counts its own rows. A number typed for a row stands in its place, and the row still counts. Ask
`Model::revision_number(guid, view or sheet)` for one. Numbers run through the project; with `revisions_by_sheet`
(`revision_settings` `by_sheet`) a revision's number is its place among its sheet's, so the first on every sheet is 1. A view
is numbered as the sheet it is on, and one on no sheet as a sheet of its own. The project's list then has no number for a row
but one typed, which is its number on every sheet. An issued revision keeps the number it has on each sheet it was issued with, so by sheet a command that would shift one is
refused: an earlier revision added to that sheet, or a view with a cloud of one placed on it or taken off. Two revisions can't be
typed the same number.

## Revision systems

A project may hold several lists, its **revision systems** (Design, Tender, Construction), of which one is current
(`revisions/systems.rs`). A system is a library entry (`Model::revision_systems`), each revision is of one (`Revision::system`)
and `Model::revision_system` names the current one; a new project, and a file from before FORMAT 60, has one, `Main`.
All the revisions stand in `Model::revisions`, and a revision's place, its number and what it moves or merges among are its own
system's (`revisions_of`, `revision_sequence`).

Views, sheets, title blocks, tags and schedules show the current system alone: `revisions_on`, `cloud_shown`, `cloud_tag_shown`
and `current_revisions` ask it. The other systems' revisions, clouds and tags are hidden, not changed, so switching back shows
them as they were. Numbers by sheet are counted over every system's (`all_revisions_on`), each by its own, so switching changes no
number and what is issued stays so. A new revision or cloud, a cloud copied from an issued one and one brought from another
project go in the current system. Two systems may each have a revision of the same number; a number given to a command is the
current one's.

`revision_system` makes one, switches (`current`), renames, duplicates and deletes; it is one step of Undo. A copy has the same
rows, none issued or on a sheet: the clouds stay with the system copied. Deleted, a system's revisions go with it, and with
`clouds: true` their clouds and tags; one with an issued revision is refused, and so is the only one. An issued revision keeps
its system, which may be renamed. `revision {id, system}` moves one that isn't issued,
to the end of the other's list, so the numbers of those issued there stay. One system is current for the whole
project, not a sheet at a time.

## The Revision Register

`Revision Register` is a field of a sheet list (`schedule/register.rs`) which stands for a column for each of the current system's
revisions, in the list's order; a sheet's cell is that revision's number there, empty where the sheet hasn't it. The columns are
made with the table, so they follow the list; the schedule keeps the one field, and its width, orientation and looks are all of
theirs. `register` on the field heads them by `description` (the default) or `date`, each falling back to the other and then to the
number; the field's own heading, or its `over`, stands over them all. With no revisions one empty column stands for them. Filters
and sorting read the sheet's numbers as one text, `1, 3`. No check reads it, and no cell of it is typed in. Core asks
`schedule::columns_of` which field each column is.

## 3D revision clouds

A project cloud is a model element with its own id, GUID, revision, mark and comments. Each view draws a projection of that
same cloud. Select the outline or its tag to edit the cloud in Properties. Deleting the cloud leaves its hosts in place.
A Revision Clouds schedule lists the cloud once, even when it follows several elements or appears in several views.

* **Free region.** In plan, choose **Annotate → 3D Revision Cloud** and click two opposite corners. The box runs from the
  plan level to the next level, or 3000 mm above the plan level where there is none. It can cover empty space. Drag a corner
  or edge in plan, use Move, or edit the six limits under **Cloud Bounds**. The box stays parallel to the model axes.
* **Linked elements.** Select one or more model elements. In **Properties → Revisions**, pick an open revision, or open
  **Revisions…** to make one. **Select Cloud** selects the cloud itself. Its outline encloses the visible parts of the
  linked elements in each view. Moving or resizing those elements changes the outline.
* **Change the definition.** Select the cloud together with the desired elements and use **Link Selected Elements** in Properties,
  or edit **Host IDs** by number. Both replace the existing list. **Detach Cloud**
  keeps the current model bounds as a free region. Both changes keep the same cloud id, revision and view settings.
  When a host is deleted the cloud follows those left. If the last host goes, the cloud keeps its last available bounds.

Choose **Show as** for the cloud and tag, the tag alone, or neither. **All visible views** includes views made later.
**Only these views** starts with the current views checked. The sheet numbers beside them help identify which drawings
will change. Clear the last view to hide the cloud everywhere. Save a 3D view to select it individually. In 3D, orbiting
tints linked hosts and shows free regions as wire boxes. **Tag only** skips both effects. The requested marks
return when the camera stops.

A sheet lists the revision once when any viewport shows an eligible cloud or tag. Crop, view depth, visibility and the
cloud's view list all matter. Other clouds, manual entries and the record of an earlier issue can keep a revision on a sheet.
Issuing a revision locks its clouds. Merging revisions preserves the individual clouds. Removing a revision with
`clouds:true` removes its clouds and leaves their hosts in place.

### Commands

Use `revision_cloud` to create or edit an object. A new one uses the last available open revision or starts one when
needed. The two corners give world coordinates in millimetres. Host and view references are stored as GUIDs. Omit a
field to keep its setting. Supply `"views":null` to return to all views or `"views":[]` to select none.

```text
@cloud = revision_cloud {"region":[[6150,-500,300],[8250,500,2600]],"mark":"RC-03"}
revision_cloud {"id":"@cloud.id","views":["Level 1","{3D}"],"comments":"Check opening clearance"}
revision_cloud {"id":"@cloud.id","hosts":[100003,100004]}
revision_cloud {"id":"@cloud.id","detach":true}
revision_cloud {"id":"@cloud.id","remove":true}
```

`element_revision` is a shortcut for a single host. Here `id` identifies that host. Give `revision` to select its cloud,
and optionally `show`, `views` or `remove`. Removing one host from a shared cloud keeps the other links.

## Hand-drawn clouds

Use a hand-drawn cloud for a note, dimension or area that belongs to a particular view or sheet. A hand-drawn cloud is a detail line with `cloud`, of the category `revisioncloud`: views hide and override clouds apart from lines. Its
arcs are `paper`, as long on paper as `Model::cloud_arc` says at the view's scale, or a length in the view's own terms.
Without an explicit choice a new cloud goes on the last open revision, or starts one when none is open.
A copy of an issued revision's cloud follows the same rule. A group with one is not copied: its members follow its type. A cloud brought from another project keeps its
revision by GUID, else brings its row, last in the list and not issued. `cloud` text naming no revision makes
one of that number (`Model::settle_revisions`), which is also how a file from before the list (FORMAT 22 to 28) gets its rows. The
revisions ticked for a sheet, and those of the clouds in a detail group's type, come the same way (`revisions::bring_ticked`,
`insert::bring_group_revisions`), and a sheet's are held to the list after each command (`Model::check_ticked`).

A cloud has a Mark and Comments (`DetailLine::mark`, `comments`), and its Properties show its revision's number, date and whom it
was issued to and by. A schedule of the category `revisioncloud` lists the project's own clouds, never a linked model's, with
these, the sheets each shows on and its view. No element changes when the list of revisions does, so the tables of clouds, and
those of sheets and of revisions, are made again after any change of the model (`schedule::rows::settled`, never the tables that
follow the elements alone).

## Sheets

`Model::revisions_on(sheet)` is what a title block and a revision table show: the revisions of its visible element marks,
the revisions of its hand-drawn clouds (its own and its views', where the crop leaves any of them; one hidden there by itself doesn't count, one hidden with its category or by its
revision's `show` does), those ticked for it by hand (`revision` `add_to`), and
those it was issued with, which stay after Issued is cleared until `remove_from` takes them off (`Model::why_on_sheet` says which
of the three it is).

The last of them in the list's order is the sheet's current revision (`Model::current_revision_said`): Current Revision, its Date,
its Description, Issued To and Issued By are among the built-in parameters of every sheet (`title_block::SHEET`). Edit Label
offers them for a title block family's labels, which letter them on each sheet of a sheet type with that title block; a sheet's
Properties show the same, read only, and a sheet list has them as fields.

A sheet's **Revision** (`Model::sheet_revision`) is the number of its current revision. A text typed for it (`Sheet::revision`,
from before the list, or for a sheet that needs no list) shows while the sheet has none of the list's; the file keeps it, so it is
back when the last revision goes off the sheet. While it has one, Properties show Revision read only and `modify` refuses another
text, saying to change the list; nothing typed is made into a revision of the list by itself.

`sheet_revisions` puts revisions on several sheets, or takes them off, in one step. Its dialog is **Revisions on Sheet**, from
Edit… in a sheet's Properties (`revisions/on_sheet.rs`), for the sheets picked: one a cloud puts on all of them is ticked and
fixed, an issued one is fixed as it is, and one on some of them shows as mixed.

## Tags

A cloud's tag is a `Tag` of a tag type for the category `revisioncloud`, and the type names the annotation family that draws it
(`TagType::family`, any tag type may). The first cloud makes `Revision Tag`, the type and its family: a triangle and a label of
the number, in a text type of the family's own. Edit Family opens it as any annotation family: lines, fills, labels of the date
or the description, fonts and sizes are the office's. A new cloud gets a tag of the default type; none by default, none is made.
The tag lives in its cloud's view, stands past its top right corner, and goes with it. Code: `tag_types.rs`,
`revisions.rs` (`tag_family`), `revision_tag_tests.rs`.

## Tables

Two, both the revisions of the sheet they are on (`revision_table_tests.rs`):

- A **revision schedule**, of the category `revision` (`Revision Schedule` is one every project has): the fields, sorts, filters
  and looks of any schedule, in the list's order unless sorted. Like any schedule it goes on many sheets, once each, but on
  each (`Schedule::by_sheet`) `schedule::table_on` lists that sheet's; opened, it lists the project's. A row's elements are
  its clouds.
- A **title block's table** (`family/revision_table.rs`): a symbol, `revisions`, of a title block family, so nobody places it
  sheet by sheet. Its corner never moves: it grows up from its bottom left or down from its top left, the latest farthest from
  the headings, or next to them with `descending` (Sort by Sequence). Its
  columns, widths, row and text heights are numbers or formulas of the family's parameters; a column may be `hidden`, kept and
  not drawn; a description too long for its column takes more lines and its row grows. Its height is Variable, up to `rows`
  revisions, or User Defined (`tall`, which a grip on its far edge drags): the latest that fit. Where some are left out
  the drawing's notes say so. `rotation` turns it by quarters about its corner; Modify > Rotate does too. A word wider than its column is broken where the column ends. The rows come with the title block's
  values (`title_block::values_on`), and the Family Editor, where there are none, draws two samples. Create > Detail >
  Revision Table places one (`editor/revision_table.rs`).

## Issued

`issued: true` records the sheets the revision is on (`issued_sheets`), so a cloud deleted for the next issue doesn't take the
row off the sheet. From then on `revisions::guard`, after every command, refuses what would change its row, its number (another
row moved before it, its numbering changed) or its clouds' shape or revision, until Issued is cleared. Deleting its clouds is
allowed. A copy of an issued cloud goes on the open revision.

## Review and issue in Central

A Central version records a shared step. A revision groups clouds and sheets for an issue. Many versions can contribute
to one issue. Each time a row changes from open to issued, the Central journal records the model at that version, the
author and the revision as it was numbered then. Reopening and reissuing a row keeps both issues in the history.
The model used to start the folder is **Initial model · v0**. Rows already issued at import have no earlier Central history.

1. In **Revisions**, choose the **Active revision** for new clouds in this window. Other writers keep their own choice.
   This choice lasts for the session. On opening a working copy, the last open revision is the default.
   Both **Revision Cloud** and **3D Revision Cloud** use this choice. You can also change it on the Options Bar.
   If a refresh shows the row was issued or removed, choose another open revision before drawing.
   Clicking a different row for review leaves the drawing choice alone.
2. Select a row and choose **Review changes…**. The first comparison uses the preceding issue in this revision system,
   or the initial model. An open row compares against the working copy, including unpublished edits. An issued row
   opens its latest recorded issue. Use **Compare from** and **Compare to** to inspect two earlier issues read-only.
3. Review added (green), modified (orange) and removed (red) model elements. The preview shows their 3D bounds
   with dashed previous extents and arrows for movement. Select a row and use **Fit Change**, or switch to plan or
   elevation. A change to a window can also change the cuts in its wall. The comparison skips annotations and sheets.
4. For an open row, check the changes to mark and choose **Create selected clouds**. Each new element gets a linked
   cloud. A modification gets a fixed region around both extents, a deletion around the earlier one. **Combine into
   one region** makes a single fixed box if all selected changes have bounds. The batch is one local undo step.
5. Check the clouds and affected sheets. **Save and review** publishes local work and reloads the comparison.
   Review the saved version, tick the confirmation and choose **Approve and issue**. The **Issued** checkbox in
   the register also opens this review. A newer model commit requires a refresh and another review. Borrowing and
   releasing elements alone keep the review valid.

The confirmation is the issuing writer's acknowledgement. Central does not enforce a separate reviewer role.
Standalone projects keep their existing issue controls.

## The window

At its top, the **Revision System** button switches between the project's systems; beside it New System…, Rename System…,
Duplicate System… and Delete System, which asks first, saying how many revisions and clouds go (`revisions/systems.rs` of the
window). A new one and a copy are switched to. Everything under it is the current system's.

View > Sheet Composition > Revisions: a row for each revision, typed into where it stands, its numbering sequence in the
**Numbering** column; under it what the picked rows can do and the sheets the one picked is on; at the foot the clouds' arcs on
paper, whether they are numbered by project or by sheet, and **Numbering…**. Each change is one step of Undo. The cloud
tool's Options Bar picks among the revisions not issued.

Ctrl or Cmd picks one more row, Shift all between. **Delete** takes the picked rows off (`revision_delete` with `ids`): where
any has clouds it asks first, saying how many go, and deletes them and their tags in the same step (`clouds: true`; without
it the command refuses). One issued among them, or one with a cloud in a group type, keeps them all.

**Numbering…** lists the project's sequences, each with its type (Numeric, Alphanumeric, Letters), a sample and how many
revisions use it: New, Edit, Duplicate (`revision_numbering` with `duplicate`) and Delete, for one not in use. Each opens a dialog of its own over the list
(`revisions/numbering.rs`), a setting to a row, with a sample of the numbers as they are typed; what the type doesn't use is
greyed, so nothing moves as it is picked. A sequence keeps
the type it was made with.

## Different from Revit on purpose

- Merging fills the kept row's blank cells from the row that goes; Revit drops its words.
- A project may have no revisions; Revit keeps one at the least.
- A number can be typed for a row, and Letters go on past Z (AA, AB).
- A sequence of values that runs out is an error that says to add to it.
- Revision systems and the Revision Register are ours: Revit has one list, and numbering sequences only.

## Not done yet

A format for dates, and a revision table in the ready-made title block.
