//! Pictures as parameters' values ([`ParameterKind::Image`]): a photo of each element, or of each type, which a schedule's
//! column shows. A value is `{"picture": id}`, a picture of the project's ([`Model::images`]), so what follows the names an
//! element holds of the library (a file, a copy into another project, what uses a picture) finds it without knowing the
//! parameter. Schedules sort, filter and export it by the picture's name.

use std::collections::BTreeSet;

use bimcraft_i18n::msg;
use serde_json::{Map, Value, json};

use crate::commands::{bad, only, string};
use crate::engine::Session;
use crate::library::Kind;
use crate::model::{Element, Id, MAX_TEXT, Model, PARAMETER_CATEGORIES, ParameterKind, ProjectParameter, Schedule, Scope};
use crate::schedule::{Field, Kind as Shown, Table};
use crate::texture::{self, Picture};

type R = Result<Value, String>;

const KEY: &str = "picture";

/// The categories whose values are kept where a picture isn't followed: a material's, and a railing's parts'.
pub(crate) const NONE_OF: [&str; 5] = ["material", "railingrail", "railingpost", "railingbaluster", "railingpanel"];

/// The value that is picture `id`.
pub fn value(id: &str) -> Value {
    json!({KEY: id})
}

/// The picture value `v` is; none for anything else.
pub fn id_of(v: &Value) -> Option<&str> {
    v.as_object().filter(|o| o.len() == 1)?.get(KEY)?.as_str()
}

/// [`id_of`], to put another in its place.
pub(crate) fn id_mut(v: &mut Value) -> Option<&mut String> {
    match v.as_object_mut().filter(|o| o.len() == 1)?.get_mut(KEY)? {
        Value::String(id) => Some(id),
        _ => None,
    }
}

/// Whether `v`, a value `p` holds, is a picture the project has; true for a parameter of another kind.
pub(crate) fn there(m: &Model, p: &ProjectParameter, v: &Value) -> bool {
    p.kind != ParameterKind::Image || id_of(v).is_some_and(|id| m.images.contains_key(id))
}

/// The name value `v`'s picture has: what sorts, filters and exports it.
pub fn name<'a>(m: &'a Model, v: &Value) -> Option<&'a str> {
    m.images.get(id_of(v)?).map(|p| p.name())
}

/// The picture field `field` shows for a row of elements `ids`, and its id: the one they all have.
pub fn of_row<'a>(m: &'a Model, ids: &[Id], field: &str) -> Option<(&'a str, &'a Picture)> {
    let p = m.parameters.get(field).filter(|p| p.kind == ParameterKind::Image)?;
    let mut of = ids.iter().map(|id| {
        let e = m.elements.get(*id).filter(|e| p.categories.iter().any(|c| c == e.category()))?;
        id_of(crate::parameters::value_of(m, e, field, p)?)
    });
    let first = of.next()??;
    if !of.all(|id| id == Some(first)) {
        return None;
    }
    m.images.get_key_value(first).map(|(id, picture)| (id.as_str(), picture))
}

/// The photos table `t` shows, each with its row and column: what a workbook of it holds beside their names.
pub fn in_table(m: &Model, t: &Table) -> Vec<((usize, usize), Picture)> {
    let columns: Vec<(usize, &str)> =
        t.columns.iter().enumerate().filter(|(_, c)| c.kind == Shown::Image).map(|(i, c)| (i, c.field.as_str())).collect();
    let rows = t.ids.iter().enumerate().take(if columns.is_empty() { 0 } else { t.rows.len() });
    rows.flat_map(|(r, ids)| columns.iter().filter_map(move |(c, field)| Some(((r, *c), of_row(m, ids, field)?.1.clone())))).collect()
}

/// `name` as a picture is called: one line, no longer than a name is; `Photo` for none.
fn called(name: &str) -> String {
    let one: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_TEXT).collect();
    if one.is_empty() { "Photo".into() } else { one }
}

