//! What a connected agent asks the window to show ([`bimcraft_core::bridge::Show`], the MCP tool `desktop_show`): a view opened, a
//! place in it gone to, elements selected, so who watches the agent work sees where. The view is the user's: it moves only while
//! they let agents move it (File > Settings > Agents), and not while their hand is in something it would take from them. All of a
//! request is worked out before any of it is done, so one that is refused leaves the window as it was. Nothing here changes the
//! model or its undo history: a 3D view whose camera the project keeps is moved on screen only (`orbit::Orbit::lent`).

use std::sync::Arc;

use bimcraft_core::bridge::{self, Close, Place, Show};
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::{inquiry, render, schedule};
use serde_json::{Value, json};

use crate::orbit::Asked;
use crate::{BimApp, SCHEDULES, Sheet, Tool};

/// Why `ceiling` is refused of another view.
const NO_CEILING: &str = "`ceiling`: only a level's plan or a plan view has a ceiling plan";

/// A view an agent named: what the window opens for it, and which 3D view that is (none: the default, or no 3D view).
type View = (Sheet, Option<Id>);

/// Where the elements asked for are.
enum Found {
    /// Here, in the view on screen or the one named.
    Here(Place),
    /// In another view, as the one on screen draws none of them.
    In(View, Place),
}

impl BimApp {
    /// Does `show`, and answers with the desktop's context after it. `held`: a button of the pointer is down.
    pub(crate) fn agent_show(&mut self, show: &Show, held: bool) -> Result<Value, String> {
        let m = self.let_show(held)?;
        let ids = match &show.ids {
            Some(names) => Some(elements(&m, names)?),
            None => None,
        };
        let view = match &show.view {
            Some(named) => Some(self.view_asked(&m, named, show.ceiling)?),
            None => None,
        };
        let here = view.unwrap_or((self.sheet, None));
        let (open, place) = match (show.place, ids.as_deref()) {
            (Some(place), _) => (view, Some(self.checked(here.0, place)?)),
            (None, Some(ids @ [_, ..])) => match self.find(&m, here.0, view.is_some(), ids) {
                Some(Found::Here(place)) => (view, Some(place)),
                Some(Found::In(other, place)) => (Some(other), Some(place)),
                // A schedule and a sheet have rows and paper: what is selected is lit there, and nothing is gone to.
                None if view.is_some() && !show.keep_selection && !drawn_in(here.0) => (view, None),
                None if view.is_some() => return Err(format!("`{}` shows none of these elements", self.view_name(here.0))),
                None => return Err("no view shows any of these elements".into()),
            },
            _ => (view, None),
        };
        if let Some((sheet, three_d)) = open {
            match sheet {
                Sheet::View3D if three_d.or_else(|| m.default_3d()) != self.active_3d() => self.open_3d(three_d),
                _ if sheet != self.sheet => self.open_sheet(sheet),
                _ => {}
            }
        }
        if let Some(ids) = ids.filter(|_| !show.keep_selection) {
            self.selection = ids;
        }
        if let Some(place) = place {
            self.go_there(place, show.margin);
        }
        self.desktop_context()
    }

    /// Closes the views `close` names, as their tabs' own buttons do, and answers with the desktop's context and the views still
    /// open. One that isn't open is no error, and the last one stays. `held`: a button of the pointer is down.
    pub(crate) fn agent_close(&mut self, close: &Close, held: bool) -> Result<Value, String> {
        let m = self.let_show(held)?;
        match close {
            Close::Inactive => self.close_inactive_views(),
            Close::Views(named) => {
                let views = named.iter().map(|v| self.view_asked(&m, v, false)).collect::<Result<Vec<_>, _>>()?;
                let shown_3d = self.active_3d();
                for (sheet, three_d) in views {
                    // The 3D views share a tab: it is closed by the name of the one it shows.
                    if sheet != Sheet::View3D || three_d.or_else(|| m.default_3d()) == shown_3d {
                        self.close_view(sheet);
                    }
                }
            }
        }
        let mut context = self.desktop_context()?;
        let open = self.views.iter().copied().chain(self.floating.iter().map(|f| f.sheet));
        context["open_views"] = open.filter(|s| !matches!(s, Sheet::Family(..))).map(|s| json!(self.view_name(s))).collect();
        Ok(context)
    }

