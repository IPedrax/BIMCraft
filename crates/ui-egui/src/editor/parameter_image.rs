//! An embedded picture selected in Family Types or project Properties.
use crate::lang::t;
use bimcraft_core::texture::{MAX_BYTES, Picture};
use egui::{ColorImage, ComboBox, Role, TextStyle, TextWrapMode, TextureHandle, TextureOptions, Ui, WidgetInfo, WidgetText};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};

type Answer = Result<Picture, String>;

/// A single file request belongs to this open editor or inspector. Replacing the owner drops the receiver.
#[derive(Default)]
pub(crate) struct Picker {
    pending: Option<(egui::Id, u64, Receiver<Answer>)>,
    /// Browse… pressed this frame: where the file the app's own dialog gives goes, once the frame has ended.
    browse: Option<SyncSender<Answer>>,
}

impl Picker {
    fn begin(&mut self, row: egui::Id, frame: u64) -> SyncSender<Answer> {
        let (send, receive) = sync_channel(1);
        self.pending = Some((row, frame, receive));
        send
    }

    /// The request Browse… made this frame, for [`crate::BimApp::browse_picture`] to ask for its file.
    pub(crate) fn take_browse(&mut self) -> Option<SyncSender<Answer>> {
        self.browse.take()
    }

    /// A row hidden for a complete frame has lost its editing intent, even if the same row later returns.
    pub(crate) fn advance(&mut self, frame: u64) {
        if self.pending.as_ref().is_some_and(|(_, seen, _)| frame.saturating_sub(*seen) > 1) {
            self.pending = None;
        }
    }

    fn poll(&mut self, row: egui::Id, frame: u64) -> Option<Answer> {
        self.advance(frame);
        let (wanted, seen, receiver) = self.pending.as_mut()?;
        if *wanted != row {
            return None;
        }
        *seen = frame;
        let answer = match receiver.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => return None,
        };
        self.pending = None;
        answer
    }
}

impl crate::BimApp {
    /// Asks for a PNG or JPEG through the app's own file dialog, for the picture selector whose Browse… made `browse`.
    pub(crate) fn browse_picture(&mut self, ctx: &egui::Context, browse: Option<SyncSender<Answer>>) {
        let Some(send) = browse else { return };
        let dialog = rfd::AsyncFileDialog::new().add_filter(t("Pictures").to_string(), &["png", "jpg", "jpeg"]);
        self.ask_file(ctx, dialog, false, move |_, path| {
            // A selector closed or replaced meanwhile has dropped its end: the file is not taken.
            let _ = send.send(load(&path));
        });
    }
}

pub(crate) struct Selection {
    pub key: String,
    pub picture: Option<Picture>,
}

impl Selection {
    pub fn value(&self) -> serde_json::Value {
        if self.key.is_empty() { serde_json::Value::Null } else { serde_json::json!(self.key) }
    }
}

fn load(path: &std::path::Path) -> Result<Picture, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Picture::import(path.file_name().and_then(|s| s.to_str()).unwrap_or_default(), &bytes)
}

pub(crate) fn pick(
    ui: &mut Ui,
    picker: &mut Picker,
    owner: impl egui::AsIdSalt,
    label: &str,
    current: &str,
    project: &BTreeMap<String, Picture>,
    draft: &BTreeMap<String, Picture>,
) -> Option<Result<Selection, String>> {
    let id = ui.make_persistent_id(("family-parameter-image", owner, label));
    let frame = ui.ctx().cumulative_frame_nr();
    let selected = draft.get(current).or_else(|| project.get(current));
    let mut selection = None;
    ui.horizontal(|ui| {
        let edge = selected.map_or(0.0, |picture| {
            let name_width =
                WidgetText::from(picture.name()).into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, TextStyle::Button).size().x;
            let spacing = ui.spacing();
            let button_overhead = spacing.icon_width + spacing.icon_spacing + 2.0 * spacing.button_padding.x;
            let room = ui.available_width() - spacing.item_spacing.x - button_overhead;
            // Shrink the thumbnail to fit the name. For a long name, keep a small thumbnail and let the button elide the text.
            (room - name_width - 1.0).floor().max(12.0).min(room - 48.0).min(30.0)
        });
        if edge >= 12.0
            && let Some(picture) = selected
            && let Some((size, rgb)) = picture.thumbnail()
        {
            let texture_id = egui::Id::unique(("parameter-picture-thumbnail", current));
            let handle = ui.ctx().data_mut(|data| data.get_temp::<TextureHandle>(texture_id)).unwrap_or_else(|| {
                let h = ui.ctx().load_texture(current, ColorImage::from_rgb(size, rgb), TextureOptions::LINEAR);
                ui.ctx().data_mut(|data| data.insert_temp(texture_id, h.clone()));
                h
            });
            let size = handle.resolution_vec2();
            ui.image((handle.id(), size * (edge / size.max_elem().max(1.0))));
        }
        let r = ComboBox::from_id_salt(id)
            .selected_text(selected.map_or_else(|| t("(none)"), Picture::name))
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                if ui.selectable_label(current.is_empty(), t("(none)")).clicked() {
                    selection = Some(Ok(Selection { key: String::new(), picture: None }));
                }
                for (key, picture) in project.iter().chain(draft.iter().filter(|(k, _)| !project.contains_key(*k))) {
                    if ui.selectable_label(key == current, picture.name()).clicked() {
                        selection = Some(Ok(Selection { key: key.clone(), picture: None }));
                    }
                }
                if ui.button(t("Browse…")).clicked() {
                    picker.browse = Some(picker.begin(id, frame));
                }
            });
        r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, ui.is_enabled(), label));
        if let Some(picture) = selected {
            r.response.on_hover_text(picture.name());
        }
    });
    if selection.is_some() {
        picker.pending = None;
        return selection;
    }
    picker.poll(id, frame).map(|result| result.map(|picture| Selection { key: picture.id(), picture: Some(picture) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_or_superseded_picture_requests_cannot_install_a_file() {
        let row = egui::Id::unique("Thumbnail");
        let mut picker = Picker::default();
        let closed = picker.begin(row, 1);
        drop(picker);
        let mut picker = Picker::default();
        assert!(closed.send(Err("closed document".into())).is_err());
        let old = picker.begin(row, 2);
        let current = picker.begin(row, 2);
        assert!(old.send(Err("superseded browser".into())).is_err());
        assert!(picker.poll(egui::Id::unique("another element"), 3).is_none());
        picker.advance(4);
        assert!(current.send(Err("previous selection".into())).is_err());
        let current = picker.begin(row, 4);
        current.send(Err("current request".into())).unwrap();
        assert!(matches!(picker.poll(row, 5), Some(Err(e)) if e == "current request"));
    }
}
