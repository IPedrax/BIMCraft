# Revisions

What was issued, in order, and the clouds round what changed. Code: `crates/core/src/revisions.rs` (the model's part),
`commands/revisions.rs` (the commands), `crates/ui-egui/src/revisions.rs` (the window). Tests: `revision_tests.rs` and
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
`Model::revision_number(guid, view or sheet)` for one: numbers run through the project now, and the sheet is asked for so that
numbering by sheet needs no caller changed.

## Clouds

A cloud is a detail line with `cloud`, of the category `revisioncloud`: views hide and override clouds apart from lines. Its
arcs are `paper`, as long on paper as `Model::cloud_arc` says at the view's scale, or a length in the view's own terms. A new
one is on the last revision not issued, or on one made for it where the project has none. `cloud` text naming no revision makes
one of that number (`Model::settle_revisions`), which is also how a file from before the list (FORMAT 22) gets its rows.

## Sheets

`Model::revisions_on(sheet)` is what a title block and a revision table show: the revisions of the clouds the sheet shows (its
own and its views', where the crop leaves any of them, hidden or not), those ticked for it by hand (`revision` `add_to`), and
those it was issued with. Title blocks have Current Revision, its Date, its Description, Issued To and Issued By.

## Issued

`issued: true` records the sheets the revision is on (`issued_sheets`), so a cloud deleted for the next issue doesn't take the
row off the sheet. From then on `revisions::guard`, after every command, refuses what would change its row, its number (another
row moved before it, its numbering changed) or its clouds' shape or revision, until Issued is cleared. Deleting its clouds is
allowed. A copy of an issued cloud goes on the open revision.

## The window

View > Sheet Composition > Revisions: a row for each revision, typed into where it stands; under it what the picked row can do
and the sheets it is on; at the foot the clouds' arcs on paper and the numberings. Each change is one step of Undo. The cloud
tool's Options Bar picks among the revisions not issued.

## Not done yet

Tags of clouds, a revision table (a schedule and a title block's), numbers counted by sheet, and a format for dates.
