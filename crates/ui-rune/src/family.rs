//! The Family Editor in Rune, slice 1 (the spine): a family is a document of its own, a draft in a private `Session`, with its own
//! history, saved to a file or loaded into the project through the core's `family` command. This is the part that needs no window:
//! the documents (`doc`, `docs`), "Family Already Exists" (`exists`) and the categories (`category`). The window is `ui/family/`
//! and the handlers are `app/family/`. The other modules were declared empty, each for the slice that fills it, so the two lanes of
//! the plan ([the family editor](../../../docs/areas/rune-family-editor.md)) share no file: all are filled now (`props` and `ribbon` by
//! slice 4, `tools` by 6, `dims` and `handles` by 7, `sketch` by 8, `adaptive` by 9).

pub mod adaptive;
pub mod category;
pub mod dialogs;
pub mod dims;
pub mod doc;
pub mod docs;
pub mod exists;
pub mod handles;
pub mod props;
pub mod ribbon;
pub mod scene;
pub mod select;
pub mod sketch;
pub mod tools;
pub mod views;

pub use doc::FamilyDoc;
pub use docs::{DocId, Families};
