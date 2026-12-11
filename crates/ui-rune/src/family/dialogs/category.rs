//! Revit's Family Category and Parameters (egui's `document.rs` `category_body` and `options.rs`): the family's name; Family Category, the
//! categories in a list under a filter, the family's picked; Family Parameters, a table of its options (Work Plane-Based, Always Vertical,
//! Cut with Voids When Loaded, Shared, Room Calculation Point, Enable Cutting in Views, OmniClass Number and Title, Default Elevation) and,
//! for a door or a window, Operation. Apply and OK send what changed as one `family` command (`rename`, `category`, `operation`,
//! `options`): what the command refuses (an OmniClass number that isn't digits and dots, Work Plane-Based on a door) is said in the dialog,
//! which stays open. Nothing reaches the draft before that, so Cancel only closes it.

use bimcraft_core::family::{Category, Expr, Family};
use bimcraft_core::model::{MAX_COORD, Operation};
use bimcraft_core::units::Units;
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::{MAX_REFUSAL, draft_named};
use crate::discipline::{Cell, Choice, Discipline, Foot, Host, Outcome, Section};
use crate::family::FamilyDoc;
use crate::family::category::{CATEGORIES, label};
use crate::forms::cut;
use crate::lang::{t, tf};

/// Where Room Calculation Point starts when it is turned on: the insertion point, raised 300 mm so it is seen apart from it in the
/// family's views.
const ROOM_POINT_START: [f64; 3] = [0.0, 0.0, 300.0];

const NAME: usize = 0;
const FILTER: usize = 1;
const NUMBER: usize = 2;
const TITLE: usize = 3;
const ELEVATION: usize = 4;
/// The room calculation point's X, Y and Z.
const ROOM: usize = 5;

const CATEGORY_PICK: usize = 0;
const OPERATION_PICK: usize = 1;

/// The width of the table's names, points.
const LABEL_W: f32 = 230.0;
const VALUE_W: f32 = 300.0;

/// The options, as the family holds them and as the dialog's rows show them (the boxes' text is read when they are applied).
#[derive(Clone, Debug, PartialEq)]
struct Opts {
    work_plane_based: bool,
    always_vertical: bool,
    cut_with_voids: bool,
    shared: bool,
    room: Option<[Expr; 3]>,
    /// None: as the category says.
    cut_in_views: Option<bool>,
    number: String,
    title: String,
    elevation: f64,
}

impl Opts {
    fn of(f: &Family) -> Opts {
        let (number, title) = f.omniclass.as_ref().map(|o| (o.number.clone(), o.title.clone())).unwrap_or_default();
        Opts {
            work_plane_based: f.work_plane_based,
            always_vertical: f.always_vertical,
            cut_with_voids: f.cut_with_voids_when_loaded,
            shared: f.shared,
            room: f.room_calculation_point.clone(),
            cut_in_views: f.cut_in_views,
            number,
            title,
            elevation: f.default_elevation,
        }
    }

    /// The `family` command's `options`: every one, for an OmniClass number and title both blank are none.
    fn json(&self) -> Value {
        let classified = !self.number.is_empty() || !self.title.is_empty();
        json!({
            "work_plane_based": self.work_plane_based,
            "always_vertical": self.always_vertical,
            "cut_with_voids_when_loaded": self.cut_with_voids,
            "shared": self.shared,
            "room_calculation_point": self.room,
            "cut_in_views": self.cut_in_views,
            "omniclass": classified.then(|| json!({"number": self.number, "title": self.title})),
            "default_elevation": self.elevation,
        })
    }
}

pub struct Options {
    name: String,
    units: Units,
    category: Category,
    operation: Option<Operation>,
    opts: Opts,
    /// What the family had when the dialog last read it: what is sent is what differs.
    base: (Category, Option<Operation>, Opts),
    edits: Vec<TextEdit>,
    /// What the boxes showed when they were made: a length is read only from a box that was typed in.
    shown: Vec<String>,
    error: Option<String>,
}

impl Options {
    /// Family Category and Parameters opened on the document, lengths shown in the project's `units`.
    pub fn open(doc: &FamilyDoc, units: Units) -> Result<Options, String> {
        let family = doc.family().ok_or_else(|| t("The document has no family.").to_string())?;
        let mut s = Options {
            name: String::new(),
            units,
            category: family.category,
            operation: family.operation,
            opts: Opts::of(family),
            base: (family.category, family.operation, Opts::of(family)),
            edits: Vec::new(),
            shown: Vec::new(),
            error: None,
        };
        s.read_family(&doc.name(), family);
        Ok(s)
    }

    /// The dialog's state and boxes made again from the family as it is.
    fn read_family(&mut self, name: &str, family: &Family) {
        self.name = name.to_string();
        self.category = family.category;
        self.operation = family.operation;
        self.opts = Opts::of(family);
        self.base = (self.category, self.operation, self.opts.clone());
        let filter = self.text(FILTER).to_string();
        let length = |mm: f64| self.units.length(mm);
        let room = |i: usize| match &self.opts.room {
            Some(point) => match point.get(i) {
                Some(Expr::Number(x)) => length(*x),
                Some(Expr::Formula(f)) => f.clone(),
                None => String::new(),
            },
            None => String::new(),
        };
        let texts = [
            name.to_string(),
            filter,
            self.opts.number.clone(),
            self.opts.title.clone(),
            length(self.opts.elevation),
            room(0),
            room(1),
            room(2),
        ];
        self.shown = texts.to_vec();
        self.edits = texts.into_iter().map(TextEdit::new).collect();
    }

