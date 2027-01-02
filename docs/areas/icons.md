# Drawing an icon

How to draw a tool's icon so that it belongs with the others. What the app does with the drawings is in
[the desktop](desktop.md); all of them are on the [catalog page](../icons/egui-catalog/preview.html).

## Who draws them

An icon is drawn in one of two ways only:

- **by hand**, by a person; or
- **by one of the best frontier models for artistic work**: as of 2026-12-31, Astra 6.3 or Opus 5.6.

An agent running on any other model doesn't draw or redraw one. It leaves the tool with an existing icon that fits, says in the pull
request that the icon is still to be drawn, and leaves it to one of the two. When better models come out the maintainers change this list; an
agent doesn't add itself to it.

Every icon is original. The motif may be a drafting convention (a section marker, a door's swing); the drawing is never another program's,
traced or copied (the clean-room rule).

## Two drawings for each icon

| | `crates/ui-egui/assets/icons/32/<Name>.svg` | `crates/ui-egui/assets/icons/16/<Name>.svg` |
|---|---|---|
| Shown | above 19 points: the ribbon's big buttons | up to 19 points: small buttons, menus, the pointer |
| Look | shaded, in the user's accent and greys | line work in one ink, the button's |
| Box | `viewBox="0 0 64 64"`, so 2 units are a pixel | `viewBox="0 0 16 16"` |
| Drawn with | `tools/icons/icon.py` | by hand: `stroke="#353535"`, 1.25 to 1.45 wide, round ends |

The 16 px drawing is a symbol of its own with the same motif, not the large one made smaller: three to five strokes.

## The colours

A master uses these nine colours, in uppercase, and no other. They are names more than colours: the app puts tones of the user's own accent in their
place (`icons/colours.rs`), so any other colour, a gradient or an opacity would stay as it is while the rest changes.

| | Top | Left, or front | Right |
|---|---|---|---|
| Accent | `#62A5F5` | `#3A88EE` | `#2D70CB` |
| Tinted grey | `#8DA3C3` | `#6D81A2` | `#546782` |

`#1F2021` outlines, `#8C95A3` is for line work on the bare ribbon, `#FFFFFF` for lettering on an accent face.

- **The accent goes on what the tool makes or changes**, the grey on what it belongs to: Window's panes in a grey frame, Gutter's trough on a grey
  eave. When the object is the tool (Wall, Floor, Roof), one main face or part of it is the accent. About a quarter to a half of the icon, in one place.
- **Light comes from above and the left.** The top is the lightest of its three tones and the right side the darkest. A face that is the icon's subject may be
  a step lighter than its side says (Wall's long face). When a drawing is mirrored its tones aren't: swap the left and right ones back.
- **Nothing is white or nearly so, and nothing is a hollow outline** of something solid: that is the glare these icons replaced.
- Red and green are for meaning, never for looks. An icon whose colour says something (Finish, Cancel) is painted in one ink by `icons::paint_inked`.

## The geometry

- **One axonometry**, `P` in `icon.py`: x up to the right, y up to the left, both at a slope of 1 in 2, z straight up. Things with a body are drawn in
  it; symbols, views and annotations are drawn flat, as they are on paper.
- **One roof pitch**: `PITCH` (1.1) in the axonometry, `FLAT_PITCH` in an elevation, about 42°, for every roof, a dormer's own too. A roof's visible slope faces right.
- **Objects turn the same way**: long side along x, from the lower left to the upper right.
- **An outline of 2 units** (one pixel) round every face; 1.4 to 1.7 for small parts inside. Joins and ends are round. Bare lines and arrows are 3 wide, with no outline.
- **It fills 54 to 58 of the 64 units** the longer way and is centred. `save` makes it smaller if it would touch the cell's edge.
- **An arrow** points at what it is about, and has a real head and shaft. A wedge or a sliver isn't read as an arrow.

## What goes wrong at 32 px

Every icon is judged at its actual size, where most first versions fail:

- **A part narrower than 5 units is lost** between its two outlines. Make it larger than it really is: Section's triangle stands further out of its circle than a drawing's.
- **Details below 3 units** (text, bolts, hatching) become a smudge. Leave them out, or keep two or three large ones.
- **An accent on a dark, hidden or thin side disappears.** Move it to a face that is seen in full.
- **Too many parts**: over about a dozen shapes, take away what the motif doesn't need, first of all the surroundings.
- **Two icons that look alike**: compare with the neighbours on its panel. Soffit is seen from below because from above it was Fascia.

## The steps

1. Look at the catalog page, and at the icons on the same panel. Say in one sentence what the tool does; the noun is the grey, the verb or the part it makes is the accent.
2. Start from the nearest of `tools/icons/examples.py`: a solid (Wall), an object with a part (Window), a repeated part (Stair), a roof, an action with an arrow
   (Attach), a flat symbol (Section). Copy it into a script outside the repository, `import` `icon.py` and draw. Paint from back to front.
3. `Icon.save()` writes the master. Look at it, enlarged and at its actual size, on dark and light, beside its neighbours, and look at the picture before going on:

   ```sh
   python3 tools/icons/icon.py sheet /tmp/icons.png MyTool Wall Roof Fascia
   ```

4. Redraw it until it is read at 32 px without its name. Two or three rounds are usual. An icon that needs explaining needs another motif.
5. Draw the 16 px one.
6. Add the variant to `Icon` and its outline geometry in `crates/ui-egui/src/icons.rs`, and an `<article>` for it in `docs/icons/egui-catalog/preview.html` (with the count in its heading), then print the
   cut sheets from that page:

   ```sh
   chromium --headless --no-pdf-header-footer --print-to-pdf=docs/icons/egui-catalog/cut-sheet.pdf "file://$PWD/docs/icons/egui-catalog/preview.html"
   ```

7. Check, then look at the real ribbon in each theme and with other accents (the folder gets a picture of each):

   ```sh
   python3 tools/icons/icon.py check
   BIMCRAFT_ICONS_DUMP=/tmp/ribbon cargo test -p bimcraft-ui-egui --lib -- icons:: shaded_icons
   ```

8. Show the person who asked the enlarged picture and the actual size before the pull request. Taste is theirs.
