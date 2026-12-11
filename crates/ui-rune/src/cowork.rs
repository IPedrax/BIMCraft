//! Co-Work in the window (COWORK-PLAN.md, [Co-Work](../../../docs/areas/cowork.md)), the parts that need no window: what the user keeps
//! (`Prefs`), the window's session (`Live`: `bimcraft_cowork::live`'s host or guest), what the Co-Work dialog holds (`State`), where a
//! Join goes (`address`), the colours of the others, and which view a presence names. The session is pumped from `ui::poll`
//! (`app/cowork.rs`); a guest's commands go through it from `App::exec`. A guest's project is the host's, kept read-only in this window
//! ([`GUEST`]), and stays so when the session ends, to save as a copy. After egui's `cowork.rs`; the nets are `bimcraft_cowork`'s.

use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use bimcraft_core::cowork::On;
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model};
use bimcraft_core::render::Rgb;
use bimcraft_cowork::live::{Hosting, Joined, Other};
use bimcraft_cowork::{Code, Found, MAX_NAME, PORT};
use rune::TextEdit;

use crate::lang::t;
use crate::views::ViewKind;

pub mod ai;
pub use ai::Lending;

/// What a guest's copy says when something would change it in this window: the host makes every change.
pub const GUEST: &str = "it is the host's project in a Co-Work session: the host makes every change, and a guest's go to the host";

/// How long what someone else changed stays lit, seconds, and how often this window says where it is, seconds.
pub const FLASH: f64 = 1.5;
pub const PRESENT_EVERY: f64 = 0.066;
/// How often the Join list asks the network who hosts, seconds, and how long it listens, milliseconds.
pub const LOOK_EVERY: f64 = 3.0;
pub const LISTEN_MS: u64 = 800;

/// What the user keeps for Co-Work. (egui keeps it in `settings.json`; this window keeps it for the run, and the Co-Work dialog sets it.)
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// The name the others see.
    pub name: String,
    /// Where a host listens: 0.0.0.0, every address of this machine's, unless the user says otherwise.
    pub addr: String,
    pub port: u16,
    /// Whether a host answers "who hosts?" on the LAN.
    pub visible: bool,
    /// Whether guests may edit, or only look.
    pub edit: bool,
    /// Whether someone without the code may ask to join.
    pub knocks: bool,
    /// Whether the host's AI key answers guests who have none, and whether, as a guest, this window's key answers others who have none.
    pub lend_key: bool,
    pub lending: Lending,
}

impl Default for Prefs {
    fn default() -> Self {
        let name = ["USER", "USERNAME"].iter().find_map(|v| std::env::var(v).ok()).unwrap_or_default();
        Prefs {
            name: name.chars().take(MAX_NAME).collect(),
            addr: "0.0.0.0".into(),
            port: PORT,
            visible: true,
            edit: true,
            knocks: true,
            lend_key: true,
            lending: Lending::Ask,
        }
    }
}

/// The window's session, when it is in one.
pub enum Live {
    Host(Hosting),
    Guest(Joined),
}

/// What a join under way will say: the guest's session and the host's project, or why not.
pub type Joining = Receiver<Result<(Joined, Model), String>>;

/// Where this window is as the others last saw it, and what following shows (a view, a plan's middle and scale).
pub type Shown = (ViewKind, Option<(f64, f64, f64)>);

/// What the Co-Work dialog holds, and what a session under way keeps beside it: the boxes, the hosts found, the join and the knock being
/// waited on, who knocks, who is followed. None of it is the dialog's alone, so closing the dialog drops none of it.
pub struct State {
    pub live: Option<Live>,
    pub prefs: Prefs,
    /// The shared AI chat: what the host sent, what a lent key is asked and answers (`cowork/ai.rs`).
    pub ai: ai::Ai,
    /// What the session's threads call when something has come in for the window (the window gives it, `AppSpec::setup`).
    pub waker: bimcraft_cowork::Wake,
    pub name: TextEdit,
    pub code: TextEdit,
    pub address: TextEdit,
    pub error: Option<String>,
    /// The hosts that answered last, and the asking under way, when it began (seconds); discovery is off until the window turns it on.
    pub found: Vec<Found>,
    pub discover: bool,
    pub looking: Option<Receiver<Vec<Found>>>,
    pub looked: Option<f64>,
    /// A join under way, and the digits a knock shows once the host's window has them too.
    pub joining: Option<Joining>,
    pub digits: Option<Receiver<String>>,
    pub shown: Option<String>,
    /// Those who knock, by number, with their name and the digits to compare.
    pub knocks: Vec<(u32, String, String)>,
    /// Where the session moved to, and whether the window closes once it has handed the session over.
    pub moving: Option<(String, SocketAddr, Code)>,
    /// What someone else changed, lit for a moment: when (seconds), in whose colour, which elements.
    pub flashes: Vec<(f64, usize, Vec<Id>)>,
    /// Whose view is followed, and what that showed when this window last set it (a change by the user ends it).
    pub following: Option<u32>,
    pub followed: Option<Shown>,
    /// The pointer over a drawing, by the view's id: a plan's model point, a section's or a sheet's own.
    pub pointer: Option<(Id, P2)>,
    /// How many steps the project had when it came into the window: more than that is a change joining would put aside.
    pub baseline: usize,
    /// What the others have selected or just changed, as the pictures made on threads were last asked to tint it.
    pub tinted: Vec<(Id, Rgb)>,
    /// When this window last said where it is, and what it said (nothing is sent twice).
    pub sent: Option<f64>,
    pub said: Option<bimcraft_core::cowork::Presence>,
}

