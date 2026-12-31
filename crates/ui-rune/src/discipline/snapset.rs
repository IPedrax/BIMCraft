//! Manage > Snaps (egui's `snaps_window`): what a picked point sticks to, the angles a direction steps by, and the alignment guides. The
//! switches are the plan's own (`Snapper::snaps`, which no command holds), so a press changes them through the [`Host`] and is in force
//! at once. Grid snapping is the window's too (`Snapper::grid_snapping`): a free point goes to the nearest crossing of the view's enabled
//! background grid. egui's Guide style (how the alignment guides are drawn) is left out: Rune draws one.

use bimcraft_core::snap::{Kind as Snap, Snaps};
use rune::TextEdit;

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section};
use crate::lang::t;

/// The angles a direction snaps to multiples of, degrees: none, or every one of these (egui's list).
const ANGLE_STEPS: [f64; 6] = [0.0, 5.0, 15.0, 30.0, 45.0, 90.0];
/// The reach of an alignment guide, screen pixels (egui's slider is 2 to 32).
const TOLERANCES: [f32; 6] = [2.0, 4.0, 8.0, 16.0, 24.0, 32.0];
/// The object snaps, in the order egui lists them.
const KINDS: [Snap; 10] = [
    Snap::Endpoint,
    Snap::Midpoint,
    Snap::Intersection,
    Snap::Centre,
    Snap::Perpendicular,
    Snap::Quadrant,
    Snap::Tangent,
    Snap::Nearest,
    Snap::Anchor,
    Snap::Point,
];

/// The switch of `kind`, or none for a kind that has no switch.
fn switch(s: &mut Snaps, kind: Snap) -> Option<&mut bool> {
    Some(match kind {
        Snap::Endpoint | Snap::Connector => &mut s.endpoint,
        Snap::Midpoint => &mut s.midpoint,
        Snap::Intersection => &mut s.intersection,
        Snap::Centre => &mut s.centre,
        Snap::Perpendicular => &mut s.perpendicular,
        Snap::Quadrant => &mut s.quadrant,
        Snap::Tangent => &mut s.tangent,
        Snap::Nearest => &mut s.nearest,
        Snap::Anchor => &mut s.annotation,
        Snap::Point => &mut s.cloud,
        Snap::Angle | Snap::Free => return None,
    })
}

fn is_on(s: &Snaps, kind: Snap) -> bool {
    let mut copy = *s;
    switch(&mut copy, kind).is_some_and(|b| *b)
}

fn angle_name(step: f64) -> String {
    if step >= 1.0 { format!("{step}\u{b0}") } else { t("Off").to_string() }
}

/// The dialog: the snaps as they stood when it opened, changed as they are pressed.
pub struct SnapSet {
    snaps: Snaps,
    grid: bool,
}

impl SnapSet {
    pub fn open() -> SnapSet {
        SnapSet { snaps: Snaps::default(), grid: false }
    }

    fn check(action: &'static str, arg: usize, label: &str, on: bool) -> Vec<Cell> {
        vec![Cell::Check { action, arg, label: t(label).to_string(), on, enabled: true }]
    }
}

impl Discipline for SnapSet {
    fn title(&self) -> String {
        t("Snaps").to_string()
    }

    fn about(&self) -> String {
        t("What a picked point sticks to. A change is in force at once.").to_string()
    }

    fn width(&self) -> f32 {
        420.0
    }

    fn opened(&mut self, host: &mut dyn Host) {
        self.snaps = host.snaps_in_force();
        self.grid = host.grid_snapping_in_force();
    }

    fn sections(&self) -> Vec<Section> {
        let s = &self.snaps;
        let mut kinds: Vec<Vec<Cell>> = KINDS
            .iter()
            .enumerate()
            .map(|(i, k)| vec![Cell::Check { action: "snap", arg: i, label: t(k.name()).to_string(), on: is_on(s, *k), enabled: true }])
            .collect();
        kinds.push(vec![Cell::text(t("Angle steps"), 140.0), Cell::Pick { pick: 0, width: 140.0 }]);
        let mut guides = vec![Self::check("guides", 0, "Alignment Guides", s.alignment_guides)];
        if s.alignment_guides {
            guides.push(vec![Cell::text(t("Snap tolerance"), 140.0), Cell::Pick { pick: 1, width: 140.0 }]);
            guides.push(Self::check("grids", 0, "Guides from grids", s.guides_from_grids));
            guides.push(Self::check("hover", 0, "Mark on hover", s.mark_on_hover));
            guides.push(Self::check("whole", 0, "Guides from the whole model", s.guides_from_whole_model));
        }
        let mut grid = vec![Self::check("lattice", 0, "Grid snapping", self.grid)];
        grid.push(vec![Cell::text(
            t("Applies to all views; snaps to the active view's enabled main grid or subgrid, even when hidden"),
            400.0,
        )]);
        vec![Section::new(t("Object Snaps"), kinds), Section::new("", guides), Section::new("", grid)]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        match pick {
            0 => Some(Choice {
                name: t("Angle steps").to_string(),
                options: ANGLE_STEPS.iter().map(|a| angle_name(*a)).collect(),
                current: ANGLE_STEPS.iter().position(|a| *a == self.snaps.angle),
            }),
            1 => Some(Choice {
                name: t("Snap tolerance").to_string(),
                options: TOLERANCES.iter().map(|px| format!("{px} px")).collect(),
                current: TOLERANCES.iter().position(|px| *px == self.snaps.alignment_tolerance),
            }),
            _ => None,
        }
    }