/// The picture file `bytes` taken into the project as `name`: its id. One the project has already is that one, by its name.
fn put(m: &mut Model, name: &str, bytes: &[u8]) -> Result<String, String> {
    put_within(m, name, bytes, texture::MAX_SIDE)
}

/// The picture file `bytes` taken into the project as `name`, at most `side` px a side: its id. One the project has already is
/// that one, by its name.
pub(crate) fn put_within(m: &mut Model, name: &str, bytes: &[u8], side: usize) -> Result<String, String> {
    // Named as no other is, since a name is how one is typed, copied and read back from a spreadsheet.
    let name = called(name);
    let taken = |n: &str| m.images.values().any(|p| p.name() == n);
    let free = if taken(&name) { (2..).map(|n| format!("{name} {n}")).find(|n| !taken(n)).unwrap_or_default() } else { name };
    let picture = Picture::import_at(&free, bytes, side)?;
    let id = picture.id();
    if !m.images.contains_key(&id) {
        if m.images.len() >= texture::MAX_IMAGES {
            return Err(format!("the project holds {} pictures already; take one away first", m.images.len()));
        }
        m.images.insert(id.clone(), picture);
    }
    Ok(id)
}

/// The picture file `bytes`, called `name`, as a command takes it.
pub fn given(name: &str, bytes: &[u8]) -> Value {
    json!({"name": called(name), "png": crate::commands::base64(bytes)})
}

/// The picture file at `path`, called by its file's name, as a command takes it: what a front end's Load Photo gives.
pub fn given_file(path: &std::path::Path) -> Result<Value, String> {
    let at = |e: std::io::Error| format!("{}: {e}", path.display());
    let size = std::fs::metadata(path).map_err(at)?.len();
    if size > texture::MAX_BYTES as u64 {
        return Err(format!("{} is {size} bytes; a picture's file is up to {}", path.display(), texture::MAX_BYTES));
    }
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(given(&stem, &std::fs::read(path).map_err(at)?))
}

/// The picture file at `path` as `image` takes it in `data`, with its `name`, and its size, px: what a front end gives for a
/// file dropped on a view. Its bytes and not its path, since a Co-Work guest's file isn't on the host's machine.
pub fn placed_file(path: &std::path::Path) -> Result<(Value, (usize, usize)), String> {
    let at = |e: String| format!("{}: {e}", path.display());
    let size = std::fs::metadata(path).map_err(|e| at(e.to_string()))?.len();
    if size > texture::MAX_BYTES as u64 {
        return Err(format!("{} is {size} bytes; a picture's file is up to {}", path.display(), texture::MAX_BYTES));
    }
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|e| at(e.to_string()))?;
    let picture = Picture::import_at(&stem, &bytes, texture::MAX_PLACED_SIDE).map_err(at)?;
    Ok((json!({"name": called(&stem), "data": crate::commands::base64(picture.file())}), picture.size()))
}

/// A picture copied from another program, `w` by `h` px of straight RGBA, called `name`, as a command takes it.
pub fn given_pixels(name: &str, w: usize, h: usize, rgba: &[u8]) -> Result<Value, String> {
    texture::jpeg_of(w, h, rgba, texture::MAX_SIDE).map(|file| given(name, &file))
}

/// A picture copied from another program, `w` by `h` px of straight RGBA, as `image` takes it in `data`: its file as base64. A
/// PNG, so a drawing or a table stays sharp, or a JPEG where that would be larger than [`LARGE`].
pub fn placed_pixels(w: usize, h: usize, rgba: &[u8]) -> Result<String, String> {
    texture::file_of(w, h, rgba, texture::MAX_PLACED_SIDE, LARGE).map(|file| crate::commands::base64(&file))
}

/// A pixel of a screen on paper, mm: 96 to the inch. How large a picture pasted from a screen stands.
pub const SCREEN_PX: f64 = 25.4 / 96.0;

/// The largest PNG a pasted picture is kept as, bytes.
const LARGE: usize = 2 << 20;

