//! View Range, as Revit's dialog and egui's `viewrange.rs` have it, for one plan: the four planes (Top, Cut Plane, Bottom, View Depth), each a level it is
//! measured from and an offset over it. The cut plane is always over the plan's own level; the others are measured from any level by name, or are Unlimited.
//! OK and Apply run `modify` on the plan with its `view_range`; the core keeps the planes in order and says which is out of place against which, and its
//! words are shown in the dialog. A view template that controls the range shows it and does not change it. Several plans at once (measured from the level of
//! each) and the picture egui shows are not here. Opened by the palette's View Range row (`App::open_view_range`), not from Find.

use bimcraft_core::graphics::Group as Controls;
use bimcraft_core::ids::{Guid, Id};
use bimcraft_core::model::{Element, Model};
use bimcraft_core::units::Units;
use bimcraft_core::view_range::{Base, Plane, ViewRange};
use rune::TextEdit;
use serde_json::{Value, json};

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section, edits, typed};
use crate::lang::{t, tf};

/// What plane `p` is called.
fn label(p: Plane) -> &'static str {
    match p {
        Plane::Top => "Top",
        Plane::Cut => "Cut Plane",
        Plane::Bottom => "Bottom",
        Plane::Depth => "View Depth",
    }
}

/// `r` as `modify` takes it: every field, so what it merges into takes each base as it is.
fn range_json(r: &ViewRange) -> Value {
    let mut v = serde_json::to_value(r).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        for key in ["top_from", "bottom_from", "depth_from"] {
            o.entry(key).or_insert(json!("associated"));
        }
        o.entry("top").or_insert(Value::Null);
    }
    v
}

/// The most levels a list offers.
const MOST_LEVELS: usize = 500;

/// What plane `p` of a plan of `level` may be measured from, in the order the list shows them: the cut plane its own level alone, the others every level
/// low to high and then Unlimited.
fn bases(m: &Model, p: Plane, level: Guid) -> Vec<Base> {
    match p {
        Plane::Cut => vec![Base::Level(level)],
        _ => m
            .levels()
            .into_iter()
            .take(MOST_LEVELS)
            .map(|(id, _)| Base::Level(m.guid(id)))
            .chain(std::iter::once(Base::Unlimited))
            .collect(),
    }
}

/// `b` in a plan of `level` as a level by name: its own, the one above or below it (none there, Unlimited).
fn specific(m: &Model, level: Guid, b: Base) -> Base {
    let named = |g: Option<Guid>| g.map_or(Base::Unlimited, Base::Level);
    match b {
        Base::Associated => Base::Level(level),
        Base::Above => named(m.level_above(level)),
        Base::Below => named(m.level_below(level)),
        other => other,
    }
}

/// What the list calls `b`.
fn base_name(m: &Model, b: Base) -> String {
    match b {
        Base::Associated => t("Associated Level").to_string(),
        Base::Above => t("Level Above").to_string(),
        Base::Below => t("Level Below").to_string(),
        Base::Unlimited => t("Unlimited").to_string(),
        Base::Level(g) => m.level(g).map_or_else(|| t("<None>").to_string(), |l| l.name.clone()),
    }
}

/// The dialog on one plan.
pub struct ViewRangeDialog {
    view: Id,
    level: Guid,
    name: String,
    units: Units,
    /// For each plane, what it may be measured from, by name too, and the one it is.
    bases: Vec<Vec<Base>>,
    names: Vec<Vec<String>>,
    at: Vec<usize>,
    /// What each plane was measured from as the plan has it (an implicit top is the level above, followed as levels change), and the place of it
    /// in its list: a plane left as it was is written back as it was.
    held: Vec<(Base, usize)>,
    offsets: Vec<TextEdit>,
    /// The template that controls the plan's range, if one does.
    template: Option<String>,
    error: Option<String>,
}

impl ViewRangeDialog {
    /// Opens on the plan among `ids` (a level's own plan or a plan view; a dependent view's parent). Why not, in words.
    pub fn open(m: &Model, ids: &[Id]) -> Result<ViewRangeDialog, String> {
        let mut plans: Vec<Id> = ids.iter().filter_map(|v| m.elements.id(m.plan_source(*v))).collect();
        plans.dedup();
        plans.retain(|v| matches!(m.elements.get(*v), Some(Element::Level(_) | Element::PlanView(_))));
        let [view] = plans.as_slice() else {
            return Err(t("Select one plan to edit its view range").to_string());
        };
        let view = *view;
        let Some(level) = m.plan_level(view).map(|l| m.guid(l)) else { return Err(t("That plan has no level").to_string()) };
        let template = match m.elements.get(view) {
            Some(Element::Level(l)) => l.graphics.template.clone(),
            Some(Element::PlanView(p)) => p.graphics.template.clone(),
            _ => None,
        }
        .filter(|n| m.view_templates.get(n).is_some_and(|x| x.controls.contains(&Controls::Range)));
        let range = m.view_range_of(view);
        let mut d = ViewRangeDialog {
            view,
            level,
            name: m.view_name(view).unwrap_or_default().to_string(),
            units: m.units,
            bases: Vec::new(),
            names: Vec::new(),
            at: Vec::new(),
            held: Vec::new(),
            offsets: Vec::new(),
            template,
            error: None,
        };
        let mut texts = Vec::new();
        for p in Plane::ALL {
            let (base, offset) = range.plane(p);
            let list = bases(m, p, level);
            let now = specific(m, level, base);
            let place = list.iter().position(|b| *b == now).unwrap_or(0);
            d.at.push(place);
            d.held.push((base, place));
            d.names.push(list.iter().map(|b| base_name(m, *b)).collect());
            d.bases.push(list);
            texts.push(m.field(offset));
        }
        d.offsets = edits(texts);
        Ok(d)
    }

