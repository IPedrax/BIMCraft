//! Underlay Settings (UD), egui's `underlay_window`: the view shown under the plan on screen, whether it is shown, its colour, its fills and
//! annotation, whether it is drawn in front, and where it lies. Every change is one `underlay` command of the core on the plan, so the plan
//! draws it at once and it is saved with the view. egui's Move and Rotate pick two points in the view; a dialog cannot pick in the plan, so
//! the place is typed here (millimetres east and north, degrees), and Reset Position puts it back on the internal origin.

use bimcraft_core::ids::Id;
use bimcraft_core::underlay::{self, Kind as ViewKind, Underlay};
use rune::TextEdit;
use serde_json::{Value, json};

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section, edits, typed};
use crate::lang::{t, tf};

/// The colours offered besides any other (egui's `SWATCHES`), by their hex: a colour has the same name in every language.
const SWATCHES: [[u8; 3]; 8] =
    [underlay::COLOR, [220, 50, 47], [211, 54, 130], [108, 113, 196], [38, 139, 210], [42, 161, 152], [133, 153, 0], [128, 128, 128]];
/// The width of the labels, points.
const LABEL: f32 = 150.0;

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// `n` as a person types it: no trailing zeros, at most two decimals.
fn plain(n: f64) -> String {
    format!("{}", (n * 100.0).round() / 100.0 + 0.0)
}

/// A box read as a number: one that is no number (or none a drawing can hold) is said in the dialog, never sent.
fn number(edit: &TextEdit) -> Result<f64, String> {
    let text = typed(edit);
    match text.trim().parse::<f64>() {
        Ok(n) if n.is_finite() => Ok(n),
        _ => Err(tf("{} is not a number", &[&text.trim().chars().take(40).collect::<String>()])),
    }
}

/// The dialog: the plan on screen as it was when the dialog last read it.
pub struct UnderlaySet {
    /// The plan on screen, when it can have an underlay.
    view: Option<Id>,
    name: String,
    /// The views the underlay may show: the plans but the one it is of (a section or an elevation is drawn by a worker in egui, not on the
    /// frame), by id and in words.
    sources: Vec<(Id, String)>,
    /// What the plan holds now, none when it has no underlay.
    held: Option<Underlay>,
    /// The place among `sources` of the view the underlay shows.
    current: Option<usize>,
    /// East, north and the angle: what Apply sends.
    boxes: Vec<TextEdit>,
    error: Option<String>,
}

impl UnderlaySet {
    pub fn open() -> UnderlaySet {
        UnderlaySet {
            view: None,
            name: String::new(),
            sources: Vec::new(),
            held: None,
            current: None,
            boxes: edits([String::new(), String::new(), String::new()]),
            error: None,
        }
    }

    /// Reads the plan as the project holds it now; `fill` puts what it holds in the three boxes (it does not while something else changed,
    /// so a number half typed stays).
    fn read(&mut self, host: &dyn Host, fill: bool) {
        let m = host.model();
        let Some(view) = self.view.filter(|v| underlay::kind(m, *v).is_some()) else {
            self.view = None;
            return;
        };
        self.name = m.view_name(view).unwrap_or_default().to_string();
        self.sources = underlay::candidates(m, view)
            .into_iter()
            .filter(|id| underlay::kind(m, *id) == Some(ViewKind::Plan))
            .map(|id| (id, format!("{}  ({})", m.view_name(id).unwrap_or_default(), t("Floor Plan"))))
            .collect();
        self.held = underlay::of(m, view).cloned();
        self.current = self.held.as_ref().and_then(|u| self.sources.iter().position(|(id, _)| m.elements.id(u.view) == Some(*id)));
        if fill {
            let (x, y, a) = self.held.as_ref().map_or((0.0, 0.0, 0.0), |u| (u.offset.0, u.offset.1, u.angle));
            self.boxes = edits([plain(x), plain(y), plain(a)]);
        }
    }

