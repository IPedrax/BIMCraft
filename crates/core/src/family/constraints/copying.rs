//! What is selected in a family's plan or elevation copied by a Ctrl+drag. Each copy is a new
//! element: a form with a new GUID and a new GUID for every line of its sketch, top and profiles (its formulas as they are),
//! a reference plane or line, a symbol, a connector and a nested instance (the same type) each with a new GUID, ids left
//! to be given. What a copy is drawn on is the copy of it where that is copied too, else what the original is drawn on. A
//! dimension is copied where every reference of it is copied, its references the copies: one selected, or one that holds a
//! constraint (a label, which keeps its parameter, a lock, EQ, Align's lock) among what is copied (a reporting parameter's
//! label isn't one, and a selected dimension's copy measures without it); one that reaches past the
//! copies isn't, so a lock to what isn't copied is dropped. Parameters aren't copied. A datum and a plane
//! that defines the origin, and what a pivot turns or is drawn on what it turns, aren't copied ([`CopyRefused`]). The copies are made where the originals are: a move
//! ([`Family::move_by`]) then puts them where they go.

use super::*;
use crate::family::nested::NestedInstance;

/// What a copy takes: the family's own reference planes and its reference lines by GUID, its forms, symbols, connectors and
/// nested instances by place, its dimensions selected by GUID.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copying {
    pub planes: Vec<Guid>,
    pub lines: Vec<Guid>,
    pub forms: Vec<usize>,
    pub symbols: Vec<usize>,
    pub connectors: Vec<usize>,
    pub nested: Vec<usize>,
    pub dimensions: Vec<Guid>,
}

/// Why a copy is refused, naming what isn't copied ([`Family::said`]).
#[derive(Clone, Debug, PartialEq)]
pub enum CopyRefused {
    /// A datum: Ref. Level and the two Center planes are the family's own, one each.
    Datum(Named),
    /// A plane that defines the origin, which one plane does in its direction.
    Origin(Named),
    /// A plane or a reference line that turns about a pivot, or a form or a line drawn on one: a pivot holds it to a
    /// point, which its copy would share.
    Pivot(Named),
}

/// The copies, made where the originals are, unpinned (FE-17), each list in the order of what it copies: to be added after the family's own.
/// `selected`, the dimensions among them copied because they were selected (the rest hold constraints among the copies);
/// `guids`, each original's GUID (an element's or a sketch line's) and its copy's.
#[derive(Clone, Debug, Default)]
pub struct Copies {
    pub planes: Vec<RefPlane>,
    pub lines: Vec<RefLine>,
    pub forms: Vec<Form>,
    pub symbols: Vec<Symbol>,
    pub connectors: Vec<Connector>,
    pub nested: Vec<NestedInstance>,
    /// A group of the family's for each all of whose symbols are copied: of the same name (its type), its symbols the copies.
    pub groups: Vec<crate::family::groups::Group>,
    pub dimensions: Vec<FamilyDimension>,
    /// The place in the family's dimensions of what each of `dimensions` copies.
    pub dimensions_of: Vec<usize>,
    pub selected: Vec<Guid>,
    pub guids: BTreeMap<Guid, Guid>,
}

impl Copies {
    /// What `host` names for a copy: the copy of it where it is copied, else itself.
    fn host(&self, host: PlaneRef) -> PlaneRef {
        match host {
            PlaneRef::Plane(g) => PlaneRef::Plane(self.guids.get(&g).copied().unwrap_or(g)),
            PlaneRef::Line(g, face) => PlaneRef::Line(self.guids.get(&g).copied().unwrap_or(g), face),
        }
    }

    /// A new GUID for `g`, remembered (a nil one stays nil: nothing names it).
    fn renew(&mut self, g: Guid) -> Guid {
        if g.is_nil() {
            return g;
        }
        let new = Guid::new();
        self.guids.insert(g, new);
        new
    }

