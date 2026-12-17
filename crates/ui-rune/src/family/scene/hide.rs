//! Temporary Hide/Isolate in the family document's views (egui's `editor/temp_hide.rs`, for a family that is not adaptive): Hide Element
//! (HH), Hide Category (HC), Isolate Element (HI), Isolate Category (IC) and Reset (HR). What is hidden is the views' for now: no part of
//! the draft, so neither saved, nor a step of its history, nor an unsaved change; it goes when the family closes.
//!
//! A family has no categories of elements as a project has, so its views' own stand for them, as Revit's family editor names them: the
//! forms (solid and void alike), the reference planes (the family's own and the center datums; Ref. Level, which every view stands on, is left alone) and, in the
//! preview of a door or a window, the wall it stands in. Only forms and planes can be selected, so only they are hidden by Hide Category;
//! Isolate Category hides every other one the view draws, and Isolate Element the reference planes or the wall too, as Revit's hides every
//! element but those selected.

use std::collections::BTreeSet;

use bimcraft_core::family::select::Picked;
use bimcraft_core::family::{Expr, Family};
use bimcraft_core::ids::Guid;

use crate::family::select::Selection;

/// What the views of a family count as a category, for Hide and Isolate Category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// Every form, solid or void.
    Forms,
    /// The family's own reference planes.
    Planes,
    /// The wall a door's or a window's preview stands in.
    Host,
}

/// What the document's views hide for now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Temp {
    forms: BTreeSet<Guid>,
    planes: BTreeSet<Guid>,
    kinds: BTreeSet<Kind>,
}

/// What Temporary Hide/Isolate was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Hide Element (HH), or with `category` Hide Category (HC).
    Hide { category: bool },
    /// Isolate Element (HI), or with `category` Isolate Category (IC).
    Isolate { category: bool },
    /// Reset Temporary Hide/Isolate (HR).
    Reset,
}

impl Temp {
    /// Whether it hides anything: the views wear the cyan frame.
    pub fn hides(&self) -> bool {
        !(self.forms.is_empty() && self.planes.is_empty() && self.kinds.is_empty())
    }

    /// Whether form `i` of `f` is hidden for now.
    pub fn form(&self, f: &Family, i: usize) -> bool {
        self.kinds.contains(&Kind::Forms) || f.forms.get(i).is_some_and(|x| self.forms.contains(&x.guid))
    }

    /// Whether plane `g` is hidden for now in a plan or an elevation.
    pub fn plane(&self, g: Guid) -> bool {
        self.kinds.contains(&Kind::Planes) || self.planes.contains(&g)
    }

    /// Whether the wall a door's or a window's preview stands in is hidden for now.
    pub fn host(&self) -> bool {
        self.kinds.contains(&Kind::Host)
    }

    /// Whether something that Hide and Isolate act on is selected: a form or a plane.
    pub fn picked(selection: &Selection) -> bool {
        selection.items().iter().any(|p| matches!(p, Picked::Form(_) | Picked::Plane(_)))
    }

    /// Hide, Isolate or Reset, on what `selection` holds of `f`. Why not, when nothing is selected. The caller lets the selection go.
    pub fn apply(&mut self, asked: Asked, f: &Family, selection: &Selection) -> Result<(), &'static str> {
        if asked == Asked::Reset {
            *self = Temp::default();
            return Ok(());
        }
        if !Temp::picked(selection) {
            return Err("select what to hide or isolate first");
        }
        let (mut forms, mut planes) = (BTreeSet::new(), BTreeSet::new());
        for p in selection.items() {
            match *p {
                Picked::Form(i) => forms.extend(f.forms.get(i).map(|x| x.guid)),
                Picked::Plane(g) => {
                    planes.insert(g);
                }
                _ => {}
            }
        }
        let mut picked = BTreeSet::new();
        if !forms.is_empty() {
            picked.insert(Kind::Forms);
        }
        if !planes.is_empty() {
            picked.insert(Kind::Planes);
        }
        let host = f.category.hosted().then_some(Kind::Host);
        let every: BTreeSet<Kind> = host.into_iter().chain([Kind::Forms, Kind::Planes]).collect();
        let every_form: BTreeSet<Guid> = f.forms.iter().map(|x| x.guid).collect();
        let every_plane: BTreeSet<Guid> = f.planes.iter().filter(|p| !p.level).map(|p| p.guid).collect();
        match asked {
            Asked::Hide { category: false } => {
                self.forms.extend(forms);
                self.planes.extend(planes);
            }
            Asked::Hide { category: true } => self.kinds.extend(picked),
            // All but what is selected goes: the other elements, and the categories that are not elements to select.
            Asked::Isolate { category: false } => {
                self.forms = every_form.difference(&forms).copied().collect();
                if planes.is_empty() {
                    self.kinds = every.into_iter().filter(|k| matches!(k, Kind::Planes | Kind::Host)).collect();
                } else {
                    self.planes = every_plane.difference(&planes).copied().collect();
                    self.kinds = every.into_iter().filter(|k| *k == Kind::Host).collect();
                }
            }
            Asked::Isolate { category: true } => {
                (self.forms, self.planes) = (BTreeSet::new(), BTreeSet::new());
                self.kinds = every.difference(&picked).copied().collect();
            }
            Asked::Reset => {}
        }
        Ok(())
    }
}

/// Family `f` as the views draw it while forms are hidden for now: each solid form `hidden` says is left out. A void stays, cutting as it
/// did: a view never draws one, so hiding it hides nothing. None when none is.
pub fn without(f: &Family, hidden: impl Fn(usize) -> bool) -> Option<Family> {
    let mut g = f.clone();
    let mut any = false;
    for (i, form) in g.forms.iter_mut().enumerate() {
        if !form.void && hidden(i) {
            form.visible = Some(Expr::Number(0.0));
            any = true;
        }
    }
    any.then_some(g)
}
