//! Explicit cutting relationships among family forms. A form-cutting void automatically cuts earlier solids.
//! A solid form can name additional cutters in `cut_by`, exempt eligible voids in `uncut_by`, or name joined
//! solids in `joined_by`. A joined solid keeps its material in the overlap.
//!
//! A cutter uses its original geometry. A hidden form contributes no geometry, and cycles among solid cutters
//! are rejected by [`check_cutting`]. [`Family::tidy_cutting`] removes redundant relationships after reordering.
//! [`Family::forget_cuts`] removes references to a deleted form. See [`Family::copies`] for copying relationships.

use super::*;

/// The limit on the number of forms named in each list.
pub const MAX_CUTTERS: usize = 100;

fn shown(i: usize) -> String {
    format!("form {}", i + 1)
}

/// Whether `forms` hold sound cutting lists: every GUID named a form of the family with a GUID (a form drawn in the editor
/// may not have one yet), not the form itself, none twice in a list, at most [`MAX_CUTTERS`] in each; a void with none of the
/// lists; `cut_by` naming no void that cuts the host alone, nor one listed after the form (it cuts it already); `joined_by` naming solid forms; `uncut_by` naming voids listed
/// after the form that would cut it; and no loop of cutting.
pub fn check_cutting(forms: &[Form]) -> Result<(), String> {
    let find = |g: Guid| forms.iter().position(|f| f.guid == g);
    for (i, form) in forms.iter().enumerate() {
        let who = shown(i);
        let lists = [("cut_by", &form.cut_by), ("uncut_by", &form.uncut_by), ("joined_by", &form.joined_by)];
        if form.void && lists.iter().any(|(_, l)| !l.is_empty()) {
            return Err(format!("{who}: a void is never cut, so `cut_by`, `uncut_by` and `joined_by` are for solid forms; leave them out"));
        }
        for (key, list) in lists {
            if list.len() > MAX_CUTTERS {
                return Err(format!("{who}: `{key}` names {} forms, more than {MAX_CUTTERS}", list.len()));
            }
            let mut seen = BTreeSet::new();
            for g in list {
                if g.is_nil() {
                    return Err(format!("{who}: `{key}` names a form with no GUID; give it one first"));
                }
                let Some(m) = find(*g) else {
                    return Err(format!("{who}: `{key}` names {g}, which isn't a form of this family"));
                };
                if m == i {
                    return Err(format!("{who}: `{key}` names the form itself"));
                }
                if !seen.insert(*g) {
                    return Err(format!("{who}: `{key}` names {} twice", shown(m)));
                }
                let by = &forms[m];
                match key {
                    "cut_by" if by.void && !by.cuts().forms() => {
                        return Err(format!("{who}: `cut_by` names {}, a void that cuts the host alone, which cuts no form", shown(m)));
                    }
                    "cut_by" if by.void && m > i => {
                        return Err(format!(
                            "{who}: `cut_by` names {}, a void listed after it, which cuts it already; leave it out",
                            shown(m)
                        ));
                    }
                    "joined_by" if by.void => {
                        return Err(format!("{who}: `joined_by` names {}, a void; a void cuts as it is, join solid forms", shown(m)));
                    }
                    "uncut_by" => {
                        if !by.void {
                            return Err(format!(
                                "{who}: `uncut_by` names {}, which isn't a void; only a void listed after it cuts a form on its own",
                                shown(m)
                            ));
                        }
                        if m < i || !by.cuts().forms() {
                            return Err(format!(
                                "{who}: `uncut_by` names {}, which wouldn't cut it anyway (a void cuts the forms listed before it, and not if it cuts the host alone)",
                                shown(m)
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // A loop: each solid and the solid forms that cut it, a walk that comes back to where it began.
    let edges: Vec<Vec<usize>> =
        forms.iter().map(|f| f.cut_by.iter().chain(&f.joined_by).filter_map(|g| find(*g)).filter(|m| !forms[*m].void).collect()).collect();
    let mut state = vec![0u8; forms.len()];
    for start in 0..forms.len() {
        let mut path: Vec<(usize, usize)> = Vec::new();
        if state[start] == 0 {
            state[start] = 1;
            path.push((start, 0));
        }
        while let Some(&(at, k)) = path.last() {
            if let Some(&next) = edges[at].get(k) {
                if let Some(top) = path.last_mut() {
                    top.1 += 1;
                }
                match state[next] {
                    0 => {
                        state[next] = 1;
                        path.push((next, 0));
                    }
                    1 => {
                        let from = path.iter().position(|(x, _)| *x == next).unwrap_or(0);
                        let names: Vec<String> = path[from..].iter().map(|(x, _)| shown(*x)).chain([shown(next)]).collect();
                        return Err(format!(
                            "{}: cut by a loop of forms ({}), which would take what they all share out of every one of them: \
                             take one of them out of the loop",
                            shown(next),
                            names.join(" is cut by ")
                        ));
                    }
                    _ => {}
                }
            } else {
                state[at] = 2;
                path.pop();
            }
        }
    }
    Ok(())
}

/// [`Family::tidy_cutting`] on forms alone, which an editor holds apart from its family.
pub fn tidy_forms(forms: &mut [Form]) {
    let place: Vec<(Guid, bool, bool)> = forms.iter().map(|f| (f.guid, f.void, f.cuts().forms())).collect();
    let find = |g: &Guid| if g.is_nil() { None } else { place.iter().position(|p| p.0 == *g) };
    for (i, form) in forms.iter_mut().enumerate() {
        form.uncut_by.retain(|g| find(g).is_none_or(|m| !place[m].1 || (m > i && place[m].2)));
        form.cut_by.retain(|g| find(g).is_none_or(|m| !(place[m].1 && place[m].2 && m > i)));
    }
}

impl Family {
    /// Whether `cutter` has a cutting relationship to `target`, by their places in the forms list. The relationship
    /// holds even when either form is hidden or the two forms do not intersect.
    pub(super) fn cutter_applies(&self, target: usize, cutter: usize) -> bool {
        let (form, by) = (&self.forms[target], &self.forms[cutter]);
        if target == cutter || form.void {
            return false;
        }
        match by.void {
            true if !by.cuts().forms() => false,
            true if cutter > target => !form.uncut_by.contains(&by.guid),
            true => form.cut_by.contains(&by.guid),
            false => form.cut_by.contains(&by.guid) || form.joined_by.contains(&by.guid),
        }
    }

    /// The forms that cut form `i`, as their places in the list, in the order they cut it: the voids listed after it that cut
    /// forms, less its `uncut_by`; then its `cut_by`, then its `joined_by`, none twice. None for a void.
    pub fn cutters(&self, i: usize) -> Vec<usize> {
        let Some(form) = self.forms.get(i).filter(|f| !f.void) else { return Vec::new() };
        let place = |g: &Guid| if g.is_nil() { None } else { self.forms.iter().position(|f| f.guid == *g) };
        let mut out: Vec<usize> = (i + 1..self.forms.len()).filter(|&k| self.forms[k].void && self.cutter_applies(i, k)).collect();
        for m in form.cut_by.iter().chain(&form.joined_by).filter_map(place) {
            if self.cutter_applies(i, m) && !out.contains(&m) {
                out.push(m);
            }
        }
        out
    }

    /// The lists made sound again after the forms were moved about, which changes what the list's order says: an `uncut_by`
    /// naming a void no longer listed after its form (or one that now cuts the host alone) and a `cut_by` naming a void now
    /// listed after its form (which cuts it by the order) are taken out. Nothing else is touched: what [`check_cutting`]
    /// refuses for another reason it still refuses.
    pub fn tidy_cutting(&mut self) {
        tidy_forms(&mut self.forms);
    }

    /// Every list of every form without `gone`, as removing that form leaves them.
    pub fn forget_cuts(&mut self, gone: Guid) {
        if gone.is_nil() {
            return;
        }
        for f in &mut self.forms {
            f.cut_by.retain(|g| *g != gone);
            f.uncut_by.retain(|g| *g != gone);
            f.joined_by.retain(|g| *g != gone);
        }
    }

    /// Forms `target` and `cutter` as places in the list, each with a GUID, and different.
    fn pair(&self, target: usize, cutter: usize) -> Result<(Guid, Guid), String> {
        let at = |i: usize| self.forms.get(i).ok_or_else(|| format!("{} isn't a form of this family", shown(i)));
        let (t, c) = (at(target)?, at(cutter)?);
        if target == cutter {
            return Err(format!("{} can't cut itself", shown(target)));
        }
        for (i, f) in [(target, t), (cutter, c)] {
            if f.guid.is_nil() {
                return Err(format!("{} has no GUID yet; give it one first", shown(i)));
            }
        }
        Ok((t.guid, c.guid))
    }

    /// Makes `edit` to the forms, kept where they stay sound ([`check_cutting`]) and left as they were where they don't.
    fn recut(&mut self, edit: impl FnOnce(&mut Vec<Form>)) -> Result<(), String> {
        let mut forms = self.forms.clone();
        edit(&mut forms);
        check_cutting(&forms)?;
        self.forms = forms;
        Ok(())
    }

    /// `cutter` made to cut `target`, a solid form: a void listed after it that was told not to is let cut again; any other
    /// void, or a solid, is named in its `cut_by`. Refused where it cuts it already, or where the lists would not be sound.
    pub fn cut(&mut self, target: usize, cutter: usize) -> Result<(), String> {
        let (t, c) = self.pair(target, cutter)?;
        if self.forms[target].void {
            return Err(format!("{} is a void, and a void is never cut", shown(target)));
        }
        if self.forms[cutter].void && !self.forms[cutter].cuts().forms() {
            return Err(format!("{} cuts the host alone, which cuts no form", shown(cutter)));
        }
        if self.cutter_applies(target, cutter) {
            return Err(format!("{} cuts {} already", shown(cutter), shown(target)));
        }
        self.recut(|forms| {
            if cutter > target && forms[cutter].void {
                forms[target].uncut_by.retain(|g| *g != c);
            } else {
                forms[target].cut_by.push(c);
            }
        })
        .map_err(|e| format!("{e} (cutting {t} by {c})"))
    }

    /// `cutter` made not to cut `target` any more: a void listed after it is named in its `uncut_by`, any other taken from its
    /// `cut_by`. A joined form is taken off with [`Family::unjoin`]. Refused where it doesn't cut it.
    pub fn uncut(&mut self, target: usize, cutter: usize) -> Result<(), String> {
        let (_, c) = self.pair(target, cutter)?;
        if self.forms[target].joined_by.contains(&c) {
            return Err(format!("{} is joined to {}: unjoin them instead", shown(cutter), shown(target)));
        }
        if !self.cutter_applies(target, cutter) {
            return Err(format!("{} doesn't cut {}", shown(cutter), shown(target)));
        }
        self.recut(|forms| {
            if forms[target].cut_by.contains(&c) {
                forms[target].cut_by.retain(|g| *g != c);
            } else {
                forms[target].uncut_by.push(c);
            }
        })
    }

    /// Solid form `cutter` joined to solid form `target`: it cuts it and both are drawn. Refused where either is a void or
    /// has no GUID, where they are joined already, where it would close a loop, or where `target` is cut by [`MAX_CUTTERS`]
    /// forms already.
    pub fn join(&mut self, target: usize, cutter: usize) -> Result<(), String> {
        let (_, c) = self.pair(target, cutter)?;
        for i in [target, cutter] {
            if self.forms[i].void {
                return Err(format!("{} is a void; join solid forms", shown(i)));
            }
        }
        let (t, k) = (&self.forms[target], &self.forms[cutter]);
        if t.joined_by.contains(&c) || k.joined_by.contains(&t.guid) {
            return Err(format!("{} and {} are joined already", shown(target), shown(cutter)));
        }
        if t.cut_by.contains(&c) {
            return Err(format!("{} cuts {} already; take it out of `cut_by` before joining them", shown(cutter), shown(target)));
        }
        if k.cut_by.contains(&t.guid) {
            return Err(format!("{} cuts {} already; take it out of `cut_by` before joining them", shown(target), shown(cutter)));
        }
        self.recut(|forms| forms[target].joined_by.push(c))
    }

    /// Forms `a` and `b` not joined any more, whichever cut the other. Refused where they aren't joined.
    pub fn unjoin(&mut self, a: usize, b: usize) -> Result<(), String> {
        let (ga, gb) = self.pair(a, b)?;
        if !self.forms[a].joined_by.contains(&gb) && !self.forms[b].joined_by.contains(&ga) {
            return Err(format!("{} and {} aren't joined", shown(a), shown(b)));
        }
        self.recut(|forms| {
            forms[a].joined_by.retain(|g| *g != gb);
            forms[b].joined_by.retain(|g| *g != ga);
        })
    }

    /// The join of `a` and `b` turned round: the one that cut the other is cut by it. Refused where they aren't joined.
    pub fn switch_join_order(&mut self, a: usize, b: usize) -> Result<(), String> {
        let (ga, gb) = self.pair(a, b)?;
        let a_cut_by_b = self.forms[a].joined_by.contains(&gb);
        if !a_cut_by_b && !self.forms[b].joined_by.contains(&ga) {
            return Err(format!("{} and {} aren't joined", shown(a), shown(b)));
        }
        let (cut, cutter, gcut, gcutter) = if a_cut_by_b { (a, b, ga, gb) } else { (b, a, gb, ga) };
        self.recut(|forms| {
            forms[cut].joined_by.retain(|g| *g != gcutter);
            forms[cutter].joined_by.push(gcut);
        })
    }
}