    /// The copied witness for `r`. An implicit wall face stays with the host even if a copied form uses its GUID.
    fn reference(&self, family: &Family, r: DimRef) -> Option<DimRef> {
        let m = |g: Guid| self.guids.get(&g).copied();
        Some(match r {
            DimRef::Plane(g) if family.host_face(g).is_some() => return None,
            DimRef::Plane(g) => DimRef::Plane(m(g)?),
            DimRef::Form(g, e) => DimRef::Form(m(g)?, e),
            DimRef::Sketch(f, l) => DimRef::Sketch(m(f)?, m(l)?),
            DimRef::Point(f, l, s) => DimRef::Point(m(f)?, m(l)?, s),
            DimRef::Line(g, face) => DimRef::Line(m(g)?, face),
            DimRef::LinePoint(g, s) => DimRef::LinePoint(m(g)?, s),
            DimRef::ModelLine(g) => DimRef::ModelLine(m(g)?),
            DimRef::ModelLinePoint(g, s) => DimRef::ModelLinePoint(m(g)?, s),
            DimRef::Symbol(g, line, edge, 0) => DimRef::Symbol(
                m(g)?,
                match line {
                    Some(l) => Some(m(l)?),
                    None => None,
                },
                edge,
                0,
            ),
            // A copy brings a group's symbols, so a dimension to a generated item has no matching copy.
            DimRef::Symbol(..) => return None,
        })
    }
}

impl Copies {
    /// The copied forms' cutting lists (FE-16) as their copies' own, where `originals` are the family's forms and `taken`
    /// the places of those copied, in the order of `self.forms`. Remap copied pairs. A solid left behind loses its
    /// relationship to the copy. A void that cut the original still cuts the copy, even when the copy lands after it.
    /// The editor can place a copy beside its original, where [`Family::tidy_cutting`] removes redundant references.
    fn carry_cuts(&mut self, originals: &[Form], taken: &[usize]) {
        let taken: Vec<usize> = taken.iter().copied().filter(|i| originals.get(*i).is_some()).collect();
        let pos: BTreeMap<Guid, usize> =
            taken.iter().enumerate().filter(|(_, i)| !originals[**i].guid.is_nil()).map(|(k, i)| (originals[*i].guid, k)).collect();
        let copy_of = |g: &Guid| self.guids.get(g).copied().filter(|_| pos.contains_key(g));
        let mut carried = Vec::new();
        for (k, &i) in taken.iter().enumerate() {
            let f = &originals[i];
            // A copy of a void listed after the copy cuts it by the order, so naming it would be redundant.
            let redundant =
                |g: &Guid| originals.iter().any(|v| v.guid == *g && v.void && v.cuts().forms()) && pos.get(g).is_some_and(|p| *p > k);
            let mut by: Vec<Guid> = f
                .cut_by
                .iter()
                .filter(|g| !redundant(g))
                .filter_map(|g| copy_of(g).or_else(|| originals.iter().any(|v| v.guid == *g && v.void && v.cuts().forms()).then_some(*g)))
                .collect();
            let joined: Vec<Guid> = f.joined_by.iter().filter_map(copy_of).collect();
            // What it was told not to be cut by stays off the copy: a copy of a void listed after the copy (a copy of one before
            // it cuts nothing of it), and a void that isn't copied, which an editor that puts the copy beside the original
            // lists after it. Where a copy lands before such a void, [`Family::tidy_cutting`] takes the entry out.
            let uncut: Vec<Guid> =
                f.uncut_by.iter().filter(|g| pos.get(g).is_none_or(|p| *p > k)).map(|g| copy_of(g).unwrap_or(*g)).collect();
            if !f.void {
                for v in originals.iter().skip(i + 1).filter(|v| v.void && v.cuts().forms() && !v.guid.is_nil()) {
                    if f.uncut_by.contains(&v.guid) {
                        continue;
                    }
                    match pos.get(&v.guid) {
                        // Listed after the copy, it cuts it by the order.
                        Some(p) if *p > k => {}
                        Some(_) => by.extend(copy_of(&v.guid)),
                        None => by.push(v.guid),
                    }
                }
            }
            let mut seen = BTreeSet::new();
            by.retain(|g| seen.insert(*g));
            carried.push((by, uncut, joined));
        }
        for (c, (by, uncut, joined)) in self.forms.iter_mut().zip(carried) {
            (c.cut_by, c.uncut_by, c.joined_by) = (by, uncut, joined);
        }
    }