    /// One `underlay` command on the plan: its refusal is said in the dialog.
    fn send(&mut self, mut params: Value, fill: bool, host: &mut dyn Host) {
        let Some(view) = self.view else { return };
        params["view"] = json!(view);
        match host.execute("underlay", &params) {
            Ok(_) => {
                self.error = None;
                self.read(host, fill);
            }
            Err(why) => self.error = Some(why),
        }
    }

    fn check(action: &'static str, label: &str, on: bool, enabled: bool) -> Vec<Cell> {
        vec![Cell::Check { action, arg: 0, label: t(label).to_string(), on, enabled }]
    }
}

impl Discipline for UnderlaySet {
    fn title(&self) -> String {
        t("Underlay Settings").to_string()
    }

    fn about(&self) -> String {
        match self.view {
            Some(_) => tf("The underlay of {}", &[&self.name]),
            None => t("Underlay Settings is for a plan: open one first.").to_string(),
        }
    }

    fn width(&self) -> f32 {
        480.0
    }

    fn opened(&mut self, host: &mut dyn Host) {
        self.view = host.plan_shown();
        self.read(host, true);
    }

    fn sections(&self) -> Vec<Section> {
        if self.view.is_none() {
            return Vec::new();
        }
        let held = self.held.as_ref();
        let on = |f: fn(&Underlay) -> bool| held.is_some_and(f);
        let mut rows = vec![
            Self::check("on", "Show Underlay", on(|u| u.on), held.is_some()),
            vec![Cell::text(t("View"), LABEL), Cell::Pick { pick: 0, width: 260.0 }],
        ];
        let Some(u) = held else { return vec![Section::new("", rows)] };
        rows.push(vec![Cell::text(t("Color"), LABEL), Cell::Pick { pick: 1, width: 130.0 }]);
        rows.push(Self::check("fills", "Show fills and patterns", u.fills, true));
        rows.push(Self::check("hide", "Hide annotation", u.hide_annotation, true));
        rows.push(Self::check("front", "In front of the view", u.front, true));
        let place = vec![
            vec![Cell::text(t("East, north (mm)"), LABEL), Cell::field(0, t("East"), "0", 100.0), Cell::field(1, t("North"), "0", 100.0)],
            vec![
                Cell::text(t("Angle (degrees)"), LABEL),
                Cell::field(2, t("Angle"), "0", 100.0),
                Cell::button("position", 0, t("Apply"), true),
                Cell::button("reset", 0, t("Reset Position"), !u.placed()),
            ],
        ];
        vec![Section::new("", rows), Section::new(t("Position"), place)]
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.boxes.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.boxes.get_mut(i)
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        match pick {
            0 => Some(Choice {
                name: t("View").to_string(),
                options: self.sources.iter().map(|(_, words)| words.clone()).collect(),
                current: self.current,
            }),
            1 => Some(Choice {
                name: t("Color").to_string(),
                options: SWATCHES.iter().map(|c| hex(*c)).collect(),
                current: self.held.as_ref().and_then(|u| SWATCHES.iter().position(|c| *c == u.color)),
            }),
            _ => None,
        }
    }