    /// The model, where an agent may move what the window shows now: the user lets it, and their hand is free.
    fn let_show(&self, held: bool) -> Result<Arc<Model>, String> {
        if !self.agents.show {
            return Err(bridge::LET_SHOW.into());
        }
        if self.session.model.uid != self.project {
            return Err("the window is not ready: it is switching projects; retry the request".into());
        }
        self.free_to_show(held)?;
        Ok(Arc::clone(&self.session.model))
    }

    /// Whether the user's hand is free: a view that moved, or another selection, would change what they are in the middle of.
    fn free_to_show(&self, held: bool) -> Result<(), String> {
        let busy = if self.home.shown {
            "the window is at Home, with no project's view on screen"
        } else if matches!(self.sheet, Sheet::Family(..)) {
            "the user is working in a family"
        } else if self.sketch.is_some() {
            "the user is in a sketch"
        } else if self.tool != Tool::Modify {
            "the user has a tool in hand"
        } else if held {
            "the user is dragging"
        } else {
            return Ok(());
        };
        Err(format!("{busy}: nothing was moved; ask again later"))
    }

    /// The view `named` names, as the Project Browser opens it.
    fn view_asked(&self, m: &Model, named: &Value, ceiling: bool) -> Result<View, String> {
        let id = match inquiry::view(m, named) {
            Ok(id) => id,
            Err(why) => {
                let name = named.as_str().unwrap_or_default();
                // The views every project has before they are elements of it.
                let sheet = match schedule::builtin(Some(name), None) {
                    _ if name == "{3D}" => Sheet::View3D,
                    Some((category, _)) => Sheet::Schedule(category),
                    None => return Err(why),
                };
                return if ceiling { Err(NO_CEILING.into()) } else { Ok((sheet, None)) };
            }
        };
        let level = matches!(m.elements.get(id), Some(Element::Level(_) | Element::PlanView(_)));
        if ceiling && !level {
            return Err(NO_CEILING.into());
        }
        let not_a_view = || format!("`view`: {named} is not a view");
        let sheet = match m.elements.get(id).ok_or_else(not_a_view)? {
            Element::PlanView(v) if v.ceiling => Sheet::Ceiling(id),
            Element::Level(_) | Element::PlanView(_) if ceiling => {
                let level = m.plan_level(id).ok_or_else(not_a_view)?;
                Sheet::Ceiling(m.primary_plan(level, true).unwrap_or(level))
            }
            Element::Level(_) => Sheet::Plan(m.primary_plan(id, false).unwrap_or(id)),
            Element::PlanView(_) => Sheet::Plan(id),
            Element::Section(_) | Element::Elevation(_) => Sheet::Section(id),
            // A reference callout is the view it opens.
            Element::DetailView(v) => match v.target {
                Some(target) => Sheet::Drafting(m.elements.id(target).ok_or_else(not_a_view)?),
                None if m.plan_level(id).is_some() => Sheet::Plan(id),
                None => Sheet::Section(id),
            },
            Element::DraftingView(_) => Sheet::Drafting(id),
            Element::View3D(_) => return Ok((Sheet::View3D, Some(id))),
            Element::Sheet(_) => Sheet::Paper(id),
            Element::Schedule(sc) => {
                let every = SCHEDULES.iter().map(|(c, _)| *c).find(|c| *c == sc.of && schedule::standard_id(m, c) == Some(id));
                every.map_or(Sheet::Table(id), Sheet::Schedule)
            }
            Element::PanelSchedule(_) | Element::RebarDetail(_) | Element::ColumnSchedule(_) => Sheet::Table(id),
            _ => return Err(not_a_view()),
        };
        Ok((sheet, None))
    }

