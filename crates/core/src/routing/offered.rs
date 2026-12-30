//! The connectors a placed component offers a run: where each is, which way it faces and its water or air goes, what is on it,
//! and the tool that draws from it. What a view marks on a component selected alone and a pipe is drawn out of.
//!
//! The area: `docs/areas/routing.md` ("Connectors of a component").

use super::ports::End;
use super::{Carrier, Size, tools};
use crate::family::{Domain, Flow};
use crate::irrigation::boxes;
use crate::model::{Element, Id, Model, TOL};
use crate::view3d::P3;

/// A connector of a carrier on a placed component.
#[derive(Clone, Debug, PartialEq)]
pub struct Offered {
    pub id: Id,
    /// Its place in the family's list.
    pub index: usize,
    /// The connector's own name; none given, what its flow makes it.
    pub name: String,
    /// The slot of the valve box this is the outlet of, and its zone's name.
    pub slot: Option<(usize, String)>,
    pub carrier: Carrier,
    pub domain: Option<Domain>,
    pub flow: Flow,
    pub at: P3,
    /// The way out of the component, a unit vector.
    pub dir: P3,
    pub size: Option<Size>,
    /// Whether a run or another component is joined to it.
    pub joined: bool,
}

impl Offered {
    /// The category of the runs drawn from it: an irrigation pipe from irrigation's, else its carrier's own.
    pub fn category(&self) -> &'static str {
        if self.carrier == Carrier::Pipe && self.domain == Some(Domain::Irrigation) {
            crate::irrigation::PIPE
        } else {
            self.carrier.category()
        }
    }

    /// The type a run from it is of, where a type of its category says it is for its domain ([`tools::type_for`]); none, the
    /// tool's own.
    pub fn type_name(&self, m: &Model) -> Option<String> {
        if self.category() == crate::irrigation::PIPE { None } else { tools::type_for(m, self.carrier, self.domain.map(Domain::word)) }
    }
}

/// The connectors component `id` offers, in its family's order; a valve box's, its inlet and then the outlet of the valve in each
/// slot. The inlet of a valve in a box is the manifold's and isn't among them; a fitting's joints are its runs'.
pub fn offered(m: &Model, id: Id) -> Vec<Offered> {
    let Some(Element::Component(c)) = m.elements.get(id) else { return Vec::new() };
    if c.fitting.is_some() {
        return Vec::new();
    }
    let feet = std::cell::OnceCell::new();
    let mut out = own(m, id, None, &feet);
    let mut inside: Vec<(usize, Id)> =
        boxes::valves_in(m, id).into_iter().filter_map(|v| boxes::seat(m, v).filter(|s| s.id == id).map(|s| (s.number, v))).collect();
    inside.sort_unstable();
    for (number, v) in inside {
        out.extend(own(m, v, Some(number), &feet));
    }
    out
}

type Feet = std::cell::OnceCell<std::collections::HashMap<(Id, usize), P3>>;

fn own(m: &Model, id: Id, slot: Option<usize>, feet: &Feet) -> Vec<Offered> {
    let Some(Element::Component(c)) = m.elements.get(id) else { return Vec::new() };
    let made = m.component_connectors(c);
    let boxed = slot.or_else(|| boxes::seat(m, id).map(|s| s.number));
    let ports = m.ports();
    let of = |(index, (k, at, dir)): (usize, crate::family::PlacedConnector)| {
        let (carrier, at) = (k.kind.carrier()?, at?);
        if boxed.is_some() && k.flow == Flow::In {
            return None;
        }
        let another = |p: &super::ports::Port| {
            p.carrier == carrier
                && (0..3).all(|i| (p.at[i] - at[i]).abs() <= TOL)
                && !(p.id == id && matches!(p.end, End::Connector(i) if usize::from(i) == index))
        };
        let joined = ports.near(at).iter().any(another)
            || (carrier == Carrier::Pipe && feet.get_or_init(|| crate::irrigation::stands::feet(m)).contains_key(&(id, index)));
        let name = match (k.name.trim(), k.flow) {
            ("", Flow::In) => "Inlet".to_string(),
            ("", Flow::Out) => "Outlet".to_string(),
            ("", _) => "Connector".to_string(),
            (own, _) => own.to_string(),
        };
        let slot = boxed.map(|n| (n, crate::irrigation::zones::zone_name(m, id)));
        let size = match (k.size, k.width.zip(k.depth)) {
            (Some(dn), _) if dn > 0.0 => Some(Size::Round { dn }),
            (_, Some((width, depth))) if width > 0.0 && depth > 0.0 => Some(Size::Rect { width, depth }),
            _ => None,
        };
        Some(Offered {
            id,
            index,
            name,
            slot,
            carrier,
            domain: k.domain,
            flow: k.flow,
            at,
            dir: dir.unwrap_or([0.0, 0.0, 1.0]),
            size,
            joined,
        })
    };
    made.into_iter().enumerate().filter_map(of).collect()
}

/// Whether a run of `category` that ends at `at` must be there, height and all, to be joined: on a connector, but one of what an
/// irrigation pipe need only run under or over ([`crate::irrigation::stands`]).
pub fn exact(m: &Model, at: P3) -> bool {
    m.ports().near(at).iter().any(|p| {
        (0..3).all(|i| (p.at[i] - at[i]).abs() <= TOL)
            && match m.elements.get(p.id) {
                Some(Element::Component(c)) => !m.families.get(&c.family).is_some_and(crate::irrigation::stands::stands),
                _ => true,
            }
    })
}