    fn choose(&mut self, pick: usize, option: usize, host: &mut dyn Host) {
        match pick {
            0 => {
                if let Some(&(id, _)) = self.sources.get(option) {
                    self.send(json!({"source": id}), false, host);
                }
            }
            1 => {
                if let Some(c) = SWATCHES.get(option) {
                    self.send(json!({"color": c}), false, host);
                }
            }
            _ => {}
        }
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        if action == "close" {
            return Outcome::Close;
        }
        let Some(u) = self.held.clone() else { return Outcome::Keep };
        let (params, fill) = match action {
            "on" => (json!({"on": !u.on}), false),
            "fills" => (json!({"fills": !u.fills}), false),
            "hide" => (json!({"hide_annotation": !u.hide_annotation}), false),
            "front" => (json!({"front": !u.front}), false),
            "reset" => (json!({"reset": true}), true),
            "remove" => (json!({"source": Value::Null}), true),
            "position" => {
                let [x, y, a] = self.boxes.as_slice() else { return Outcome::Keep };
                match (number(x), number(y), number(a)) {
                    (Ok(x), Ok(y), Ok(a)) => (json!({"offset": [x, y], "angle": a}), true),
                    (Err(why), _, _) | (_, Err(why), _) | (_, _, Err(why)) => {
                        self.error = Some(why);
                        return Outcome::Keep;
                    }
                }
            }
            _ => return Outcome::Keep,
        };
        self.send(params, fill, host);
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        let mut remove = Foot::new("remove", t("Remove Underlay"), false);
        remove.on = self.held.is_some();
        let mut foot = Vec::new();
        if self.view.is_some() {
            foot.push(remove);
        }
        foot.push(Foot::new("close", t("Close"), true));
        foot
    }

