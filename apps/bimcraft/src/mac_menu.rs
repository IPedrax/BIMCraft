//! The app's own menu on macOS. winit's sends Quit straight to AppKit's `terminate:`, which ends the program with no question
//! about unsaved changes. Here Quit, by ⌘Q too, is a request the window reads, as the Dock's is.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::Context;
use muda::accelerator::{Accelerator, CMD_OR_CTRL, Code};
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

const QUIT: &str = "quit";

/// The menu, held while the window is open, and whether its Quit was chosen.
pub struct AppMenu {
    _menu: Menu,
    quit: Arc<AtomicBool>,
}

impl AppMenu {
    /// Puts the menu in place of winit's. An error leaves winit's.
    pub fn install(ctx: &Context) -> muda::Result<Self> {
        let about = PredefinedMenuItem::about(None, None);
        let (services, hide) = (PredefinedMenuItem::services(None), PredefinedMenuItem::hide(None));
        let (others, all) = (PredefinedMenuItem::hide_others(None), PredefinedMenuItem::show_all(None));
        let (first, second) = (PredefinedMenuItem::separator(), PredefinedMenuItem::separator());
        let quit = MenuItem::with_id(QUIT, "Quit BIMCraft", true, Some(Accelerator::new(CMD_OR_CTRL, Code::KeyQ)));
        let app = Submenu::with_items("BIMCraft", true, &[&about, &first, &services, &hide, &others, &all, &second, &quit])?;
        let menu = Menu::with_items(&[&app])?;
        let asked = Arc::new(AtomicBool::new(false));
        let (chosen, ctx) = (Arc::clone(&asked), ctx.clone());
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if event.id() == QUIT {
                chosen.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            }
        })));
        menu.init_for_nsapp();
        Ok(Self { _menu: menu, quit: asked })
    }

    /// Whether Quit was chosen since this was last asked.
    pub fn quit(&self) -> bool {
        self.quit.swap(false, Ordering::Relaxed)
    }
}
