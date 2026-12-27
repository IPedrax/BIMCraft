//! Opening a folder in the system's file manager from the window.
//!
//! In the running application this reuses the PyAddins helper, which checks that the path is a folder and starts the
//! platform's file manager without a shell. Tests record the call instead of starting a process.

use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

/// Opens `path` (a folder) in the system's file manager.
pub(crate) fn open_folder(path: &Path) -> Result<(), String> {
    #[cfg(test)]
    {
        if !path.is_dir() {
            return Err(format!("{} is not a folder", path.display()));
        }
        OPENED.with(|o| o.borrow_mut().push(path.to_path_buf()));
        Ok(())
    }
    #[cfg(not(test))]
    {
        bimcraft_pyaddins::folder::show(path)
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static OPENED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) fn opened_folders() -> Vec<PathBuf> {
    OPENED.with(|o| o.borrow().clone())
}

#[cfg(test)]
pub(crate) fn clear_opened_folders() {
    OPENED.with(|o| o.borrow_mut().clear());
}