    fn notes(&self) -> Vec<String> {
        match self.view {
            Some(_) => vec![t("A working aid: an underlay is not printed or exported.").to_string()],
            None => Vec::new(),
        }
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::discipline::Kind;
    use crate::views::ViewKind as Shown;

    /// The house's first level on screen, and a plan view of it made to stand under it.
    fn with_a_plan_view() -> (App, Id, Id) {
        let mut app = App::sample();
        let level = app.level.expect("a level");
        let made = app.session.execute("duplicate_view", &json!({"view": level, "mode": "duplicate"}));
        let copy = made.expect("a plan view")["id"].as_u64().expect("its id");
        (app, level, copy)
    }

    fn held(app: &App, view: Id) -> Option<Underlay> {
        underlay::of(&app.session.model, view).cloned()
    }

    #[test]
    fn a_view_picked_is_the_underlay_and_every_switch_and_colour_is_the_command_on_the_plan() {
        let (mut app, level, copy) = with_a_plan_view();
        assert!(app.open_discipline(Kind::UnderlaySettings));
        let d = app.dialogs.discipline.as_ref().expect("the dialog");
        assert!(d.dialog.about().contains(app.session.model.view_name(level).unwrap_or_default()), "{}", d.dialog.about());
        let none = d.dialog.sections().iter().flat_map(|s| &s.rows).flatten().filter(|c| matches!(c, Cell::Check { .. })).count();
        assert_eq!(none, 1, "with no underlay only Show Underlay is there, and it cannot be turned");
        let options = d.dialog.choice(0).expect("the views").options;
        let at =
            options.iter().position(|o| o.starts_with(app.session.model.view_name(copy).unwrap_or_default())).expect("the copy is offered");
        app.discipline_choose(0, at);
        assert_eq!(
            app.dialogs.discipline.as_ref().and_then(|o| o.dialog.choice(0)).and_then(|c| c.current),
            Some(at),
            "the view shown is the one in force"
        );
        let u = held(&app, level).expect("an underlay");
        assert!(u.on && u.fills && u.hide_annotation && !u.front, "{u:?}");
        assert_eq!(app.session.model.elements.id(u.view), Some(copy));
        for (action, check) in [
            ("fills", (|u: &Underlay| u.fills) as fn(&Underlay) -> bool),
            ("hide", |u| u.hide_annotation),
            ("front", |u| u.front),
            ("on", |u| u.on),
        ] {
            let before = check(&held(&app, level).expect("an underlay"));
            app.discipline_press(action, 0);
            assert_eq!(check(&held(&app, level).expect("an underlay")), !before, "{action}");
        }
        app.discipline_choose(1, 3);
        assert_eq!(held(&app, level).expect("an underlay").color, SWATCHES[3]);
        app.discipline_choose(1, 99);
        app.discipline_choose(0, 999);
        assert_eq!(held(&app, level).expect("an underlay").color, SWATCHES[3], "a choice that is not there changes nothing");
    }

    #[test]
    fn the_place_is_typed_applied_and_reset_and_a_word_in_a_box_is_said_not_sent() {
        let (mut app, level, copy) = with_a_plan_view();
        app.show_as_underlay(copy);
        assert!(app.open_discipline(Kind::UnderlaySettings));
        let type_in = |app: &mut App, i: usize, text: &str| {
            let o = app.dialogs.discipline.as_mut().expect("the dialog");
            o.dialog.edit_mut(i).expect("a box").text = text.to_string();
        };
        let reset_on = |app: &App| {
            let d = &app.dialogs.discipline.as_ref().expect("the dialog").dialog;
            d.sections().iter().flat_map(|s| &s.rows).flatten().any(|c| matches!(c, Cell::Button { action: "reset", on: true, .. }))
        };
        assert!(!reset_on(&app), "it is on the internal origin: nothing to reset");
        type_in(&mut app, 0, "1500");
        type_in(&mut app, 1, "-250.5");
        type_in(&mut app, 2, "30");
        app.discipline_press("position", 0);
        let u = held(&app, level).expect("an underlay");
        assert_eq!((u.offset.0, u.offset.1, u.angle), (1500.0, -250.5, 30.0), "{u:?}");
        type_in(&mut app, 0, "east");
        app.discipline_press("position", 0);
        let said = app.dialogs.discipline.as_ref().and_then(|o| o.dialog.error().map(str::to_string));
        assert_eq!(said.as_deref(), Some("east is not a number"));
        assert_eq!(held(&app, level).expect("an underlay").offset.0, 1500.0, "nothing was sent");
        for hostile in ["NaN", "inf", "1e999", ""] {
            type_in(&mut app, 1, hostile);
            app.discipline_press("position", 0);
            assert_eq!(held(&app, level).expect("an underlay").offset.1, -250.5, "{hostile:?} was not sent");
        }
        type_in(&mut app, 0, "1e12");
        type_in(&mut app, 1, "0");
        app.discipline_press("position", 0);
        let said = app.dialogs.discipline.as_ref().and_then(|o| o.dialog.error().map(str::to_string));
        assert!(said.is_some_and(|w| w.contains("must be a point")), "the core's refusal is the dialog's");
        assert_eq!(held(&app, level).expect("an underlay").offset.0, 1500.0);
        app.discipline_press("reset", 0);
        let u = held(&app, level).expect("an underlay");
        assert!(u.placed(), "{u:?}");
        let boxes =
            app.dialogs.discipline.as_ref().map(|o| (0..3).filter_map(|i| o.dialog.edit(i).map(|e| e.text.clone())).collect::<Vec<_>>());
        assert_eq!(boxes, Some(vec!["0".to_string(); 3]), "the boxes show where it lies now");
        assert!(!reset_on(&app), "and there is nothing left to reset");
    }

    #[test]
    fn remove_takes_the_underlay_away_and_a_view_that_cannot_have_one_says_so() {
        let (mut app, level, copy) = with_a_plan_view();
        app.show_as_underlay(copy);
        assert!(app.open_discipline(Kind::UnderlaySettings));
        assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.foot().iter().any(|f| f.action == "remove" && f.on)));
        app.discipline_press("remove", 0);
        assert!(held(&app, level).is_none());
        assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.foot().iter().any(|f| f.action == "remove" && !f.on)));
        assert!(app.open_named("3d"));
        assert_eq!(app.view, Shown::View3D(None));
        assert!(app.open_discipline(Kind::UnderlaySettings), "it opens, and says what it is for");
        let d = &app.dialogs.discipline.as_ref().expect("the dialog").dialog;
        assert!(d.sections().is_empty() && d.about().contains("plan"), "{}", d.about());
        assert!(d.foot().iter().all(|f| f.action == "close"));
        assert!(!app.discipline_press("close", 0), "Close closes it");
    }
}
