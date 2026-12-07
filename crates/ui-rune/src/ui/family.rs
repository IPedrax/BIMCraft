//! The family window: while a family document is the window's, this replaces the project's (`ui::view`), as egui's document takes the
//! whole window. A strip of the open documents (and the project) over the ribbon (`panel/tabs.rs`, slice 4's: the one chrome, with a button for
//! every tool and dialog), the document's bar, its canvas (`canvas.rs`, slice 2's) and its panel (`panel.rs`, slice 4's), with the questions a
//! document asks (`ask.rs`). `dialog.rs` is slice 5's: the dialog open over the window.

mod adaptive;
mod ask;
mod canvas;
mod controls;
mod dialog;
mod dims;
mod handles;
mod panel;
mod scene;
mod sketch;
mod tools;
mod window;

// The project's sketch mode (`ui/boundary.rs`) wears the family's buttons, prompt and lines.
pub(super) use sketch::{drawn as sketch_shape, prompt as sketch_prompt};
pub(super) use window::button as bar_button;

pub use window::{on_key, view};

#[cfg(test)]
mod tests;