    /// The range as the boxes say it, or what is wrong with them.
    fn range(&self) -> Result<ViewRange, String> {
        let mut r = ViewRange::default();
        for (i, p) in Plane::ALL.into_iter().enumerate() {
            let place = self.at.get(i).copied().unwrap_or(0);
            let chosen = self.bases.get(i).and_then(|l| l.get(place)).copied().unwrap_or(Base::Unlimited);
            // A plane the list was not moved on keeps what the plan had: the level above stays the level above.
            let base = match self.held.get(i) {
                Some((was, at)) if *at == place => *was,
                _ => chosen,
            };
            let text = self.offsets.get(i).map(typed).unwrap_or_default();
            let offset = match base {
                Base::Unlimited => 0.0,
                _ if text.trim().is_empty() => 0.0,
                _ => self.units.parse(&text).filter(|x| x.is_finite()).ok_or_else(|| tf("{}: the offset is a length", &[t(label(p))]))?,
            };
            // A plan's own level by name is its associated level, as files have always held it.
            let base = if base == Base::Level(self.level) { Base::Associated } else { base };
            r = r.with(p, base, offset);
        }
        Ok(r)
    }

    /// The range as typed goes to the plan. False, with the reason in the dialog, when it is no range or the core refuses it.
    fn apply(&mut self, host: &mut dyn Host) -> bool {
        self.error = None;
        let r = match self.range() {
            Ok(r) => r,
            Err(why) => {
                self.error = Some(why);
                return false;
            }
        };
        match host.execute("modify", &json!({"ids": [self.view], "view_range": range_json(&r)})) {
            Ok(_) => true,
            Err(why) => {
                self.error = Some(why);
                false
            }
        }
    }
}

impl Discipline for ViewRangeDialog {
    fn title(&self) -> String {
        if self.name.is_empty() { t("View Range").to_string() } else { tf("View Range: {}", &[&self.name]) }
    }

    fn width(&self) -> f32 {
        640.0
    }

    fn sections(&self) -> Vec<Section> {
        let rows = Plane::ALL
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                vec![
                    Cell::text(t(label(p)), 90.0),
                    Cell::Pick { pick: i, width: 220.0 },
                    Cell::text(t("Offset"), 60.0),
                    Cell::field(i, t(label(p)), self.units.name(), 110.0),
                ]
            })
            .collect();
        let mut out = vec![Section::new("", rows)];
        out.push(Section::new(
            "",
            vec![vec![Cell::text(
                t("The cut plane is always over the plan's own level. Top \u{2265} Cut Plane \u{2265} Bottom \u{2265} View Depth."),
                600.0,
            )]],
        ));
        if let Some(n) = &self.template {
            out.push(Section::new("", vec![vec![Cell::text(tf("A view template, {}, controls the view range.", &[n]), 600.0)]]));
        }
        out
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.offsets.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.offsets.get_mut(i)
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        let options = self.names.get(pick).filter(|o| !o.is_empty())?.clone();
        let p = Plane::ALL.get(pick)?;
        Some(Choice { name: t(label(*p)).to_string(), options, current: self.at.get(pick).copied() })
    }

    fn choose(&mut self, pick: usize, option: usize, _host: &mut dyn Host) {
        // A template that controls the range keeps it.
        if self.template.is_none()
            && let (Some(list), Some(at)) = (self.bases.get(pick), self.at.get_mut(pick))
            && option < list.len()
        {
            *at = option;
        }
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "apply" if self.template.is_none() => {
                self.apply(host);
            }
            "ok" if self.template.is_none() => {
                if self.apply(host) {
                    return Outcome::Close;
                }
            }
            "cancel" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        if self.template.is_some() {
            return vec![Foot::new("cancel", t("Close"), true)];
        }
        vec![Foot::new("apply", t("Apply"), false), Foot::new("cancel", t("Cancel"), false), Foot::new("ok", t("OK"), true)]
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests;
