//! Area plans in the window: the Area Plan box that makes one (or opens the one there is), the Area Line tool's walls, the
//! Area tool, and the Area Types box. Lines are drawn by the Detail Line tool with [`crate::draw::Drawing::area`] on, so
//! every shape of the Draw panel is an area line's too. What a click makes is `area_line`'s and `area`'s
//! (`bimcraft_core::areas`).

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use bimcraft_core::areas::{self, Look, Side, WallLines};
use bimcraft_core::geom::{P2, Region, contains};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::walls::Face;
use bimcraft_i18n::msg;
use egui::text::{CCursor, CCursorRange};
use egui::{Color32, ComboBox, Context, Id as UiId, Painter, Pos2, Role, Shape, Stroke, TextEdit, Ui, WidgetInfo, vec2};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::ribbon::panel;
use crate::style::{canvas_pal, pal};
use crate::{BimApp, Sheet, Status, Tool, big_button};

/// The faces a line can take from a wall, as the Options Bar names them, from the outside in.
const FACES: [(Face, &str); 5] = [
    (Face::ExteriorFinish, msg!("Outside finish")),
    (Face::ExteriorCore, msg!("Outside of studs")),
    (Face::Centre, msg!("Centre")),
    (Face::InteriorCore, msg!("Inside of studs")),
    (Face::InteriorFinish, msg!("Inside finish")),
];

/// What the area tools have in hand.
#[derive(Default)]
pub(crate) struct AreaTools {
    /// The next area's name, as typed.
    pub(crate) name: String,
    /// The face Pick Walls takes in each set where it was changed; the set's own elsewhere.
    faces: BTreeMap<String, Face>,
    /// How far out from that face, as typed.
    pub(crate) offset: String,
    /// The wall's other side, as Space turns it.
    pub(crate) flip: bool,
    /// Pick Walls takes the whole run of walls joined end to end, as Tab turns it.
    pub(crate) chain: bool,
    /// The Area Plan box, while it's open.
    pub(crate) plan: Option<NewPlan>,
    /// The Area Types box, while it's open.
    pub(crate) types: Option<TypesBox>,
    /// What Delete was asked to take while it asks which areas keep their loops.
    pub(crate) joining: Option<Joining>,
    /// The Name box takes the caret and selects what it holds: set when the Area tool starts and after each area.
    name_focus: bool,
    /// The loops and walls under the pointer, kept for the model, level and set they were worked out of.
    look: std::cell::RefCell<Option<Kept>>,
}

impl AreaTools {
    /// Whether one of the area tools' boxes is up, which has the keys while it is.
    pub(crate) fn asking(&self) -> bool {
        self.plan.is_some() || self.types.is_some() || self.joining.is_some()
    }
}

struct Kept {
    model: Weak<Model>,
    level: Guid,
    set: String,
    look: Rc<Look>,
    walls: Rc<WallLines>,
    /// The run of the wall last asked for.
    run: Option<(Id, Vec<Id>)>,
}

/// The tool to go on with once an area plan is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum After {
    Nothing,
    Lines,
    Area,
}

/// The Area Plan box: the level and the area set to show, and whether to lay the first lines round the building.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NewPlan {
    level: Id,
    set: String,
    outline: bool,
    after: After,
}

/// A delete that would leave areas together in one loop, while it asks which of each two stays.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Joining {
    ids: Vec<Id>,
    /// The areas that would share each loop, and which of them stays.
    loops: Vec<(Vec<Id>, Id)>,
}

/// One type in the Area Types box; `was` is its name in the project, none for a new one.
#[derive(Clone, Debug, PartialEq)]
struct TypeRow {
    was: Option<String>,
    name: String,
    group: String,
    color: [u8; 3],
}

/// The Area Types box: one set's types as they are being changed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TypesBox {
    set: String,
    rows: Vec<TypeRow>,
    deleted: Vec<String>,
}

/// The area types of `set`, by name.
pub(crate) fn types_of(m: &Model, set: &str) -> Vec<String> {
    m.area_types.iter().filter(|(_, t)| t.set == set).map(|(n, _)| n.clone()).collect()
}

/// `region` filled with `color`, its holes left open.
fn fill(p: &Painter, region: &Region, screen: impl Fn(P2) -> Pos2, color: Color32) {
    let rings: Vec<Vec<(f32, f32)>> = std::iter::once(&region.outer)
        .chain(&region.holes)
        .map(|ring| ring.iter().map(|q| screen(*q)).map(|q| (q.x, q.y)).collect())
        .collect();
    let mut mesh = egui::Mesh::default();
    for tri in bimcraft_core::text::triangles(&rings) {
        let first = mesh.vertices.len() as u32;
        for (x, y) in tri {
            mesh.colored_vertex(Pos2::new(x, y), color);
        }
        mesh.add_triangle(first, first + 1, first + 2);
    }
    p.add(Shape::mesh(mesh));
}

