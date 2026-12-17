//! The starting view, as Revit's: the Project Browser's Make Starting View (`browser.rs`) runs `starting_view` with the view
//! right-clicked and where it was last shown, and a project opens on it (`BimApp::new`) framed as it was then. The model holds
//! it (`bimcraft_core::starting_view`); the window only reads its views' cameras and sets them.

use crate::BimApp;
use crate::browser::Pick;

impl BimApp {
    /// Make Starting View on `pick`: `starting_view` with the view and, where it has been shown, its framing (a drawn view's
    /// middle and zoom, as the canvas keeps it) or camera (the 3D view's, while it is the 3D tab's view). A family document's
    /// view is none of the project's: nothing is run. Says so in the status line, or why it was refused.
    #[allow(clippy::todo)]
    pub(crate) fn make_starting_view(&mut self, pick: Pick) {
        let _ = pick;
        todo!()
    }

    /// The window on the project's starting view, if it has one that is still there: its view the one tab, active and in
    /// front, framed as it was made the starting view. A starting view whose view is gone leaves the window as it was.
    #[allow(clippy::todo)]
    pub(crate) fn apply_starting_view(&mut self) {
        todo!()
    }
}