    fn text(&self, i: usize) -> &str {
        self.edits.get(i).map_or("", |e| e.text.as_str())
    }

    /// The categories the filter keeps.
    fn listed(&self) -> Vec<Category> {
        let filter = self.text(FILTER).trim().to_lowercase();
        CATEGORIES.iter().copied().filter(|c| filter.is_empty() || t(label(*c)).to_lowercase().contains(&filter)).collect()
    }

    /// The operations the category offers: a window offers no gate's.
    fn operations(&self) -> Vec<Operation> {
        Operation::ALL.into_iter().filter(|op| self.category != Category::Window || !op.industrial()).collect()
    }

    /// The options as the rows and boxes say them now, or why a box doesn't read.
    fn read(&self) -> Result<Opts, String> {
        let mut o = self.opts.clone();
        o.number = self.text(NUMBER).trim().to_string();
        o.title = self.text(TITLE).trim().to_string();
        // A length is read from a box that was typed in: what was shown, rounded, is not read back over what the family has.
        let length = |i: usize, now: f64, who: &str| -> Result<f64, String> {
            let text = self.text(i);
            if text == self.shown.get(i).map_or("", String::as_str) {
                return Ok(now);
            }
            self.units
                .parse(text)
                .filter(|x| x.is_finite() && x.abs() <= MAX_COORD)
                .ok_or_else(|| tf("{}: `{}` isn't a length", &[who, text.trim()]))
        };
        o.elevation = length(ELEVATION, o.elevation, t("Default Elevation"))?;
        if let Some(point) = o.room.as_mut() {
            for (i, e) in point.iter_mut().enumerate() {
                if let Expr::Number(x) = e {
                    *x = length(ROOM + i, *x, t("Room Calculation Point"))?;
                }
            }
        }
        Ok(o)
    }

    /// What differs from the family, as one `family` patch; none when nothing does.
    fn patch(&self, o: &Opts) -> Option<Value> {
        let mut patch = Map::new();
        let name = self.text(NAME).trim();
        if !name.is_empty() && name != self.name {
            patch.insert("rename".into(), json!(name));
        }
        if self.category != self.base.0 {
            patch.insert("category".into(), json!(self.category));
        }
        if self.operation != self.base.1 {
            patch.insert("operation".into(), json!(self.operation.map_or("", |op| op.name())));
        }
        if *o != self.base.2 {
            patch.insert("options".into(), o.json());
        }
        (!patch.is_empty()).then_some(Value::Object(patch))
    }

    /// Apply: what changed goes to the draft as one command. False when it was refused (said in the dialog; the draft is as it was).
    fn apply(&mut self, host: &mut dyn Host) -> bool {
        let sent = self.read().map(|o| (self.patch(&o), o));
        let (patch, o) = match sent {
            Ok(sent) => sent,
            Err(why) => {
                self.error = Some(why);
                return false;
            }
        };
        if let Some(patch) = patch {
            if let Err(why) = host.execute("family", &patch) {
                self.error = Some(cut(&why, MAX_REFUSAL));
                return false;
            }
            if let Some((name, family)) = draft_named(&*host) {
                self.read_family(&name, &family);
            }
        } else {
            self.opts = o;
        }
        self.error = None;
        true
    }

    fn check(&self, action: &'static str, label: &str, on: bool, enabled: bool) -> Vec<Cell> {
        vec![Cell::Check { action, arg: 0, label: t(label).to_string(), on, enabled }]
    }

    fn field(&self, label: &str, edit: usize, hint: &str) -> Vec<Cell> {
        vec![Cell::text(t(label), LABEL_W), Cell::field(edit, t(label), hint, VALUE_W)]
    }
}

impl Discipline for Options {
    fn title(&self) -> String {
        t("Family Category and Parameters").to_string()
    }

    fn width(&self) -> f32 {
        620.0
    }

