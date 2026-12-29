//! Rooms not placed yet: a building's programme, written in the room schedule before there are walls to put it in. An
//! unplaced room has a number, a name, a type and its parameters' values, and no place: it is on no level, bounds nothing, is
//! drawn nowhere and has no area. Placed (`room {place}`), it is the same element, its id and its GUID kept, so what a
//! schedule, a snapshot or a spreadsheet says of it stays its.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::{Numbering, bad, flag, ids_param, only};
use crate::engine::Session;
use crate::ids::Id;
use crate::model::{Element, MAX_TEXT, Model, ROOM_TYPE, Room};

type R = Result<Value, String>;

/// The most rooms one command adds.
pub const MAX_ADDED: usize = 2_000;

/// A room with no place yet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnplacedRoom {
    /// Its room type.
    #[serde(rename = "type")]
    pub type_name: String,
    pub name: String,
    pub number: String,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
}

impl UnplacedRoom {
    /// What [`Model::check`] asks of it.
    pub(crate) fn check(&self, m: &Model, who: &str) -> Result<(), String> {
        for (what, t) in [("name", &self.name), ("number", &self.number)] {
            if t.chars().count() > MAX_TEXT {
                return Err(format!("{who}: its {what} holds up to {MAX_TEXT} characters"));
            }
        }
        if !m.types.room.contains_key(&self.type_name) {
            return Err(format!("{who}: there is no room type `{}`", self.type_name));
        }
        Ok(())
    }
}

/// A room's number, placed or not.
pub(crate) fn number(e: &Element) -> Option<&str> {
    match e {
        Element::Room(r) => Some(&r.number),
        Element::UnplacedRoom(r) => Some(&r.number),
        _ => None,
    }
}

/// The unplaced rooms, by number as people sort them.
pub fn all(m: &Model) -> Vec<(Id, &UnplacedRoom)> {
    let mut out: Vec<(Id, &UnplacedRoom)> =
        m.elements.iter().filter_map(|(id, e)| if let Element::UnplacedRoom(r) = e { Some((*id, r)) } else { None }).collect();
    out.sort_by(|(a, x), (b, y)| crate::schedule::natural_text(&x.number, &y.number).then(a.cmp(b)));
    out
}

/// One room as `room_add` takes it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Added {
    #[serde(default)]
    number: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, rename = "type")]
    type_name: Option<String>,
    #[serde(default)]
    params: BTreeMap<String, Value>,
}

/// The `room_add` command: rooms of the programme, not placed yet.
pub(crate) fn add(s: &mut Session, p: &Value) -> R {
    let c = "room_add";
    only(c, p, &["rooms"])?;
    let rooms = p.get("rooms").cloned().ok_or_else(|| bad(c, "`rooms` is a list of {number?, name?, type?, params?}"))?;
    let rooms: Vec<Added> = serde_json::from_value(rooms).map_err(|e| bad(c, format!("`rooms`: {e}")))?;
    if rooms.is_empty() || rooms.len() > MAX_ADDED {
        return Err(bad(c, format!("`rooms` holds 1 to {MAX_ADDED} rooms, not {}", rooms.len())));
    }
    let word = s.model.language.word("Room").to_string();
    let m = s.model_mut();
    // Numbers given are taken before the rest are counted on.
    let given: Vec<String> = rooms.iter().filter_map(|r| r.number.clone()).collect();
    let mut numbers = Numbering::new(m.elements.values().filter_map(number).chain(given.iter().map(String::as_str)));
    let mut made = Vec::new();
    for r in rooms {
        let number = r.number.unwrap_or_else(|| numbers.next());
        let room = UnplacedRoom {
            type_name: r.type_name.unwrap_or_else(|| ROOM_TYPE.into()),
            name: r.name.unwrap_or_else(|| word.clone()),
            number: number.clone(),
            params: r.params,
        };
        let id = m.insert(Element::UnplacedRoom(room));
        made.push(json!({"id": id, "number": number}));
    }
    let ids: Vec<Value> = made.iter().map(|r| r["id"].clone()).collect();
    Ok(json!({"ids": ids, "rooms": made}))
}

/// Unplaced room `id` as the room `placed` stands: its number, name, type and values, for `room {place}`.
pub(crate) fn placing(m: &Model, id: Id, mut placed: Room) -> Result<Room, String> {
    match m.elements.get(id) {
        Some(Element::UnplacedRoom(r)) => {
            (placed.type_name, placed.name, placed.number) = (r.type_name.clone(), r.name.clone(), r.number.clone());
            placed.params = r.params.clone();
            Ok(placed)
        }
        Some(Element::Room(r)) => Err(format!("room {} {} is placed already: `move` it, or `room_unplace` it first", r.number, r.name)),
        _ => Err(format!("{id} isn't an unplaced room; `room_add` makes one")),
    }
}

/// The `room_unplace` command: rooms taken off their plans and kept in the schedule. Their tags go, and the floor and the
/// ceiling made for them, unless those are kept.
pub(crate) fn unplace(s: &mut Session, p: &Value) -> R {
    let c = "room_unplace";
    only(c, p, &["ids", "id", "keep_finishes"])?;
    let keep = flag(c, p, "keep_finishes")?;
    let ids = ids_param(c, &s.model, p)?;
    let mut going = Vec::new();
    for &id in &ids {
        let m = &s.model;
        let Some(Element::Room(r)) = m.elements.get(id) else { return Err(bad(c, format!("{id} isn't a placed room"))) };
        if m.is_pinned(id) {
            return Err(bad(c, format!("room {} is pinned: `unpin` it first", r.number)));
        }
        let guid = m.guid(id);
        for by in m.lookup().referrers(&guid) {
            match m.elements.get(by) {
                Some(Element::Tag(_)) => going.push(by),
                Some(e) => return Err(bad(c, format!("room {} is held by {} {by}: take it out of that first", r.number, e.category()))),
                None => {}
            }
        }
        if !keep {
            going.extend([r.floor, r.ceiling].into_iter().filter_map(|f| m.elements.id(f.connected()?)));
        }
    }
    going.sort_unstable();
    going.dedup();
    let m = s.model_mut();
    for &id in &ids {
        if let Some(e) = m.elements.get_mut(id)
            && let Element::Room(r) = e
        {
            *e = Element::UnplacedRoom(UnplacedRoom {
                type_name: std::mem::take(&mut r.type_name),
                name: std::mem::take(&mut r.name),
                number: std::mem::take(&mut r.number),
                params: std::mem::take(&mut r.params),
            });
        }
    }
    if !going.is_empty() {
        crate::commands::delete_ids(s, &going)?;
    }
    Ok(json!({"ids": ids, "deleted": going}))
}

/// Which unplaced room `room {place}` names: an id or a GUID, or a room's number where one unplaced room has it.
pub(crate) fn named(c: &str, m: &Model, p: &Value) -> Result<Option<Id>, String> {
    let Some(v) = p.get("place").filter(|v| !v.is_null()) else { return Ok(None) };
    if let Some(n) = v.as_str() {
        let same: Vec<Id> = all(m).into_iter().filter(|(_, r)| r.number == n.trim()).map(|(id, _)| id).collect();
        match same[..] {
            [id] => return Ok(Some(id)),
            [] => {}
            _ => return Err(bad(c, format!("{} unplaced rooms are numbered `{n}`: say which by id", same.len()))),
        }
    }
    crate::commands::element_id(c, m, v).map(Some)
}
