//! Structure > Connection, in a plan and in the 3D view: click the beam, then the girder or the column that carries it; a cap plate
//! and a base plate take the column alone. The Options Bar has the connection's type, one the project has or one of the usual five,
//! and the side of the web a shear tab goes on. What meets what, and where the parts go, is the core's (`connection.rs`): this
//! holds the first pick and runs the one `connection` command.

use bimcraft_core::connection::{ConnectionKind, Side};
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model};
use egui::{ComboBox, Ui};
use serde_json::json;

use crate::lang::{t, tf};
use crate::{BimApp, Status, Tool};
use bimcraft_i18n::msg;

pub(crate) const TOOL: &str = msg!("Connection");
pub(crate) const TIP: &str = msg!(
    "Connection: click a beam, then the girder or the column it meets, for a shear tab, clip angles or a seat; a column for its cap or base plate"
);

/// A usual type's name, before the project has it, in the interface's language.
fn starter_name(kind: ConnectionKind) -> &'static str {
    match kind {
        ConnectionKind::ShearTab => msg!("Shear Tab"),
        ConnectionKind::ClipAngles => msg!("Double-Angle Clip"),
        ConnectionKind::Seat => msg!("Seat Angle"),
        ConnectionKind::CapPlate => msg!("Cap Plate"),
        ConnectionKind::BasePlate => msg!("Base Plate"),
    }
}

/// Whether a click on `id` would be taken now: a column for a plate (`plate`), a beam and then what carries it for the rest.
pub(crate) fn takes(tool: &Tool, plate: bool, m: &Model, id: Id) -> bool {
    let Tool::Connection(first) = tool else { return false };
    match m.elements.get(id) {
        Some(Element::Beam(_)) => !plate && *first != Some(id),
        Some(Element::StructuralColumn(_)) => plate || first.is_some(),
        _ => false,
    }
}

impl BimApp {
    /// The type the tool places and its kind: the Type Selector's or the Options Bar's while there is one, else the project's usual one, as
    /// Properties shows, else a shear tab.
    fn connection_type(&self) -> (String, ConnectionKind) {
        let of = |name: &str| {
            let have = self.session.model.types.connection.get(name).map(|t| t.kind);
            have.or_else(|| ConnectionKind::ALL.into_iter().find(|k| k.starter() == name))
        };
        let typed = |name: &str| Some((name.to_string(), of(name)?));
        let picked = self.types.get("connection").and_then(|name| typed(name));
        let usual = || self.session.model.default_type("connection").and_then(typed);
        picked.or_else(usual).unwrap_or_else(|| (ConnectionKind::ShearTab.starter().to_string(), ConnectionKind::ShearTab))
    }

    /// Whether the tool places a plate at a column's end, which takes one click.
    pub(crate) fn connects_plates(&self) -> bool {
        matches!(self.tool, Tool::Connection(_)) && self.connection_type().1.on_column()
    }

    pub(crate) fn connection_prompt(&self) -> &'static str {
        match (&self.tool, self.connection_type().1) {
            (_, ConnectionKind::BasePlate) => msg!("Click a structural column for the plate at its foot. Esc ends."),
            (_, ConnectionKind::CapPlate) => {
                msg!("Click a structural column for the plate on its top, bolted to a beam that rests there. Esc ends.")
            }
            (Tool::Connection(Some(_)), _) => msg!("Click the girder or the structural column the beam meets. Esc picks another beam."),
            _ => msg!("Click the beam to connect, then what carries it. Esc ends."),
        }
    }

    /// A click of the tool, on `id` where it is one it takes.
    pub(crate) fn connection_click(&mut self, id: Option<Id>) {
        let Tool::Connection(first) = self.tool else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let Some(id) = id.filter(|id| takes(&self.tool, self.connects_plates(), &model, *id)) else {
            self.status = Status { text: t(self.connection_prompt()).into(), error: false, folders: Vec::new() };
            return;
        };
        let (name, kind) = self.connection_type();
        let mut p = json!({"type": name});
        match first {
            _ if kind.on_column() => p["member"] = json!(id),
            Some(member) => (p["member"], p["support"]) = (json!(member), json!(id)),
            None => {
                self.tool = Tool::Connection(Some(id));
                return;
            }
        }
        if kind == ConnectionKind::ShearTab {
            p["side"] = json!(self.connection_side);
        }
        // Refused, the beam stays picked: another support may do.
        let Some(made) = self.run("connection", p) else { return };
        self.tool = Tool::Connection(None);
        let text = tf("{}: {} bolts, {} kg.", &[&name, &made["bolts"].to_string(), &made["weight_kg"].to_string()]);
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    pub(crate) fn connection_options(&mut self, ui: &mut Ui) {
        let (name, kind) = self.connection_type();
        let model = std::sync::Arc::clone(&self.session.model);
        let have = &model.types.connection;
        let l = ui.label(t("Type:"));
        let shown = |name: &str| match ConnectionKind::ALL.into_iter().find(|k| k.starter() == name && !have.contains_key(name)) {
            Some(k) => t(starter_name(k)).to_string(),
            None => name.to_string(),
        };
        let mut picked = None;
        let combo = ComboBox::from_id_salt("connection-type").selected_text(shown(&name)).width(170.0).show_ui(ui, |ui| {
            let missing = ConnectionKind::ALL.into_iter().map(|k| k.starter().to_string()).filter(|k| !have.contains_key(k));
            for each in have.keys().cloned().chain(missing) {
                if ui.selectable_label(each == name, shown(&each)).clicked() {
                    picked = Some(each);
                }
            }
        });
        combo.response.labelled_by(l.id);
        if let Some(picked) = picked {
            self.types.insert("connection", picked);
            // A plate has no first pick; a beam picked stays for another kind at its end.
            if self.connection_type().1.on_column() {
                self.tool = Tool::Connection(None);
            }
        }
        if kind == ConnectionKind::ShearTab {
            ui.separator();
            ui.label(t("Side:")).on_hover_text(t("Which side of the beam's web, looking from its start"));
            ui.radio_value(&mut self.connection_side, Side::Left, t("Left"));
            ui.radio_value(&mut self.connection_side, Side::Right, t("Right"));
        }
    }
}