    fn sections(&self) -> Vec<Section> {
        let hosted = self.category.hosted();
        let o = &self.opts;
        let name = Section::new("", vec![vec![Cell::text(t("Family name"), LABEL_W), Cell::field(NAME, t("Family name"), "", VALUE_W)]]);
        let mut category = vec![
            vec![Cell::text(t("Filter"), LABEL_W), Cell::field(FILTER, t("Filter"), t("Search…"), VALUE_W)],
            vec![Cell::text(t("Family Category"), LABEL_W), Cell::Pick { pick: CATEGORY_PICK, width: VALUE_W }],
        ];
        if self.listed().is_empty() {
            category.push(vec![Cell::text(t("Nothing matches the search."), LABEL_W + VALUE_W)]);
        }
        let own = o.cut_in_views.is_some();
        let by = self.category.cut();
        // A door's or a window's family can't be work plane-based, though one a file made so can still be turned off.
        let mut rows = vec![
            self.check("work_plane_based", "Work Plane-Based", o.work_plane_based, !hosted || o.work_plane_based),
            self.check("always_vertical", "Always Vertical", o.always_vertical, true),
            self.check("cut_with_voids", "Cut with Voids When Loaded", o.cut_with_voids, true),
            self.check("shared", "Shared", o.shared, true),
            self.check("room", "Room Calculation Point", o.room.is_some(), true),
        ];
        if let Some(point) = &o.room {
            for (i, (axis, e)) in ["X", "Y", "Z"].into_iter().zip(point).enumerate() {
                let who = format!("{} {axis}", t("Room Calculation Point"));
                rows.push(match e {
                    Expr::Number(_) => vec![Cell::text(format!("    {axis}"), LABEL_W), Cell::field(ROOM + i, who, "", VALUE_W)],
                    // A formula a file or the `family` command gave it: shown, not typed over.
                    Expr::Formula(f) => vec![Cell::text(format!("    {axis}"), LABEL_W), Cell::text(f.clone(), VALUE_W)],
                });
            }
        }
        // Enable Cutting in Views, and By Category, ticked while the category's rule decides (the tick then shows that rule).
        rows.push(vec![
            Cell::Check {
                action: "cut_in_views",
                arg: 0,
                label: t("Enable Cutting in Views").to_string(),
                on: o.cut_in_views.unwrap_or(by),
                enabled: own,
            },
            Cell::Check { action: "by_category", arg: 0, label: t("By Category").to_string(), on: !own, enabled: true },
        ]);
        rows.push(self.field("OmniClass Number", NUMBER, "23.30.20.17"));
        rows.push(self.field("OmniClass Title", TITLE, ""));
        rows.push(self.field("Default Elevation", ELEVATION, ""));
        if hosted {
            rows.push(vec![Cell::text(t("Operation"), LABEL_W), Cell::Pick { pick: OPERATION_PICK, width: VALUE_W }]);
        }
        vec![name, Section::new(t("Family Category"), category), Section::new(t("Family Parameters"), rows)]
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.edits.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.edits.get_mut(i)
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        match pick {
            CATEGORY_PICK => {
                let listed = self.listed();
                Some(Choice {
                    name: t("Family Category").to_string(),
                    options: listed.iter().map(|c| t(label(*c)).to_string()).collect(),
                    current: listed.iter().position(|c| *c == self.category),
                })
            }
            OPERATION_PICK => {
                let ops = self.operations();
                let mut options = vec![t("(none)").to_string()];
                options.extend(ops.iter().map(|op| t(op.label()).to_string()));
                let current = Some(self.operation.and_then(|now| ops.iter().position(|op| *op == now).map(|i| i + 1)).unwrap_or(0));
                Some(Choice { name: t("Operation").to_string(), options, current })
            }
            _ => None,
        }
    }

    fn choose(&mut self, pick: usize, option: usize, _host: &mut dyn Host) {
        match pick {
            CATEGORY_PICK => {
                if let Some(c) = self.listed().get(option) {
                    self.category = *c;
                    // A gate's operation is no window's.
                    if !self.operation.is_some_and(|op| self.operations().contains(&op)) {
                        self.operation = None;
                    }
                    if !c.hosted() {
                        self.operation = None;
                    }
                }
            }
            OPERATION_PICK => self.operation = option.checked_sub(1).and_then(|i| self.operations().get(i).copied()),
            _ => {}
        }
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        self.error = None;
        let hosted = self.category.hosted();
        let o = &mut self.opts;
        match action {
            "work_plane_based" => {
                if !hosted || o.work_plane_based {
                    o.work_plane_based = !o.work_plane_based;
                }
            }
            "always_vertical" => o.always_vertical = !o.always_vertical,
            "cut_with_voids" => o.cut_with_voids = !o.cut_with_voids,
            "shared" => o.shared = !o.shared,
            "room" => {
                o.room = match o.room {
                    Some(_) => None,
                    None => Some(ROOM_POINT_START.map(Expr::Number)),
                };
                let texts: Vec<String> = ROOM_POINT_START.iter().map(|x| self.units.length(*x)).collect();
                for (i, text) in texts.into_iter().enumerate() {
                    if let Some(e) = self.edits.get_mut(ROOM + i) {
                        e.replace_text(text.clone());
                    }
                    if let Some(shown) = self.shown.get_mut(ROOM + i) {
                        *shown = text;
                    }
                }
            }
            "cut_in_views" => o.cut_in_views = Some(!o.cut_in_views.unwrap_or(self.category.cut())),
            "by_category" => o.cut_in_views = if o.cut_in_views.is_some() { None } else { Some(self.category.cut()) },
            "apply" => {
                self.apply(host);
            }
            "ok" => {
                if self.apply(host) {
                    return Outcome::Close;
                }
            }
            "cancel" | "escape" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("cancel", t("Cancel"), false), Foot::new("apply", t("Apply"), false), Foot::new("ok", t("OK"), true)]
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