/// What the window says after a command whose reply warns that it left area lines off their walls, or that areas lost their
/// number, by name, wherever the walls were moved: the reply's own words are for agents and hold ids.
pub(crate) fn left_behind(m: &Model, reply: &Value) -> Option<String> {
    let name = |id: &Value| match m.elements.get(Id::try_from(id.as_u64()?).ok()?) {
        Some(Element::Area(a)) => Some(a.name.clone()),
        _ => None,
    };
    let lost: Vec<String> = reply["areas_lost"].as_array().into_iter().flatten().filter_map(name).collect();
    if !lost.is_empty() {
        let few = lost.get(..3).map_or_else(|| lost.join(", "), |few| few.join(", "));
        return Some(match lost.len() {
            1 => tf("The area {} no longer has a square footage: nothing closes round it alone. Its area plan shows where.", &[&few]),
            n if n <= 3 => {
                tf("The areas {} no longer have a square footage: nothing closes round each alone. Their area plan shows where.", &[&few])
            }
            n => tf(
                "The areas {} and {} more no longer have a square footage: nothing closes round each alone. Their area plan shows where.",
                &[&few, &(n - 3).to_string()],
            ),
        });
    }
    let said = |w: &Value| w.as_str().is_some_and(|w| w.contains("off the walls they were taken from"));
    reply["warnings"].as_array()?.iter().any(said).then(|| {
        t("Area lines no longer follow the walls that moved, so their areas are out of date: the area plan has Update Area Lines.").into()
    })
}

fn face_name(face: Face) -> &'static str {
    FACES.iter().find(|(f, _)| *f == face).map_or("", |(_, n)| n)
}

impl BimApp {
    /// The area set of the plan on screen, when it is an area plan.
    pub(crate) fn area_set(&self) -> Option<String> {
        let Sheet::Plan(key) = self.sheet else { return None };
        let m = &self.session.model;
        areas::set_shown(m, m.guid(key)).map(String::from)
    }

    /// The name the Area Summary of the set on screen (the project's usual one, off an area plan) goes by, and its set;
    /// none when the project has it already, where View > Schedules lists it among the schedules made.
    pub(crate) fn area_summary_to_make(&self) -> Option<(String, String)> {
        let m = &self.session.model;
        let set = self.area_set().or_else(|| areas::default_set(m).map(String::from))?;
        let word = m.language.word(msg!("Area Summary"));
        let title = if areas::default_set(m) == Some(set.as_str()) { word.to_string() } else { format!("{word} ({set})") };
        (!self.schedules().iter().any(|(_, name)| *name == title)).then_some((title, set))
    }

    /// View > Schedules > Area Summary: the schedule of `set`'s areas with their totals, made and opened.
    pub(crate) fn make_area_summary(&mut self, set: &str) {
        if let Some(made) = self.run("schedule", json!({"template": "area_summary", "set": set}))
            && let Some(id) = made["id"].as_u64()
        {
            self.open_sheet(Sheet::Table(id));
        }
    }

    /// The Room & Area panel's Area Plan.
    pub(crate) fn area_plan_button(&mut self, ui: &mut Ui) {
        let tip = msg!("Area Plan: a plan of a level for measuring its square footage, with its own lines and areas");
        if big_button(ui, Icon::AreaPlan, "Area Plan", self.areas.plan.is_some(), tip).clicked() {
            self.open_area_plan(After::Nothing);
        }
    }

    /// Its Area Line and Area.
    pub(crate) fn area_tool_buttons(&mut self, ui: &mut Ui) {
        let drawing = self.drawing.area && matches!(self.tool, Tool::DetailLine(_) | Tool::AreaWalls);
        let tip = msg!("Area Line: lines that bound areas, drawn with any shape or taken from walls");
        if big_button(ui, Icon::AreaLine, "Area Line", drawing, tip).clicked() {
            self.area_line_tool();
        }
        let tip = msg!("Area: name an area and click inside a loop of area lines");
        if big_button(ui, Icon::Area, "Area", self.tool == Tool::Area, tip).clicked() {
            self.area_tool();
        }
    }

    /// The contextual tab's panel of what area lines take from walls.
    pub(crate) fn area_walls_panel(&mut self, ui: &mut Ui) {
        panel(ui, msg!("From Walls"), |ui| {
            let tip = msg!(
                "Pick Walls: an area line along the side of each wall clicked; Space turns it to the other side, Tab takes the walls joined to it too"
            );
            if big_button(ui, Icon::PickWalls, "Pick Walls", self.tool == Tool::AreaWalls, tip).clicked() {
                self.tool = Tool::AreaWalls;
            }
            let tip = msg!(
                "All Exterior Walls: area lines round the whole building in one click; again after walls move, it brings their lines along, and puts back wall lines that were trimmed or split"
            );
            if big_button(ui, Icon::ExteriorWalls, "All Exterior Walls", false, tip).clicked() {
                self.area_exterior();
            }
        });
    }

    /// The Area Line tool: drawing on the area plan on screen, else the Area Plan box first.
    pub(crate) fn area_line_tool(&mut self) {
        if self.area_set().is_none() {
            self.open_area_plan(After::Lines);
            return;
        }
        self.set_tool(Tool::DetailLine(Vec::new()));
        self.drawing.area = true;
        self.drawing.detail = crate::draw::Shape::Line;
    }