impl Default for State {
    fn default() -> Self {
        let prefs = Prefs::default();
        State {
            name: TextEdit::new(prefs.name.clone()),
            live: None,
            prefs,
            ai: ai::Ai::default(),
            waker: Arc::new(|| {}),
            code: TextEdit::default(),
            address: TextEdit::default(),
            error: None,
            found: Vec::new(),
            discover: false,
            looking: None,
            looked: None,
            joining: None,
            digits: None,
            shown: None,
            knocks: Vec::new(),
            moving: None,
            flashes: Vec::new(),
            following: None,
            followed: None,
            pointer: None,
            tinted: Vec::new(),
            baseline: 0,
            sent: None,
            said: None,
        }
    }
}

/// Where to join, as far as the window can tell at once: an address typed (a port after it, or the session port), or on the LAN the host
/// whose tag is the code's. None for a name, which the join thread looks up: a name server may take its time.
pub fn address(typed: &str, code: &Code, found: &[Found]) -> Result<Option<SocketAddr>, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return found
            .iter()
            .find(|f| f.tag == code.tag())
            .map(|f| Some(f.addr))
            .ok_or_else(|| t("No host on this network has that code: type the host's address too").to_string());
    }
    if let Ok(a) = typed.parse::<SocketAddr>() {
        return Ok(Some(a));
    }
    Ok(typed.parse::<IpAddr>().ok().map(|ip| SocketAddr::new(ip, PORT)))
}

/// `name` looked up, with a port after a colon or the session port.
pub fn look_up(name: &str) -> Option<SocketAddr> {
    name.to_socket_addrs().or_else(|_| (name, PORT).to_socket_addrs()).ok().and_then(|mut a| a.next())
}

/// The colours of the others, nine distinct ones by their number in the session (the host's first), none the hover's blue.
const COLOURS: [Rgb; 9] = [
    Rgb(230, 126, 34),
    Rgb(39, 174, 96),
    Rgb(142, 68, 173),
    Rgb(214, 51, 132),
    Rgb(22, 160, 133),
    Rgb(192, 57, 43),
    Rgb(160, 104, 57),
    Rgb(128, 128, 0),
    Rgb(52, 73, 94),
];

pub fn colour(n: usize) -> Rgb {
    COLOURS[n % COLOURS.len()]
}

/// The people of a session as this window sees them: none outside one.
pub fn others_of(live: &Option<Live>) -> Option<&BTreeMap<u32, Other>> {
    match live {
        Some(Live::Host(h)) => Some(h.others()),
        Some(Live::Guest(j)) => Some(j.others()),
        None => None,
    }
}

/// The view on screen as a presence names it: its kind and the GUID of its level, section, sheet or schedule. A standard schedule has no
/// element, so it names none.
pub fn on_screen(m: &Model, view: ViewKind) -> Option<On> {
    let (kind, id) = match view {
        ViewKind::Plan(id) => ("plan", Some(id)),
        ViewKind::Ceiling(id) => ("ceiling", Some(id)),
        ViewKind::View3D(v) => ("3d", v.or_else(|| m.default_3d())),
        ViewKind::Section(id) => ("section", Some(id)),
        ViewKind::Sheet(id) => ("sheet", Some(id)),
        ViewKind::Table(id) => ("schedule", Some(id)),
        ViewKind::Schedule(_) | ViewKind::Nothing => return None,
    };
    Some(On { kind: kind.into(), of: id.and_then(|id| m.elements.guid(id)) })
}

/// The view a presence names, in this window's project: none for a kind this window has not, or an element it has no longer.
pub fn view_of(m: &Model, on: &On) -> Option<ViewKind> {
    let id = on.of.and_then(|g| m.elements.id(g));
    Some(match (on.kind.as_str(), id) {
        ("plan", Some(id)) => ViewKind::Plan(id),
        ("ceiling", Some(id)) => ViewKind::Ceiling(id),
        ("3d", id) => ViewKind::View3D(id.filter(|id| matches!(m.elements.get(*id), Some(Element::View3D(_))))),
        ("section", Some(id)) => ViewKind::Section(id),
        ("sheet", Some(id)) => ViewKind::Sheet(id),
        ("schedule", Some(id)) => ViewKind::Table(id),
        _ => return None,
    })
}

/// What the others have on the view shown: their pointers (name, colour, where) and the elements lit in each one's colour (what they
/// have selected, or just changed).
#[derive(Debug, Default, PartialEq)]
pub struct Marks {
    pub pointers: Vec<(String, usize, P2)>,
    pub lit: HashMap<Id, usize>,
}

/// The marks for the view named `here`: every person's selection, the pointers of those on it, and what was changed lately.
pub fn marks(others: &BTreeMap<u32, Other>, m: &Model, here: &On, flashes: &[(f64, usize, Vec<Id>)]) -> Marks {
    let mut marks = Marks::default();
    for o in others.values() {
        marks.lit.extend(o.presence.selection.iter().filter_map(|g| m.elements.id(*g)).map(|id| (id, o.colour)));
        if let Some(q) = o.presence.cursor.filter(|_| o.presence.view.as_ref() == Some(here)) {
            marks.pointers.push((o.name.clone(), o.colour, q));
        }
    }
    for (_, c, ids) in flashes {
        marks.lit.extend(ids.iter().map(|id| (*id, *c)));
    }
    marks
}

#[cfg(test)]
mod tests;