    /// Rekey paint after the copy's cutting relationships are known. `destination` supplies original voids referenced
    /// by a clipboard copy whose cutter is still in the family.
    pub(in crate::family) fn carry_paint(&mut self, source: &Family, taken: &[usize], destination: Option<&Family>) {
        let originals = taken.iter().copied().filter(|&i| i < source.forms.len());
        for (copy, i) in self.forms.iter_mut().zip(originals) {
            let alive = |key: &FormFace| {
                if let FormFace::Cut { by, face } = key
                    && !self.guids.contains_key(by)
                {
                    return copy.cut_by.contains(by)
                        && (source.has_face(i, key)
                            || destination.is_some_and(|f| {
                                f.forms.iter().any(|v| v.guid == *by && v.void && v.cuts().forms() && v.has_original_face(face))
                            }));
                }
                source.has_face(i, key)
            };
            copy.paint = source.forms[i]
                .paint
                .iter()
                .filter(|p| alive(&p.face))
                .cloned()
                .map(|mut p| {
                    p.face = p.face.renamed(&|g| self.guids.get(&g).copied().unwrap_or(g));
                    p
                })
                .collect();
        }
    }
}

impl Family {
    /// The copies of what `copying` takes, made where the originals are; or why not.
    pub fn copies(&self, copying: &Copying) -> Result<Copies, CopyRefused> {
        let mut out = Copies::default();
        // In the family's order, so a line drawn on a line copied finds its host's copy made already.
        for p in self.planes.iter().filter(|p| copying.planes.contains(&p.guid)) {
            let said = Named::Plane(p.guid);
            if p.datum() {
                return Err(CopyRefused::Datum(said));
            }
            if p.defines_origin {
                return Err(CopyRefused::Origin(said));
            }
            if p.pivot.is_some() {
                return Err(CopyRefused::Pivot(said));
            }
        }
        if let Some(g) = copying.planes.iter().find(|g| !self.planes.iter().any(|p| p.guid == **g)) {
            // A datum the family doesn't list (a file of 17's): still a datum.
            return Err(CopyRefused::Datum(Named::Plane(*g)));
        }
        // What a pivot turns, and what is drawn on it, turns with it: its copy would turn about the same point.
        let turns = |host: &PlaneRef| match host {
            PlaneRef::Plane(h) => self.planes.iter().any(|p| p.guid == *h && p.pivot.is_some()),
            PlaneRef::Line(h, _) => self.lines.iter().any(|l| l.guid == *h && l.pivot.is_some()),
        };
        for l in self.lines.iter().filter(|l| copying.lines.contains(&l.guid)) {
            if l.pivot.is_some() || turns(&l.host) {
                return Err(CopyRefused::Pivot(Named::Line(l.guid)));
            }
        }
        for &i in &copying.forms {
            if self.forms.get(i).is_some_and(|f| turns(&f.host)) {
                return Err(CopyRefused::Pivot(Named::Form(i)));
            }
        }
        for p in self.planes.iter().filter(|p| copying.planes.contains(&p.guid)) {
            let mut c = p.clone();
            c.id = 0;
            c.guid = out.renew(p.guid);
            c.pinned = false;
            // A family has one top level: its copy is a plane.
            c.level = false;
            // A name and a named reference (Left through Top) are one plane's: the copy has neither.
            c.name.clear();
            if c.reference.named() {
                c.reference = Reference::Weak;
            }
            out.planes.push(c);
        }
        for l in self.lines.iter().filter(|l| copying.lines.contains(&l.guid)) {
            let mut c = l.clone();
            c.id = 0;
            c.guid = out.renew(l.guid);
            c.pinned = false;
            c.host = out.host(l.host);
            if c.reference.named() {
                c.reference = Reference::Weak;
            }
            out.lines.push(c);
        }
        for &i in &copying.forms {
            let Some(f) = self.forms.get(i) else { continue };
            let mut c = f.clone();
            c.id = 0;
            c.guid = out.renew(f.guid);
            c.pinned = false;
            c.hosts_mut(&mut |h| *h = out.host(*h));
            for l in c.sweep.iter_mut().flat_map(|s| &mut s.path) {
                l.id = 0;
                l.guid = out.renew(l.guid);
            }
            for l in c.all_lines_mut() {
                l.id = 0;
                l.guid = out.renew(l.guid);
            }
            out.forms.push(c);
        }
        // A path follows the copies of what it follows, those listed after it too; the originals where they aren't copied.
        let guids = std::mem::take(&mut out.guids);
        for s in out.forms.iter_mut().filter_map(|f| f.sweep.as_mut()) {
            s.rename_followed(&|g| guids.get(&g).copied().unwrap_or(g));
        }
        out.guids = guids;
        out.carry_cuts(&self.forms, &copying.forms);
        out.carry_paint(self, &copying.forms, None);
        for &i in &copying.symbols {
            let Some(s) = self.symbols.get(i) else { continue };
            let guid = out.renew(s.guid);
            let mut copy = Symbol { id: 0, pinned: false, guid, host: out.host(s.host), ..s.clone() };
            // A region's sketch lines new too, so a dimension to one of them follows the copy.
            for l in copy.fill.iter_mut().flat_map(|f| &mut f.sketch) {
                (l.id, l.guid) = (0, out.renew(l.guid));
            }
            out.symbols.push(copy);
        }
        // A group all of whose symbols are copied: another of its name, of the copies. One of 3D parts has its name alone, so
        // its copies are plain parts.
        for g in self.groups.iter().filter(|g| !g.solid()) {
            let mapped: Option<Vec<Guid>> = g.symbols.iter().map(|s| out.guids.get(s).copied()).collect();
            if let Some(symbols) = mapped {
                out.groups.push(crate::family::groups::Group { guid: Guid::new(), name: g.name.clone(), symbols, ..Default::default() });
            }
        }
        for &i in &copying.connectors {
            let Some(c) = self.connectors.get(i) else { continue };
            out.connectors.push(Connector { id: 0, pinned: false, guid: if c.guid.is_nil() { c.guid } else { Guid::new() }, ..c.clone() });
        }
        for &i in &copying.nested {
            let Some(n) = self.nested_instances.get(i) else { continue };
            let host = out.host(n.host);
            out.nested.push(NestedInstance {
                id: 0,
                pinned: false,
                guid: if n.guid.is_nil() { n.guid } else { Guid::new() },
                host,
                ..n.clone()
            });
        }
        let reporting = |l: &str| self.reporting(l);
        for (k, d) in self.dimensions.iter().enumerate() {
            let selected = copying.dimensions.contains(&d.guid);
            if !(selected || d.constrains(&reporting)) {
                continue;
            }
            let Some(refs) = d.refs.iter().map(|r| out.reference(self, *r)).collect::<Option<Vec<_>>>() else { continue };
            let guid = Guid::new();
            if selected {
                out.selected.push(guid);
            }
            // A reporting parameter is what one dimension measures: the copy measures without it.
            let label = d.label.clone().filter(|l| !reporting(l));
            out.dimensions.push(FamilyDimension { id: 0, pinned: false, guid, refs, label, ..d.clone() });
            out.dimensions_of.push(k);
        }
        Ok(out)
    }
}