    /// The Area tool, on the area plan on screen, else the Area Plan box first.
    pub(crate) fn area_tool(&mut self) {
        let Some(set) = self.area_set() else {
            self.open_area_plan(After::Area);
            return;
        };
        let of = types_of(&self.session.model, &set);
        if !self.types.get("area").is_some_and(|t| of.contains(t))
            && let Some(first) = self.first_type(&set)
        {
            self.types.insert("area", first);
        }
        self.set_tool(Tool::Area);
        self.areas.name_focus = true;
    }

    /// The type a set's first area is offered: the one its areas have most lately, else Livable's place, the first by name.
    fn first_type(&self, set: &str) -> Option<String> {
        let m = &self.session.model;
        let last = m.rare("area").into_iter().rev().find_map(|id| match m.elements.get(id) {
            Some(Element::Area(a)) if a.set(m) == Some(set) => Some(a.type_name.clone()),
            _ => None,
        });
        let livable = m.language.word("Livable");
        let of = types_of(m, set);
        last.or_else(|| of.iter().find(|n| n.as_str() == livable).cloned()).or_else(|| of.into_iter().next())
    }

    /// The face Pick Walls takes in `set`.
    fn area_face(&self, set: &str) -> Face {
        self.areas.faces.get(set).copied().or_else(|| self.session.model.area_sets.get(set).map(|s| s.face)).unwrap_or_default()
    }

    /// The Offset typed for Pick Walls: none for what isn't a length.
    fn area_offset(&self) -> Option<f64> {
        match self.areas.offset.trim() {
            "" => Some(0.0),
            text => self.session.model.units.parse(text).filter(|o| o.is_finite()),
        }
    }

    fn offset_refused(&mut self) -> Option<f64> {
        let offset = self.area_offset();
        if offset.is_none() {
            let text = tf("Offset isn't a length: {}", &[self.areas.offset.trim()]);
            self.status = Status { text, error: true, folders: Vec::new() };
        }
        offset
    }

    /// Runs `area_line` and says in a line what it did beside drawing.
    fn draw_area_line(&mut self, p: Value) -> Option<Value> {
        let r = self.run("area_line", p)?;
        let n = |k: &str| r[k].as_array().map_or(0, Vec::len);
        let text = if n("already_there") > 0 && n("ids") == 0 && n("refreshed") == 0 {
            t("That wall already has its line there.").to_string()
        } else if n("refreshed") > 0 {
            match n("refreshed") {
                1 => t("1 line brought back to its wall.").to_string(),
                many => tf("{} lines brought back to their walls.", &[&many.to_string()]),
            }
        } else {
            r["warnings"].as_array().and_then(|w| w.first()).and_then(Value::as_str).unwrap_or_default().to_string()
        };
        self.status = Status { text, error: false, folders: Vec::new() };
        Some(r)
    }