/// The names of the pictures parameter `p`, called `name`, holds: what one of its cells may be given again.
pub(crate) fn names(m: &Model, name: &str, p: &ProjectParameter) -> Vec<String> {
    let own = m.elements.values().filter(|e| p.categories.iter().any(|c| c == e.category())).filter_map(|e| e.params()?.get(name));
    let named: BTreeSet<&str> = own.chain(p.type_values.values()).filter_map(|v| self::name(m, v)).collect();
    named.into_iter().map(String::from).collect()
}

/// Value `v` as it is told where only words fit: a picture's name in place of the picture, anything else as it is.
pub fn told(m: &Model, v: Value) -> Value {
    if id_of(&v).is_some() { name(m, &v).map_or(Value::Null, |n| json!(n)) } else { v }
}

/// The commands that give schedule `sc` a column of photos, its field number `at`: of a photo parameter its category has that it
/// doesn't show yet, or of a new one, a photo for each type where its elements have types, else for each of them. None where
/// its elements can hold none.
pub fn column(m: &Model, sc: &Schedule, at: usize) -> Option<Vec<(&'static str, Value)>> {
    let category = sc.category();
    if sc.takeoff.is_some() || !PARAMETER_CATEGORIES.contains(&category.as_str()) || NONE_OF.contains(&category.as_str()) {
        return None;
    }
    let mut fields = crate::schedule::fields_of(sc);
    let shown = |n: &str| fields.iter().any(|f| f.name == n);
    let own =
        |(n, p): &(&String, &ProjectParameter)| p.kind == ParameterKind::Image && p.categories.contains(&category) && !shown(n.as_str());
    let mut commands = Vec::new();
    let name = match m.parameters.iter().find(own) {
        Some((n, _)) => n.clone(),
        None => {
            let word = m.language.word(msg!("Photo"));
            let there: BTreeSet<String> = crate::schedule::fields(m, &category).into_iter().map(|(n, _)| n).collect();
            let free = |n: &String| !m.parameters.contains_key(n) && !there.contains(n);
            let name = std::iter::once(word.to_string()).chain((2..).map(|n| format!("{word} {n}"))).find(free)?;
            // A room or a sheet is its own: two of one type look nothing alike.
            let each = crate::parameters::TYPELESS.contains(&category.as_str()) || matches!(category.as_str(), "room" | "sheet");
            let scope = if each { Scope::Instance } else { Scope::Type };
            commands.push(("parameter", json!({"name": name, "kind": ParameterKind::Image, "scope": scope, "categories": [category]})));
            name
        }
    };
    fields.insert(at.min(fields.len()), Field { name, ..Field::default() });
    commands.push(("schedule", json!({"name": sc.name, "fields": fields})));
    Some(commands)
}

/// What a command gives as a picture's value, as the model keeps it: `{picture: id}`, a picture's id or the name only one of
/// them has, or a file's bytes, `{name?, png: base64}` (a PNG, a JPEG or a WebP), which are taken into the project; null stays.
pub(crate) fn taken(m: &mut Model, v: &Value) -> Result<Value, String> {
    if v.is_null() || v.as_str().is_some_and(|t| t.trim().is_empty()) {
        return Ok(Value::Null);
    }
    if let Some(o) = v.as_object().filter(|o| o.contains_key("png")) {
        if let Some(k) = o.keys().find(|k| !matches!(k.as_str(), "name" | "png")) {
            return Err(format!("a picture's bytes are {{name?, png: base64}}; `{k}` isn't one of these"));
        }
        let text = |k: &str| o.get(k).and_then(Value::as_str);
        let bytes = text("png").and_then(texture::unbase64).ok_or("a picture's `png` is its file's bytes in base64")?;
        return put(m, text("name").unwrap_or_default(), &bytes).map(|id| value(&id));
    }
    let said = id_of(v).or(v.as_str()).ok_or("a picture is its id or its name, or a file's bytes, {name?, png: base64}")?.trim();
    named(m, said).map(value)
}