    fn choose(&mut self, pick: usize, option: usize, host: &mut dyn Host) {
        match pick {
            0 => self.snaps.angle = ANGLE_STEPS.get(option).copied().unwrap_or(self.snaps.angle),
            1 => self.snaps.alignment_tolerance = TOLERANCES.get(option).copied().unwrap_or(self.snaps.alignment_tolerance),
            _ => return,
        }
        host.put_snaps(self.snaps);
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        let s = &mut self.snaps;
        match action {
            "snap" => {
                if let Some(on) = KINDS.get(arg).and_then(|k| switch(s, *k)) {
                    *on = !*on;
                }
            }
            "lattice" => {
                self.grid = !self.grid;
                host.put_grid_snapping(self.grid);
                return Outcome::Keep;
            }
            "guides" => s.alignment_guides = !s.alignment_guides,
            "grids" => s.guides_from_grids = !s.guides_from_grids,
            "hover" => s.mark_on_hover = !s.mark_on_hover,
            "whole" => s.guides_from_whole_model = !s.guides_from_whole_model,
            "close" => return Outcome::Close,
            _ => return Outcome::Keep,
        }
        host.put_snaps(self.snaps);
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("close", t("Close"), true)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    #[test]
    fn a_switch_pressed_is_in_force_at_once_and_pressed_again_is_back() {
        let mut app = App::sample();
        assert!(app.open_discipline(crate::discipline::Kind::Snaps));
        assert!(app.snapper.snaps.endpoint, "all on until a dialog changes them");
        app.discipline_press("snap", 0);
        assert!(!app.snapper.snaps.endpoint);
        app.discipline_press("snap", 0);
        assert!(app.snapper.snaps.endpoint);
        for (i, kind) in KINDS.iter().enumerate() {
            app.discipline_press("snap", i);
            assert!(!is_on(&app.snapper.snaps, *kind), "{kind:?}");
        }
        app.discipline_press("snap", 99);
    }

    #[test]
    fn the_angle_and_the_tolerance_are_chosen_and_the_guides_show_their_options_only_when_on() {
        let mut app = App::sample();
        app.open_discipline(crate::discipline::Kind::Snaps);
        app.discipline_choose(0, 4);
        assert_eq!(app.snapper.snaps.angle, 45.0);
        app.discipline_choose(0, 0);
        assert_eq!(app.snapper.snaps.angle, 0.0, "Off");
        app.discipline_choose(1, 5);
        assert_eq!(app.snapper.snaps.alignment_tolerance, 32.0);
        app.discipline_choose(0, 99);
        assert_eq!(app.snapper.snaps.angle, 0.0, "a choice that is not there changes nothing");
        let rows = |app: &App| app.dialogs.discipline.as_ref().map(|o| o.dialog.sections().iter().map(|s| s.rows.len()).sum::<usize>());
        let with = rows(&app);
        app.discipline_press("guides", 0);
        assert!(!app.snapper.snaps.alignment_guides);
        assert!(rows(&app) < with, "off, the guides' own options are gone");
        assert!(!app.discipline_press("close", 0), "Close closes it");
    }

    #[test]
    fn grid_snapping_is_switched_in_the_dialog_and_takes_a_free_point_to_the_views_enabled_grid() {
        use bimcraft_core::geom::P2;
        let mut app = App::sample();
        assert!(app.open_discipline(crate::discipline::Kind::Snaps));
        assert!(!app.snapper.grid_snapping, "off until the user switches it on");
        app.discipline_press("lattice", 0);
        assert!(app.snapper.grid_snapping);
        let level = app.level.expect("a level");
        let view = app.camera.view(app.size.0, app.size.1);
        let far = view.px(P2(-30_123.0, -30_456.0));
        let land = |app: &mut App, square: bool| app.snapper.land(&app.session.model, level, &view, far, &[], square).map(|l| l.at);
        let lattice = Some(P2(-30_000.0, -30_000.0));
        assert_ne!(land(&mut app, false), lattice, "the view has no enabled grid: the point is free");

        let made = app.session.execute("graphics", &serde_json::json!({"view": level, "background_grid": {"main": {"enabled": true}}}));
        assert!(made.is_ok(), "{made:?}");
        assert_eq!(land(&mut app, false), lattice, "the nearest crossing of the 1 m grid, hidden or not");
        assert_ne!(land(&mut app, true), lattice, "Shift's line is not the lattice's");
        app.discipline_press("lattice", 0);
        assert!(!app.snapper.grid_snapping);
        assert_ne!(land(&mut app, false), lattice, "switched off, the grid is a picture again");
        assert!(app.dialogs.discipline.as_ref().is_some_and(|o| {
            o.dialog
                .sections()
                .iter()
                .flat_map(|s| &s.rows)
                .flatten()
                .any(|c| matches!(c, Cell::Check { action: "lattice", on: false, .. }))
        }));
    }
}