    /// The walls a click on `id` takes: itself, or with Tab the run it is in, joined end to end.
    fn walls_taken(&self, id: Id) -> Vec<Id> {
        let (true, Some(key), Some(level), Some(_)) = (self.areas.chain, self.plan_key(), self.plan_level(), self.area_look()) else {
            return vec![id];
        };
        let mut kept = self.areas.look.borrow_mut();
        if let Some((_, run)) = kept.as_ref().and_then(|k| k.run.as_ref()).filter(|(seed, _)| *seed == id) {
            return run.clone();
        }
        let m = &self.session.model;
        let walls = m.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(w) if m.same(w.level, level))).map(|(id, _)| *id).collect();
        let run = crate::chain::plan_candidates(m, key, &[id], &walls, 1).first().map_or_else(|| vec![id], |c| c.members());
        if let Some(k) = kept.as_mut() {
            k.run = Some((id, run.clone()));
        }
        run
    }

    /// Pick Walls' click on wall `id`.
    pub(crate) fn area_wall_click(&mut self, id: Id) {
        let (Some(key), Some(set)) = (self.plan_key(), self.area_set()) else { return };
        let Some(offset) = self.offset_refused() else { return };
        let face = self.area_face(&set).named();
        self.draw_area_line(json!({"level": key, "walls": self.walls_taken(id), "face": face, "offset": offset, "flip": self.areas.flip}));
    }

    /// All Exterior Walls.
    pub(crate) fn area_exterior(&mut self) {
        let (Some(key), Some(set)) = (self.plan_key(), self.area_set()) else { return };
        let Some(offset) = self.offset_refused() else { return };
        let face = self.area_face(&set).named();
        self.draw_area_line(json!({"level": key, "walls": "exterior", "face": face, "offset": offset}));
    }

    /// The Area tool's click at `at`.
    pub(crate) fn place_area(&mut self, at: P2) {
        let Some(key) = self.plan_key() else { return };
        let name = self.areas.name.trim().to_string();
        // Whatever comes of the click, the next thing typed is a name: a refusal asks for one.
        self.areas.name_focus = true;
        if name.is_empty() {
            let text = t("Type the area's name on the Options Bar first, such as MAIN LEVEL.").into();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        }
        let mut p = json!({"level": key, "point": [at.0, at.1], "name": name});
        if let Some(ty) = self.types.get("area") {
            p["type"] = json!(ty);
        }
        let Some(r) = self.run("area", p) else { return };
        let text = if let Some(other) = r["shares_loop_with"].as_u64() {
            let m = &self.session.model;
            let there = match m.elements.get(other) {
                Some(Element::Area(a)) => a.name.clone(),
                _ => String::new(),
            };
            tf("{} is already in this loop, so {} has no square footage: draw a line between them, or delete one.", &[&there, &name])
        } else if r["enclosed"] == false {
            tf("The lines round {} don't close yet, so it has no square footage.", &[&name])
        } else {
            // Its label on the plan says the rest.
            return;
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// What the plan on screen's area lines enclose, worked out once for the model as it is.
    fn area_look(&self) -> Option<Rc<Look>> {
        self.area_kept().map(|(look, _)| look)
    }

    /// That, and the lines its walls would give.
    fn area_kept(&self) -> Option<(Rc<Look>, Rc<WallLines>)> {
        let set = self.area_set()?;
        let m = &self.session.model;
        let level = m.guid(self.plan_level()?);
        let mut kept = self.areas.look.borrow_mut();
        if let Some(k) = kept.as_ref()
            && std::ptr::eq(k.model.as_ptr(), Arc::as_ptr(m))
            && k.level == level
            && k.set == set
        {
            return Some((Rc::clone(&k.look), Rc::clone(&k.walls)));
        }
        let (look, walls) = (Rc::new(Look::new(m, level, &set)), Rc::new(WallLines::new(m, level, &set)));
        *kept = Some(Kept { model: Arc::downgrade(m), level, set, look: Rc::clone(&look), walls: Rc::clone(&walls), run: None });
        Some((look, walls))
    }

    /// What a click would do at `at`, drawn: Pick Walls' strip along `wall`'s side, or the loop the Area tool would name. The
    /// words to put by the pointer.
    pub(crate) fn area_preview(&self, p: &Painter, screen: impl Fn(P2) -> Pos2, at: P2, wall: Option<Id>) -> Option<String> {
        let (look, walls) = self.area_kept()?;
        let m = &self.session.model;
        let set = self.area_set()?;
        if self.tool == Tool::AreaWalls {
            let face = self.area_face(&set);
            let offset = self.area_offset()?;
            let side = Side { flip: self.areas.flip, ..Side::default() };
            let (mut all_there, mut no_studs) = (true, false);
            for id in self.walls_taken(wall?) {
                let Some(strip) = walls.strip(m, id, face, offset, side) else { continue };
                all_there &= strip.there;
                no_studs |= strip.no_studs;
                let points: Vec<Pos2> = strip.curve.points().into_iter().map(&screen).collect();
                p.add(Shape::line(points.clone(), Stroke::new(12.0, canvas_pal().hover.gamma_multiply(0.25))));
                p.add(Shape::line(points, Stroke::new(5.0, canvas_pal().hover)));
            }
            let named = t(face_name(if self.areas.flip { face.flipped() } else { face }));
            return Some(if all_there {
                t("Its line is there already").into()
            } else if no_studs {
                tf("{}: no stud layer, so at the finish", &[named])
            } else {
                named.to_string()
            });
        }
        let Some(here) = look.at(at) else {
            return Some(t("No closed loop of area lines here").into());
        };
        let (region, taken) = (&here.region, here.area);
        let [r, g, b] = self.types.get("area").and_then(|n| m.area_types.get(n)).map_or([200, 200, 200], |t| t.color);
        let accent = Stroke::new(2.0, canvas_pal().accent);
        let outline = |p: &Painter| {
            for ring in std::iter::once(&region.outer).chain(&region.holes) {
                p.add(Shape::closed_line(ring.iter().map(|q| screen(*q)).collect(), accent));
            }
        };
        if let Some(Element::Area(a)) = taken.and_then(|id| m.elements.get(id)) {
            outline(p);
            return Some(tf("{} is here already", &[&a.name]));
        }
        // On a dark drawing the types' light colours are drawn deep: the fill stays as quiet as what the click leaves.
        fill(p, region, &screen, Color32::from_rgba_unmultiplied(r, g, b, if crate::style::canvas_dark() { 45 } else { 150 }));
        outline(p);
        Some(areas::shown(m, region.area()))
    }

    /// What is still wrong on the area plan on screen, marked over it: where the loop round an open area is broken, and, with an
    /// area tool in hand, the loops inside the building with no area in them, but the one `under` the Area tool.
    pub(crate) fn area_marks(&self, p: &Painter, screen: impl Fn(P2) -> Pos2, under: Option<P2>) {
        let Some(look) = self.area_look() else { return };
        let warn = canvas_pal().error;
        if self.tool == Tool::Area || self.drawing.area && matches!(self.tool, Tool::DetailLine(_) | Tool::AreaWalls) {
            // The loop the Area tool is over is left clear: its preview fills it in the type's own colour.
            let under = under.filter(|_| self.tool == Tool::Area);
            let holds = |l: &areas::LoopAt, q: P2| contains(&l.region.outer, q) && !l.region.holes.iter().any(|h| contains(h, q));
            for l in look.empty().iter().filter(|l| !under.is_some_and(|q| holds(l, q))) {
                fill(p, &l.region, &screen, warn.gamma_multiply(0.12));
            }
        }
        // A line its wall has moved from under: dashed over, so it reads as the one to take again.
        let m = &self.session.model;
        for id in look.off_walls() {
            if let Some(Element::AreaLine(l)) = m.elements.get(id) {
                let line: Vec<Pos2> = l.curve.points().iter().map(|q| screen(*q)).collect();
                p.extend(Shape::dashed_line(&line, Stroke::new(3.0, warn), 7.0, 5.0));
            }
        }
        for (a, b) in look.gaps() {
            let (a, b) = (screen(*a), screen(*b));
            p.extend(Shape::dashed_line(&[a, b], Stroke::new(2.0, warn), 5.0, 4.0));
            for end in [a, b] {
                p.circle(end, 4.5, canvas_pal().surface, Stroke::new(2.0, warn));
            }
        }
    }

    /// The area lines of `set` that are off the walls they were taken from, on `level` or on every one, and the areas whose
    /// number is from before those walls moved.
    pub(crate) fn areas_behind(&self, set: &str, level: Option<Guid>) -> (Vec<Id>, Vec<Id>) {
        let m = &self.session.model;
        let lines = areas::off_wall_ids(m, level, set);
        if lines.is_empty() {
            return (lines, Vec::new());
        }
        let behind = match level {
            Some(level) => Look::new(m, level, set).out_of_date(),
            None => areas::out_of_date(m, set),
        };
        (lines, behind)
    }

    /// Each of `lines` brought back to its wall, where the wall is now: on each plan the outline round the building taken
    /// again, then the walls of those lines, which finds the lines of inside walls. One step to undo.
    pub(crate) fn update_area_lines(&mut self, lines: &[Id]) {
        let m = &self.session.model;
        let mut plans: BTreeMap<(Guid, &str), Vec<Id>> = BTreeMap::new();
        for id in lines {
            if let Some(Element::AreaLine(l)) = m.elements.get(*id)
                && let Some(wall) = l.picked.as_ref().and_then(|p| m.elements.id(p.wall))
            {
                plans.entry((l.level, l.set.as_str())).or_default().push(wall);
            }
        }
        let mut taken: Vec<(&str, Value)> = Vec::new();
        for ((level, set), walls) in plans {
            taken.push(("area_line", json!({"level": level, "set": set, "walls": "exterior"})));
            taken.push(("area_line", json!({"level": level, "set": set, "walls": walls})));
        }
        match self.exec_batch("Update Area Lines", &taken) {
            Ok(_) => {
                let text = t("The area lines are on their walls again, and the areas are up to date.").into();
                self.status = Status { text, error: false, folders: Vec::new() };
            }
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// What says that walls moved from under their area lines, with the button that brings the lines along: `lines` are
    /// off their walls and `behind` areas have the number from before.
    pub(crate) fn areas_behind_note(&mut self, ui: &mut Ui, lines: &[Id], behind: &[Id]) {
        let (n, k) = (lines.len().to_string(), behind.len().to_string());
        let off = match lines.len() {
            1 => t("Walls moved: 1 area line is off its wall.").to_string(),
            _ => tf("Walls moved: {} area lines are off their walls.", &[&n]),
        };
        let stale = match behind.len() {
            0 => String::new(),
            1 => t("1 area shows the square footage from before.").to_string(),
            _ => tf("{} areas show the square footage from before.", &[&k]),
        };
        let text = format!("{off} {stale}");
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(text.trim_end()).color(pal().error));
            let tip = t("Takes each of those lines from its wall again, where the wall is now");
            if ui.button(t("Update Area Lines")).on_hover_text(tip).clicked() {
                self.update_area_lines(lines);
            }
        });
    }

    /// That note over schedule `sc` of areas: of the set its filters keep, else of every one.
    pub(crate) fn areas_moved_note(&mut self, ui: &mut Ui, sc: &bimcraft_core::model::Schedule) {
        let m = Arc::clone(&self.session.model);
        let only = sc.filters.iter().find(|f| f.field == "Area Set").and_then(|f| f.value.as_str());
        let (mut lines, mut behind) = (Vec::new(), Vec::new());
        for set in m.area_sets.keys().filter(|s| only.is_none_or(|o| o == s.as_str())) {
            let (l, b) = self.areas_behind(set, None);
            lines.extend(l);
            behind.extend(b);
        }
        if !lines.is_empty() {
            self.areas_behind_note(ui, &lines, &behind);
            ui.add_space(8.0);
        }
    }

    /// That note over the area plan on screen, when it has such lines.
    pub(crate) fn area_plan_note(&mut self, ui: &mut Ui, rect: egui::Rect) {
        let Some(set) = self.area_set() else { return };
        let Some(level) = self.plan_level().map(|l| self.session.model.guid(l)) else { return };
        let (lines, behind) = self.areas_behind(&set, Some(level));
        if lines.is_empty() {
            return;
        }
        egui::Area::new(ui.scope_id().with("areas-behind")).fixed_pos(rect.left_top() + vec2(16.0, 76.0)).order(egui::Order::Middle).show(
            ui.ctx(),
            |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| self.areas_behind_note(ui, &lines, &behind));
            },
        );
    }

    /// The label of the area selected alone moved by `by`, the area staying in its loop; whether that was the selection.
    pub(crate) fn move_area_label(&mut self, by: P2) -> bool {
        let &[id] = self.selection.as_slice() else { return false };
        let Some(Element::Area(a)) = self.session.model.elements.get(id) else { return false };
        let to = a.label.unwrap_or(a.point) + by;
        self.run("modify", json!({"id": id, "label": [to.0, to.1]}));
        true
    }

    /// Asks which area stays where deleting `ids` would put two in one loop; whether there is such a question.
    pub(crate) fn ask_which_area(&mut self, ids: &[Id]) -> bool {
        let m = &self.session.model;
        if !ids.iter().any(|id| matches!(m.elements.get(*id), Some(Element::AreaLine(_)))) {
            return false;
        }
        let mut loops: Vec<(Vec<Id>, Id)> = Vec::new();
        for (lost, kept) in areas::gone_together(m, ids) {
            match loops.iter_mut().find(|(_, k)| *k == kept) {
                Some((of, _)) => of.push(lost),
                None => loops.push((vec![kept, lost], kept)),
            }
        }
        if loops.is_empty() {
            return false;
        }
        self.areas.joining = Some(Joining { ids: ids.to_vec(), loops });
        true
    }

    /// That question, while it's open: the areas not kept go with the lines, as one step to undo.
    pub(crate) fn areas_joined_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.areas.joining.take() else { return };
        let m = Arc::clone(&self.session.model);
        let name = |id: Id| match m.elements.get(id) {
            Some(Element::Area(a)) => a.name.clone(),
            _ => String::new(),
        };
        let (mut ok, mut cancel) = (false, false);
        let r =
            Modal::new(UiId::unique("areas-joined"), t("Areas Become One")).icon(crate::icons::Icon::Area).width(420.0).show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(t("Without this line these areas are one. Which one stays?"));
                    for (of, stays) in &mut d.loops {
                        ui.add_space(6.0);
                        for id in of.iter() {
                            ui.radio_value(stays, *id, name(*id));
                        }
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.horizontal(|ui| {
                        ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                        cancel = ui.button(t("Cancel")).clicked();
                    });
                });
            });
        if cancel || r.should_close() {
            return;
        }
        if !ok && !ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.areas.joining = Some(d);
            return;
        }
        let mut ids = d.ids;
        ids.extend(d.loops.into_iter().flat_map(|(of, stays)| of.into_iter().filter(move |id| *id != stays)));
        ids.sort_unstable();
        ids.dedup();
        self.run("delete", json!({"ids": ids}));
    }

    /// Pick Walls' Options Bar: the side the lines are on, and how far off it.
    pub(crate) fn area_walls_options(&mut self, ui: &mut Ui) {
        let Some(set) = self.area_set() else { return };
        let now = self.area_face(&set);
        ui.label(t("Line on:"));
        let c = ComboBox::from_id_salt("area-face").selected_text(t(face_name(now))).width(140.0).show_ui(ui, |ui| {
            for (f, n) in FACES {
                if ui.selectable_label(f == now, t(n)).clicked() {
                    self.areas.faces.insert(set.clone(), f);
                }
            }
        });
        c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Line on")));
        let bad = self.area_offset().is_none();
        let l = ui.label(t("Offset:"));
        let hint = self.session.model.units.name();
        let mut field = TextEdit::singleline(&mut self.areas.offset).desired_width(70.0).hint_text(hint);
        if bad {
            field = field.text_color(pal().error);
        }
        ui.add(field).labelled_by(l.id);
    }

    /// The Area tool's Options Bar: the name, typed or one used before, and the type.
    pub(crate) fn area_options(&mut self, ui: &mut Ui) {
        let Some(set) = self.area_set() else { return };
        let model = Arc::clone(&self.session.model);
        let used = areas::names(&model, &set);
        let l = ui.label(t("Name:"));
        let id = UiId::unique("area-name");
        let r = ui.add(TextEdit::singleline(&mut self.areas.name).id(id).desired_width(170.0).hint_text(t("such as MAIN LEVEL")));
        let r = r.labelled_by(l.id);
        // The name is typed first, and the next one straight after an area is placed: over the last, which is selected.
        if std::mem::take(&mut self.areas.name_focus) {
            r.request_focus();
            if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                let end = CCursor::new(self.areas.name.chars().count());
                state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
                state.store(ui.ctx(), id);
            }
        }
        let mut named = r.changed();
        if !used.is_empty() {
            let c = ComboBox::from_id_salt("area-names").selected_text(t("Used names")).width(120.0).show_ui(ui, |ui| {
                for (n, ty) in &used {
                    if ui.selectable_label(*n == self.areas.name, format!("{n}  ({ty})")).clicked() {
                        self.areas.name.clone_from(n);
                        named = true;
                    }
                }
            });
            c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Used names")));
        }
        // A name used before brings its type with it.
        if named && let Some((_, ty)) = used.iter().find(|(n, _)| n.to_lowercase() == self.areas.name.trim().to_lowercase()) {
            self.types.insert("area", ty.clone());
        }
        ui.label(t("Type:"));
        let now = self.types.get("area").cloned().unwrap_or_default();
        let c = ComboBox::from_id_salt("area-type").selected_text(&now).width(120.0).show_ui(ui, |ui| {
            for n in types_of(&model, &set) {
                if ui.selectable_label(n == now, &n).clicked() {
                    self.types.insert("area", n);
                }
            }
        });
        c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Type")));
        if ui.button(t("Area Types…")).clicked() {
            self.open_area_types(&set);
        }
    }

    /// The Area Plan box, on the level of the plan on screen, and `after` it the tool that needed it.
    pub(crate) fn open_area_plan(&mut self, after: After) {
        let m = &self.session.model;
        let lowest = m.levels().first().map(|(id, _)| *id);
        let (Some(level), Some(set)) = (self.plan_level().or(lowest), self.area_set().or_else(|| areas::default_set(m).map(String::from)))
        else {
            let text = t("The project needs a level and an area set before it can have an area plan.").into();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        };
        self.areas.plan = Some(NewPlan { level, set, outline: true, after });
    }

    /// The Area Plan box, while it's open.
    pub(crate) fn area_plan_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.areas.plan.take() else { return };
        let m = Arc::clone(&self.session.model);
        let levels: Vec<(Id, String)> = m.levels().iter().map(|(id, l)| (*id, l.name.clone())).collect();
        let (mut ok, mut cancel) = (false, false);
        let mut there = None;
        let mut bare = true;
        let r = Modal::new(UiId::unique("area-plan"), t("Area Plan")).icon(crate::icons::Icon::AreaPlan).width(380.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                if d.after != After::Nothing {
                    ui.label(t("Areas and their lines are drawn on an area plan. Which one?"));
                    ui.add_space(6.0);
                }
                egui::Grid::new("area-plan-grid").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
                    ui.label(t("Level"));
                    let now = levels.iter().find(|(id, _)| *id == d.level).map_or("", |(_, n)| n.as_str());
                    let c = ComboBox::from_id_salt("area-plan-level").selected_text(now).width(220.0).show_ui(ui, |ui| {
                        for (id, n) in &levels {
                            ui.selectable_value(&mut d.level, *id, n);
                        }
                    });
                    c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Level")));
                    ui.end_row();
                    ui.label(t("Area Set"));
                    let c = ComboBox::from_id_salt("area-plan-set").selected_text(&d.set).width(220.0).show_ui(ui, |ui| {
                        for n in m.area_sets.keys() {
                            ui.selectable_value(&mut d.set, n.clone(), n);
                        }
                    });
                    c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Area Set")));
                    ui.end_row();
                });
                there = areas::plans(&m, m.guid(d.level), &d.set).first().copied();
                bare = areas::lines(&m, m.guid(d.level), &d.set).next().is_none();
                ui.add_space(6.0);
                if there.is_some() {
                    ui.label(t("This level has one already: OK opens it."));
                } else if bare {
                    ui.checkbox(&mut d.outline, t("Draw lines round the exterior walls"));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.horizontal(|ui| {
                    ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                    cancel = ui.button(t("Cancel")).clicked();
                });
            });
        });
        if cancel || r.should_close() {
            return;
        }
        if !ok && !ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.areas.plan = Some(d);
            return;
        }
        let view = match there {
            Some(id) => Some(id),
            None => self.make_area_plan(&d, bare),
        };
        let Some(view) = view else {
            self.areas.plan = Some(d);
            return;
        };
        let said = std::mem::take(&mut self.status);
        self.open_sheet(Sheet::Plan(view));
        match d.after {
            After::Nothing => {}
            After::Lines => self.area_line_tool(),
            After::Area => self.area_tool(),
        }
        self.status = said;
    }

    /// The plan `d` asks for, with the lines round the building when it has none and they are wanted: one step to undo. A
    /// building the lines can't go round still gets its plan, and the status bar says why it has no lines.
    fn make_area_plan(&mut self, d: &NewPlan, bare: bool) -> Option<Id> {
        let plan = json!({"level": d.level, "set": d.set});
        if d.outline && bare {
            let lines = json!({"level": d.level, "set": d.set, "walls": "exterior"});
            if let Ok(made) = self.exec_batch("Area Plan", &[("area_plan", plan.clone()), ("area_line", lines)]) {
                self.status = Status::default();
                return made.first().and_then(|v| v["id"].as_u64());
            }
        }
        let id = self.run("area_plan", plan)?["id"].as_u64();
        if d.outline && bare {
            let text = t("The walls of this level don't close round the building, so no lines were drawn: pick walls or draw them.").into();
            self.status = Status { text, error: false, folders: Vec::new() };
        }
        id
    }

    /// The Area Types box for the types of `set`.
    pub(crate) fn open_area_types(&mut self, set: &str) {
        let rows = self
            .session
            .model
            .area_types
            .iter()
            .filter(|(_, t)| t.set == set)
            .map(|(n, t)| TypeRow { was: Some(n.clone()), name: n.clone(), group: t.group.clone(), color: t.color })
            .collect();
        self.areas.types = Some(TypesBox { set: set.to_string(), rows, deleted: Vec::new() });
    }

    /// The Area Types box, while it's open.
    pub(crate) fn area_types_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.areas.types.take() else { return };
        let m = Arc::clone(&self.session.model);
        let used: Vec<String> = used_types(&m);
        let (mut ok, mut cancel, mut gone) = (false, false, None);
        let title = tf("Area Types: {}", &[&d.set]);
        let r = Modal::new(UiId::unique("area-types"), title).icon(crate::icons::Icon::Area).width(480.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                egui::Grid::new("area-types-grid").num_columns(4).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    ui.label(t("Color"));
                    ui.label(t("Name"));
                    ui.label(t("Total Group")).on_hover_text(t("Areas of the same group are added together in the Area Summary"));
                    ui.end_row();
                    for (i, row) in d.rows.iter_mut().enumerate() {
                        crate::colour::srgb(ui, &mut row.color);
                        let name = ui.add_sized(vec2(150.0, 22.0), TextEdit::singleline(&mut row.name));
                        name.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, tf("Name {}", &[&(i + 1).to_string()])));
                        let group = ui.add_sized(vec2(150.0, 22.0), TextEdit::singleline(&mut row.group).hint_text(row.name.as_str()));
                        group.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, tf("Total Group {}", &[&(i + 1).to_string()])));
                        let free = !row.was.as_ref().is_some_and(|n| used.contains(n));
                        let r = ui.add_enabled(free, egui::Button::new(t("Delete")));
                        let r = r.on_disabled_hover_text(t("Areas are of this type: give them another first"));
                        if r.clicked() {
                            gone = Some(i);
                        }
                        ui.end_row();
                    }
                });
                if ui.button(t("New Type")).clicked() {
                    d.rows.push(TypeRow { was: None, name: String::new(), group: String::new(), color: [214, 224, 236] });
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.horizontal(|ui| {
                    ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                    cancel = ui.button(t("Cancel")).clicked();
                });
            });
        });
        if cancel || r.should_close() {
            return;
        }
        if let Some(i) = gone {
            d.deleted.extend(d.rows.remove(i).was);
        }
        if ok && self.apply_area_types(&d) {
            return;
        }
        self.areas.types = Some(d);
    }

    /// What changed in the Area Types box, put on the project as one step; false, and why on the status bar, when it can't be.
    fn apply_area_types(&mut self, d: &TypesBox) -> bool {
        let m = &self.session.model;
        let mut commands: Vec<(&str, Value)> = d.deleted.iter().map(|n| ("area_type", json!({"name": n, "delete": true}))).collect();
        for r in &d.rows {
            let name = r.name.trim();
            if name.is_empty() {
                // A new row left blank is no type.
                if r.was.is_none() {
                    continue;
                }
                self.status = Status { text: t("Every area type needs a name.").into(), error: true, folders: Vec::new() };
                return false;
            }
            let taken = d.rows.iter().filter(|o| o.name.trim().to_lowercase() == name.to_lowercase()).count() > 1;
            if taken {
                self.status = Status { text: tf("Two area types are called {}.", &[name]), error: true, folders: Vec::new() };
                return false;
            }
            let group = if r.group.trim().is_empty() { name } else { r.group.trim() };
            let same = |n: &String| m.area_types.get(n).is_some_and(|t| t.color == r.color && t.group == group) && n == name;
            if r.was.as_ref().is_some_and(same) {
                continue;
            }
            let [red, green, blue] = r.color;
            let mut p = json!({"name": r.was.as_deref().unwrap_or(name), "set": d.set, "group": group, "color": [red, green, blue]});
            if r.was.as_deref().is_some_and(|n| n != name) {
                p["rename"] = json!(name);
            }
            commands.push(("area_type", p));
        }
        if commands.is_empty() {
            return true;
        }
        if let Err(e) = self.exec_batch("Area Types", &commands) {
            self.status = Status { text: e, error: true, folders: Vec::new() };
            return false;
        }
        self.status = Status::default();
        // The type in hand goes by its new name, or the set's first when it was deleted.
        if let Some(now) = self.types.get("area").cloned()
            && !self.session.model.area_types.contains_key(&now)
        {
            let renamed = d.rows.iter().find(|r| r.was.as_deref() == Some(now.as_str())).map(|r| r.name.trim().to_string());
            match renamed.or_else(|| self.first_type(&d.set)) {
                Some(n) => self.types.insert("area", n),
                None => self.types.remove("area"),
            };
        }
        true
    }
}

/// The area types some area is of.
fn used_types(m: &Model) -> Vec<String> {
    let of = |id: Id| match m.elements.get(id) {
        Some(Element::Area(a)) => Some(a.type_name.clone()),
        _ => None,
    };
    let mut out: Vec<String> = m.rare("area").into_iter().filter_map(of).collect();
    out.sort();
    out.dedup();
    out
}
