//! Framing systems on `App`: the three action buttons' handlers, `ensure_system_type`, the manual system and its contour, Place
//! by 2 Clicks, the members report, and the rebuild of the systems a type or a rule changed. A child of `app` so it reaches the
//! private handlers (`exec`, `exec_batch`, `run`); the dialogs are `discipline/framing_*.rs`, the pure part `framing.rs`.

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::Element;
use serde_json::{Value, json};

use super::App;
use crate::discipline::framing_report;
use crate::discipline::report::Format;
use crate::framing::{self, Outline, Place};
use crate::lang::{t, tf};

impl App {
    /// The Framing System button. A system selected: its dialog. A wall, floor or roof selected: a new system on it. Nothing
    /// selected: a manual system made at once and its contour drawn, with no dialog.
    pub fn framing_system_action(&mut self) -> bool {
        if framing::selected_system(&self.session.model, &self.selection).is_some() {
            return self.open_discipline(crate::discipline::Kind::FramingSystem);
        }
        if framing::selected_host(&self.session.model, &self.selection).is_some() {
            if let Err(why) = self.ensure_system_type() {
                self.message = Some(why);
                return false;
            }
            return self.open_discipline(crate::discipline::Kind::FramingSystem);
        }
        self.create_manual_system()
    }

    /// Makes a Framing System type with a rule when the project has none, and answers the type's name. The rule made is
    /// `2x4 @ 406` and the type `Framing System Type`, made free of the names the project holds.
    pub fn ensure_system_type(&mut self) -> Result<String, String> {
        if let Some((name, _)) = self.session.model.types.framing_system.iter().find(|(_, t)| {
            t.framing_type.as_deref().is_some_and(|r| !r.trim().is_empty() && self.session.model.types.framing.contains_key(r))
        }) {
            return Ok(name.clone());
        }
        let existing_rule = self.session.model.types.framing.keys().next().cloned();
        let rule = existing_rule.clone().unwrap_or_else(|| framing::free_name("2x4 @ 406", self.session.model.types.framing.keys()));
        let type_name = framing::free_name("Framing System Type", self.session.model.types.framing_system.keys());
        let mut commands: Vec<(&'static str, Value)> = Vec::new();
        if existing_rule.is_none() {
            commands.push(("type", json!({"category": "framing", "name": rule})));
        }
        commands.push(("type", json!({"category": "framingsystem", "name": type_name, "framing_type": rule})));
        match self.exec_batch("Framing System Type", &commands) {
            Ok(_) => {
                self.settle();
                Ok(type_name)
            }
            Err(why) => Err(why),
        }
    }

    /// A manual Framing System with a type, selected, its contour in hand; no dialog. Cancel takes the system away.
    fn create_manual_system(&mut self) -> bool {
        let type_name = match self.ensure_system_type() {
            Ok(name) => name,
            Err(why) => {
                self.message = Some(why);
                return false;
            }
        };
        let name = framing::free_name(
            "Framing System",
            self.session.model.elements.values().filter_map(|e| match e {
                Element::FramingSystem(s) => Some(s.name.clone()),
                _ => None,
            }),
        );
        let params = json!({"kind": "manual", "name": name, "type": type_name});
        match self.exec("framing_system", &params) {
            Ok(reply) => {
                let Some(id) = reply["id"].as_u64() else {
                    self.message = Some(t("The framing system was not made.").to_string());
                    return false;
                };
                self.message = None;
                self.select(vec![id]);
                self.begin_outline(id, true);
                true
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }

    /// Starts drawing (or editing) the contour of `system`, with the points it has as the chain so far.
    pub fn begin_outline(&mut self, system: Id, created: bool) {
        self.close_menu();
        self.dialogs.clear();
        self.discipline_stale = true;
        self.framing.outline = Some(Outline { system, created });
        self.picked = match framing::system(&self.session.model, system) {
            Some(sys) => match &sys.outline {
                Some(o) if o.len() >= 3 => o.clone(),
                _ => sys
                    .envelope
                    .map_or_else(Vec::new, |[lo, hi]| vec![P2(lo[0], lo[1]), P2(hi[0], lo[1]), P2(hi[0], hi[1]), P2(lo[0], hi[1])]),
            },
            None => Vec::new(),
        };
        self.tool = Some("framing_outline");
        self.select(vec![system]);
        self.reland();
    }

    /// A click with a contour in hand: the point is already in `picked`; the chain follows the pointer from it.
    pub(super) fn framing_outline_point(&mut self) {
        self.reland();
    }

    /// Enter (or Finish): the contour drawn is the system's. The system's own `auto/` members follow it, as the command does.
    pub(super) fn framing_outline_finish(&mut self) -> bool {
        let Some(o) = self.framing.outline else { return false };
        if self.picked.len() < 3 {
            self.message = Some(t("Draw at least three points for the contour.").to_string());
            return true;
        }
        let outline: Vec<[f64; 2]> = self.picked.iter().map(|p| [p.0, p.1]).collect();
        let params = json!({"id": o.system, "outline": outline, "envelope": null, "generate": true});
        match self.exec("framing_system", &params) {
            Ok(done) => {
                let made = done["generated"]["created"].as_u64().unwrap_or(0).to_string();
                let kept = done["generated"]["updated"].as_u64().unwrap_or(0).to_string();
                let mut said = tf("Contour finished: {} members made, {} kept.", &[&made, &kept]);
                if let Some(first) = done["generated"]["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).next() {
                    said = format!("{said} {first}");
                }
                self.message = Some(said);
                self.end_outline();
                self.settle();
                true
            }
            Err(why) => {
                self.message = Some(why);
                true
            }
        }
    }

    /// Escape with a contour in hand: a system made for it goes, one that was being edited keeps its contour.
    pub(super) fn framing_outline_cancel(&mut self) -> bool {
        let Some(o) = self.framing.outline else { return false };
        if o.created {
            let _ = self.exec("delete", &json!({"ids": [o.system]}));
        }
        self.end_outline();
        self.select(Vec::new());
        self.message = Some(t("The contour was cancelled.").to_string());
        self.settle();
        true
    }

    fn end_outline(&mut self) {
        self.framing.outline = None;
        self.picked.clear();
        if self.tool == Some("framing_outline") {
            self.tool = None;
        }
        self.reland();
    }

    /// Place by 2 Clicks: the first click of a member is its start.
    pub fn begin_place(&mut self, system: Option<Id>, host: Option<Id>) {
        self.close_menu();
        self.dialogs.clear();
        self.discipline_stale = true;
        self.framing.place = Some(Place { system, host, start: None });
        self.picked.clear();
        self.tool = Some("framing_member");
        if let Some(id) = system.or(host) {
            self.select(vec![id]);
        } else {
            self.select(Vec::new());
        }
        self.reland();
    }

    /// A click with a member being placed: the first is its start, the second its end and the member.
    pub(super) fn framing_place_point(&mut self) {
        let Some(mut place) = self.framing.place else { return };
        match place.start {
            None => {
                if let Some(p) = self.picked.last().copied() {
                    place.start = Some(p);
                    self.framing.place = Some(place);
                }
            }
            Some(start) => {
                let Some(end) = self.picked.last().copied() else { return };
                if start.dist(end) <= bimcraft_core::model::TOL {
                    self.picked.pop();
                    self.reland();
                    return;
                }
                let member = self.placed_member(start, end, place.system.is_some());
                let mut params = json!({"members": [member]});
                if let Some(id) = place.system {
                    params["system"] = json!(id);
                }
                if let Some(id) = place.host {
                    params["host"] = json!(id);
                }
                match self.exec("framing_members", &params) {
                    Ok(done) => {
                        let key = done["members"][0]["key"].as_str().unwrap_or("").to_string();
                        self.message = Some(tf("Framing member {} placed.", &[&key]));
                        // The mode stays for a chain: the next click starts the next member.
                        if let Some(mut place) = self.framing.place {
                            place.start = None;
                            self.framing.place = Some(place);
                        }
                        self.picked.clear();
                        self.settle();
                    }
                    Err(why) => {
                        self.message = Some(why);
                        self.picked.pop();
                    }
                }
                self.reland();
            }
        }
    }

    /// The one member a pair of clicks makes: its key `manual/<n>` free in the place it goes, its role and section from the
    /// Options Bar, and its elevation.
    fn placed_member(&self, start: P2, end: P2, in_system: bool) -> Value {
        let m = &self.session.model;
        let settings = &self.bar.settings;
        let units = m.units;
        let role = settings.framing_role.name();
        let width = units.parse(&settings.text("framing_member.width", units)).filter(|x| *x > 0.0).unwrap_or(38.0);
        let depth = units.parse(&settings.text("framing_member.depth", units)).filter(|x| *x > 0.0).unwrap_or(89.0);
        let plies = settings.text("framing_member.plies", units).trim().parse::<u32>().ok().filter(|n| (1..=8).contains(n)).unwrap_or(1);
        let z = units.parse(&settings.text("framing_member.elevation", units)).unwrap_or(0.0);
        let mut n = 1;
        let key = loop {
            let key = format!("manual/{n}");
            let taken = m.elements.values().any(|e| match e {
                Element::FramingMember(mb) => mb.key == key,
                _ => false,
            });
            if !taken || n > 4999 {
                break key;
            }
            n += 1;
        };
        let _ = in_system;
        json!({
            "key": key,
            "role": role,
            "start": [start.0, start.1, z],
            "end": [end.0, end.1, z],
            "width": width,
            "depth": depth,
            "plies": plies
        })
    }

    /// Escape with a member being placed: the mode goes.
    pub(super) fn framing_place_cancel(&mut self) -> bool {
        if self.framing.place.take().is_none() {
            return false;
        }
        self.picked.clear();
        if self.tool == Some("framing_member") {
            self.tool = None;
        }
        self.reland();
        true
    }

    /// The Members button: a report of what is selected, as Markdown. Why not, in the status bar.
    pub fn framing_info_action(&mut self) -> bool {
        let m = &self.session.model;
        let (title, text) = if let Some(id) = framing::selected_system(m, &self.selection) {
            match framing_report::system_report(m, id) {
                Some(text) => ("Framing Members", text),
                None => return false,
            }
        } else if let Some(id) = framing::selected_member(m, &self.selection) {
            match framing_report::member_report(m, id) {
                Some(text) => ("Framing Member", text),
                None => return false,
            }
        } else if let Some(id) = framing::selected_host(m, &self.selection) {
            match self.exec("framing", &json!({"id": id})) {
                Ok(reply) => ("Framing Members", framing_report::host_report(id, &reply)),
                Err(why) => {
                    self.message = Some(why);
                    return false;
                }
            }
        } else {
            self.message = Some(t("Select a wall, floor, roof, framing system or framing member first.").to_string());
            return false;
        };
        self.open_report(title.to_string(), &text, Format::Markdown);
        true
    }

    /// Frame the selection to a rule: the one this window used last, else the only rule there is, else a choice among them.
    pub(super) fn frame_selection_with_rule(&mut self) -> bool {
        let m = &self.session.model;
        let hosts = self
            .selection
            .iter()
            .filter(|id| matches!(m.elements.get(**id), Some(Element::Wall(_) | Element::Floor(_) | Element::Roof(_))))
            .count();
        if hosts == 0 {
            self.message = Some(t("Select the walls, floors or roofs to frame first.").to_string());
            return false;
        }
        let rules = framing::rules(&self.session.model);
        let chosen = self.framing.frame_rule.clone().filter(|r| rules.contains(r)).or_else(|| rules.first().cloned());
        if rules.len() > 1 && self.framing.frame_rule.as_ref().is_none_or(|r| !rules.contains(r)) {
            return self.open_discipline(crate::discipline::Kind::FrameRule);
        }
        match chosen {
            Some(rule) => self.frame_selection_with(&rule),
            None => self.frame_selection_with_type(None),
        }
    }

    /// Frames the selected walls, floors and roofs to `rule`, as `frame` does.
    pub fn frame_selection_with(&mut self, rule: &str) -> bool {
        self.frame_selection_with_type(Some(rule))
    }

    fn frame_selection_with_type(&mut self, rule: Option<&str>) -> bool {
        let m = &self.session.model;
        let hosts: Vec<Id> = self
            .selection
            .iter()
            .copied()
            .filter(|id| matches!(m.elements.get(*id), Some(Element::Wall(_) | Element::Floor(_) | Element::Roof(_))))
            .collect();
        if hosts.is_empty() {
            self.message = Some(t("Select the walls, floors or roofs to frame first.").to_string());
            return false;
        }
        if let Some(rule) = rule {
            self.framing.frame_rule = Some(rule.to_string());
        }
        let params = match rule {
            Some(rule) => json!({"ids": hosts, "type": rule}),
            None => json!({"ids": hosts}),
        };
        match self.exec("frame", &params) {
            Ok(done) => {
                let n = hosts.len().to_string();
                let members = done["members"].as_u64().unwrap_or(0).to_string();
                let ty = done["type"].as_str().unwrap_or_default().to_string();
                let mut said = tf("{} framed as {}: {} members.", &[&n, &ty, &members]);
                if let Some(first) = done["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).next() {
                    said = format!("{said} {first}");
                }
                self.message = Some(said);
                self.settle();
                true
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }

    /// After a type or a rule was saved: the systems it changed are laid out again, as one undo step. `framed` is the type's or
    /// the rule's name. Errors of single systems are collected; the batch keeps the step whole.
    pub fn rebuild_framing_systems(&mut self, category: &str, name: &str) {
        let m = &self.session.model;
        let ids: Vec<(Id, String)> = m
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::FramingSystem(sys) => {
                    let touched = match category {
                        // One that lays beams has followed its type already.
                        "framingsystem" => sys.type_name == name && bimcraft_core::framing::beams::settings(m, sys).is_none(),
                        "framing" => sys.rule.framing_type.as_deref() == Some(name) && !sys.type_name.is_empty(),
                        _ => false,
                    };
                    touched.then(|| (*id, sys.type_name.clone()))
                }
                _ => None,
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        let commands: Vec<(&'static str, Value)> =
            ids.into_iter().map(|(id, ty)| ("framing_system", json!({"id": id, "type": ty, "generate": true}))).collect();
        match self.exec_batch("framing systems rebuilt", &commands) {
            Ok(_) => {
                self.settle();
            }
            Err(why) => {
                self.message = Some(why);
            }
        }
    }
}

/// A framing system's 2D box and heights, for its eight grips: its envelope, else its box as the core gives it.
pub fn system_box(m: &bimcraft_core::model::Model, id: Id) -> Option<([f64; 3], [f64; 3])> {
    let sys = framing::system(m, id)?;
    m.framing_system_box(sys)
}

/// The eight grips of a 2D box: its corners, then the middle of each side.
pub fn grip_points(lo: [f64; 3], hi: [f64; 3]) -> [P2; 8] {
    let (x0, y0, x1, y1) = (lo[0], lo[1], hi[0], hi[1]);
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    [P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1), P2(mx, y0), P2(x1, my), P2(mx, y1), P2(x0, my)]
}

/// The box a grip dragged to `p` makes: a corner takes both of its sides, a side's middle takes that side alone.
pub fn grip_box(lo: [f64; 3], hi: [f64; 3], grip: usize, p: P2) -> Option<([f64; 3], [f64; 3])> {
    let (mut a, mut b) = (lo, hi);
    let (x, y) = (p.0, p.1);
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    match grip {
        0 => (a[0], a[1]) = (x, y),
        1 => (b[0], a[1]) = (x, y),
        2 => (b[0], b[1]) = (x, y),
        3 => (a[0], b[1]) = (x, y),
        4 => a[1] = y,
        5 => b[0] = x,
        6 => b[1] = y,
        7 => a[0] = x,
        _ => return None,
    }
    // A box turns inside out rather than being refused: its corners stay the low and the high ones.
    let swap = |a: f64, b: f64| if a <= b { (a, b) } else { (b, a) };
    (a[0], b[0]) = swap(a[0], b[0]);
    (a[1], b[1]) = swap(a[1], b[1]);
    Some((a, b))
}

#[cfg(test)]
#[path = "framing_tests.rs"]
mod tests;