    /// `place`, where `sheet` has places of its kind.
    fn checked(&self, sheet: Sheet, place: Place) -> Result<Place, String> {
        let why = match (sheet, place) {
            (Sheet::Schedule(_) | Sheet::Table(_), Place::Rect(_) | Place::Box(_)) => "is a table: it has no place to go to",
            (Sheet::View3D, Place::Rect(_)) => "is a 3D view: the corners of `extent` are [x, y, z]",
            (s, Place::Box(_)) if s != Sheet::View3D => "is drawn flat: the corners of `extent` are two numbers",
            _ => return Ok(place),
        };
        Err(format!("`{}` {why}", self.view_name(sheet)))
    }

    /// Where `ids` are: in view `sheet`; or, unless it was `named`, in the plan of their level, else in the 3D view.
    fn find(&self, m: &Model, sheet: Sheet, named: bool, ids: &[Id]) -> Option<Found> {
        if let Some(place) = place_in(m, sheet, ids) {
            return Some(Found::Here(place));
        }
        if named {
            return None;
        }
        if let Some((level, place)) = inquiry::shown(m, ids) {
            return Some(Found::In((Sheet::Plan(m.primary_plan(level, false).unwrap_or(level)), None), Place::Rect(place)));
        }
        place_in(m, Sheet::View3D, ids).map(|place| Found::In((Sheet::View3D, None), place))
    }

    /// Brings the view on screen to `place`, with `margin` round it.
    fn go_there(&mut self, place: Place, margin: f64) {
        match (self.sheet, place) {
            (Sheet::View3D, Place::Fit) => self.orbit.asked = Some(Asked::Fit),
            (Sheet::View3D, Place::Box([lo, hi])) => {
                self.orbit.asked = Some(Asked::Box(lo.map(|x| x - margin), hi.map(|x| x + margin)));
            }
            (Sheet::Plan(id) | Sheet::Ceiling(id) | Sheet::Section(id) | Sheet::Drafting(id) | Sheet::Paper(id), Place::Rect([lo, hi])) => {
                self.canvas.show(id, lo - P2(margin, margin), hi + P2(margin, margin));
            }
            (_, Place::Fit) => self.fit(),
            _ => {}
        }
    }
}

/// The elements `names` name, or which of them name none.
fn elements(m: &Model, names: &[String]) -> Result<Vec<Id>, String> {
    let found = inquiry::find(m, &names.join(" "));
    if !found.missing.is_empty() {
        return Err(format!("`ids`: nothing has these: {}", found.missing.join(", ")));
    }
    if !found.library.is_empty() {
        let ids: Vec<String> = found.library.iter().map(Id::to_string).collect();
        return Err(format!("`ids`: these are in the library, no elements to show: {}", ids.join(", ")));
    }
    Ok(found.ids)
}

/// Whether view `sheet` draws the model's elements where they stand.
fn drawn_in(sheet: Sheet) -> bool {
    !matches!(sheet, Sheet::Paper(_) | Sheet::Schedule(_) | Sheet::Table(_) | Sheet::Family(..))
}

/// Where view `sheet` shows `ids`: none where it shows none of them.
fn place_in(m: &Model, sheet: Sheet, ids: &[Id]) -> Option<Place> {
    // Fitted at any size: where a drawing's lines are in the model doesn't depend on it.
    const SIZE: u32 = 2000;
    let rect = match sheet {
        Sheet::Plan(id) => inquiry::drawn(&render::plan(m, id, SIZE, SIZE), ids),
        Sheet::Ceiling(id) => inquiry::drawn(&render::ceiling_plan(m, id, SIZE, SIZE), ids),
        Sheet::Drafting(id) => inquiry::drawn(&render::drafting(m, id, render::drafting_fit(m, id, SIZE, SIZE)), ids),
        Sheet::Section(id) => inquiry::in_section(m, id, ids),
        Sheet::View3D => return inquiry::solid(m, ids).map(Place::Box),
        Sheet::Paper(_) | Sheet::Schedule(_) | Sheet::Table(_) | Sheet::Family(..) => None,
    };
    rect.map(Place::Rect)
}