/// The id of the picture `said` is the id or the name of; why, where it is none's or more than one's.
pub(crate) fn named<'a>(m: &'a Model, said: &str) -> Result<&'a str, String> {
    if let Some((id, _)) = m.images.get_key_value(said) {
        return Ok(id);
    }
    let mut named = m.images.iter().filter(|(_, p)| p.name() == said).map(|(id, _)| id.as_str());
    match (named.next(), named.next()) {
        (Some(id), None) => Ok(id),
        (Some(_), Some(_)) => Err(format!("the project has more than one picture `{said}`; give the id of one")),
        _ => Err(format!("the project has no picture `{said}`; bring its file in with `picture`")),
    }
}

/// A command's `params` with what it gives as pictures taken in; none where it gives none that isn't as the model keeps it.
pub(crate) fn read(m: &mut Model, params: &Map<String, Value>) -> Result<Option<Map<String, Value>>, String> {
    let asked: Vec<&String> = params
        .iter()
        .filter(|(k, v)| !v.is_null() && id_of(v).is_none() && m.parameters.get(*k).is_some_and(|p| p.kind == ParameterKind::Image))
        .map(|(k, _)| k)
        .collect();
    if asked.is_empty() {
        return Ok(None);
    }
    let mut out = params.clone();
    for k in asked {
        if let Some(v) = out.get_mut(k) {
            *v = taken(m, v).map_err(|e| format!("`{k}`: {e}"))?;
        }
    }
    Ok(Some(out))
}

/// The pictures parameters hold.
pub(crate) fn held(m: &Model) -> BTreeSet<String> {
    let of_elements = m.elements.values().filter_map(crate::model::Element::params).flat_map(|p| p.values());
    let of_types = m.parameters.values().flat_map(|p| p.type_values.values());
    of_elements.chain(of_types).filter_map(id_of).map(String::from).collect()
}

/// The pictures placed in views.
fn placed(m: &Model) -> BTreeSet<String> {
    let images = m.rare("image").into_iter().filter_map(|id| m.elements.get(id));
    images.filter_map(|e| if let Element::Image(im) = e { Some(im.picture.clone()) } else { None }).collect()
}

/// The commands that write parameters' values, and those that take placed images away, after which [`tidy`] looks.
pub(crate) const WRITES: [&str; 6] = ["modify", "type_parameter", "schedule_edit", "schedule_import", "delete", "cut_to_clipboard"];

/// Takes the pictures parameters held and images placed `before` one of [`WRITES`], and those it brought in, out of the project
/// where nothing uses them now. One that was there, held by none and placed nowhere, is not the command's to take.
pub(crate) fn tidy(m: &mut Model, before: &Model) {
    let photos = m.parameters.values().any(|p| p.kind == ParameterKind::Image);
    let mut were = placed(before);
    if !photos && were.is_empty() {
        return;
    }
    let mut now = placed(m);
    if photos {
        were.extend(held(before));
        now.extend(held(m));
    }
    were.extend(m.images.keys().filter(|id| !before.images.contains_key(*id)).cloned());
    if were.iter().all(|id| now.contains(id) || !m.images.contains_key(id)) {
        return;
    }
    let used = m.library_uses();
    for id in were.iter().filter(|id| !used.contains_key(&(Kind::Picture, (*id).clone()))) {
        m.images.remove(id);
        m.pdfs.remove(id);
    }
}

/// The `picture` command.
pub(crate) fn picture(s: &mut Session, p: &Value) -> R {
    let c = "picture";
    only(c, p, &["path", "name"])?;
    let path = string(c, p, "path")?.filter(|t| !t.trim().is_empty()).ok_or_else(|| bad(c, "`path` is required: a picture's file"))?;
    let (bytes, stem) = crate::commands::picture_bytes(c, s, &path)?;
    let name = string(c, p, "name")?.filter(|n| !n.trim().is_empty()).unwrap_or(stem);
    let m = s.model_mut();
    let id = put(m, &name, &bytes).map_err(|e| bad(c, format!("{path}: {e}")))?;
    let (name, size) = m.images.get(&id).map(|p| (p.name().to_string(), p.size())).unwrap_or_default();
    Ok(json!({"picture": id, "name": name, "size": [size.0, size.1]}))
}
