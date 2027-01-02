//! A note can point to several places. The next click places a target, then the note stays selected for editing.
use super::*;
use bimcraft_core::text::leaders::Leader;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placement {
    Continue(Id),
    AddLeader(Id),
}

impl Placement {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Continue(_) => msg!("Click where the text goes on"),
            Self::AddLeader(_) => msg!("Click where its leader ends. Esc cancels."),
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Continue(_) => msg!("Click where the text goes on: in this view, or open another sheet or view first. Esc cancels."),
            Self::AddLeader(_) => self.label(),
        }
    }
}

/// The same draft for the preview and the click. Adding to an old note keeps its original target and leader kind.
pub(crate) fn with_leader(m: &Model, id: Id, view: Id, at: P2) -> Option<Note> {
    let Element::Text(n) = m.elements.get(id)? else { return None };
    if !m.same(n.view, view) {
        return None;
    }
    let mut note = n.clone();
    if let Some(end) = note.leader.take() {
        note.leaders.push(Leader::Point(end));
    }
    if note.leaders.is_empty() {
        note.leader_kind = LeaderKind::TwoSegment;
    }
    note.leaders.push(Leader::Point(at));
    Some(note)
}

impl BimApp {
    /// A preview of the note moving on its own. Translating the finished drawing would also move its targets.
    pub(crate) fn moving_note(&self, m: &Model, by: P2) -> Option<Element> {
        let &[id] = self.selection.as_slice() else { return None };
        let Element::Text(n) = m.elements.get(id)? else { return None };
        n.leaders().next()?;
        Some(Element::Text(Note { at: n.at + by, ..n.clone() }))
    }

    pub(super) fn begin_note_action(&mut self, action: Placement) {
        self.finish_note();
        self.set_tool(crate::Tool::Text);
        self.note_action = Some(action);
        self.status = Status { text: t(action.hint()).into(), error: false, folders: Vec::new() };
    }

    pub(crate) fn place_note_action(&mut self, action: Placement, view: Id, at: P2) {
        let selected = match action {
            Placement::Continue(after) => {
                self.run("text", json!({"continues": after, "view": view, "at": at})).and_then(|v| v["id"].as_u64())
            }
            Placement::AddLeader(id) => {
                let Some(n) = with_leader(&self.session.model, id, view, at) else {
                    self.status = Status { text: t("Place the leader in the note's view.").into(), error: true, folders: Vec::new() };
                    return;
                };
                self.run("modify", json!({"id": id, "leaders": n.leaders, "leader_kind": n.leader_kind})).map(|_| id)
            }
        };
        if let Some(id) = selected {
            self.set_tool(crate::Tool::Modify);
            self.selection = vec![id];
        } else {
            self.note_action = Some(action);
        }
    }

    /// A removal takes only the chosen leader. List its target in the drawing's units, in placement order.
    pub(super) fn leader_options(&mut self, ui: &mut Ui, id: Id) -> bool {
        if ui.button(t("Add Leader")).clicked() {
            self.begin_note_action(Placement::AddLeader(id));
            return true;
        }
        let m = &self.session.model;
        let Some(Element::Text(n)) = m.elements.get(id) else { return false };
        let mut remove = None;
        if n.leaders().next().is_some() {
            ui.menu_button(t("Remove Leader"), |ui| {
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for (i, l) in n.leaders().enumerate() {
                        let P2(x, y) = l.end();
                        if ui.button(format!("{}   ({}, {})", i + 1, m.units.length(x), m.units.length(y))).clicked() {
                            remove = Some(i);
                            ui.close();
                        }
                    }
                });
            });
        }
        if let Some(i) = remove {
            let mut leaders: Vec<_> = n.leaders().collect();
            leaders.remove(i);
            self.run("modify", json!({"id": id, "leaders": leaders}));
            return true;
        }
        false
    }
}

/// Leader points are in view coordinates. Only the text frame itself uses paper millimetres local to the note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    Frame(Grip),
    End(usize),
    Elbow(usize),
}

impl Handle {
    pub(super) fn positions(m: &Model, n: &Note, layout: &Layout, d: &Drawing, at: Place) -> Vec<(Self, Pos2)> {
        let frame = d.note_frame(n);
        let mut handles: Vec<_> = Grip::of(n, layout).into_iter().map(|g| (Self::Frame(g), at.pos(frame.px(g.place(n, layout))))).collect();
        if let Some(t) = m.text_types.get(&n.type_name) {
            for (i, leader) in n.leaders().enumerate() {
                let [_, elbow, end] = frame.leader(d.view, layout.width, t, n.leader_kind, leader);
                handles.push((Self::End(i), at.pos(end)));
                handles.push((Self::Elbow(i), at.pos(elbow)));
            }
        }
        handles
    }

    /// Drawn at `at` on the screen: an elbow round, as a tag's is, the others square.
    pub(super) fn paint(self, p: &egui::Painter, pal: &Palette, at: Pos2, held: bool) {
        if !matches!(self, Self::Elbow(_)) {
            grip_square(p, pal, at, held);
            return;
        }
        p.circle(at, 4.5, if held { pal.accent } else { pal.surface }, Stroke::new(1.5, pal.accent));
    }

    pub(super) fn tip(self) -> &'static str {
        match self {
            Self::Frame(g) => g.tip(),
            Self::End(_) => t("Drag to move the leader end"),
            Self::Elbow(_) => t("Drag to move the leader elbow"),
        }
    }

    /// Whether `to` is on the straight line from the note to the target `end`, near enough to straighten its leader. Only a
    /// straight one goes by a line of its own there; another has its shoulder or its arc.
    fn straightens(m: &Model, n: &Note, layout: &Layout, d: &Drawing, end: P2, to: P2) -> bool {
        let Some(t) = m.text_types.get(&n.type_name).filter(|_| n.leader_kind == LeaderKind::Straight) else { return false };
        let [from, _, _] = d.note_frame(n).leader(d.view, layout.width, t, n.leader_kind, Leader::Point(end));
        crate::tagleader::off_line(to, d.view.mm(from), end) <= crate::canvas::SNAP / d.view.scale
    }

    pub(super) fn pull(self, n: &mut Note, layout: &Layout, d: &Drawing, to: (f32, f32), m: &Model) {
        match self {
            Self::Frame(g) => g.pull(n, layout, d.note_frame(n).mm(to), m.units),
            Self::End(i) | Self::Elbow(i) => {
                let q = d.view.mm(to);
                let elbow = matches!(self, Self::Elbow(_));
                if let Some(end) = n.leader {
                    if !elbow {
                        n.leader = Some(q);
                        return;
                    }
                    if Self::straightens(m, n, layout, d, end, q) {
                        return;
                    }
                    n.leader = None;
                    n.leaders.push(Leader::Point(end));
                }
                let Some(was) = n.leaders.get(i).copied() else { return };
                let next = match was.elbow() {
                    _ if elbow && Self::straightens(m, n, layout, d, was.end(), q) => Leader::Point(was.end()),
                    _ if elbow => Leader::Bent { end: was.end(), elbow: q },
                    Some(elbow) => Leader::Bent { end: q, elbow },
                    None => Leader::Point(q),
                };
                if let Some(leader) = n.leaders.get_mut(i) {
                    *leader = next;
                }
            }
        }
    }

    pub(super) fn change(self, id: Id, n: &Note) -> Value {
        match self {
            Self::Frame(_) => json!({"id": id, "width": n.width, "column_height": n.column_height}),
            Self::End(_) if n.leader.is_some() => json!({"id": id, "leader": n.leader}),
            _ => json!({"id": id, "leaders": n.leaders}),
        }
    }
}
