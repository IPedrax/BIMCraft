//! Release-mode performance probe. Private inputs and outputs should stay in test_model/.
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

use bimcraft_core::{engine::Session, model::Element, render, view3d};
use serde_json::{Value, json};

fn timed<T>(report: &mut Value, name: &str, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    eprintln!("measuring {name}");
    let start = Instant::now();
    let result = f();
    report["ms"][name] = json!(start.elapsed().as_secs_f64() * 1000.0);
    result
}

/// The process's resident memory and its peak, MB (Linux; none elsewhere).
fn memory() -> Option<(f64, f64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let field =
        |name: &str| status.lines().find(|l| l.starts_with(name))?.split_whitespace().nth(1)?.parse::<f64>().ok().map(|kb| kb / 1024.0);
    Some((field("VmRSS:")?, field("VmHWM:")?))
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut input = None;
    let mut output = None;
    let mut report_path = None;
    let mut imported = None;
    let mut storeys = None;
    let mut repeats = 5usize;
    let mut fixture = "highrise".to_string();
    let mut skip: Vec<String> = Vec::new();
    let mut room_sample = 200usize;
    let mut annotation = false;
    let mut sheets = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = args.next().ok_or_else(|| format!("{arg} needs a value"))?;
        match arg.as_str() {
            "--input" => input = Some(value),
            "--output" => output = Some(value),
            "--report" => report_path = Some(value),
            "--storeys" => storeys = Some(value.parse::<u32>().map_err(|e| format!("storeys: {e}"))?),
            "--fixture" => fixture = value.clone(),
            // Steps to leave out, by name (inspect, rooms, snap, after_edit, commands, plan, scene, sections, ifc, reopen): what doesn't finish at a size.
            "--skip" => skip = value.split(',').map(str::to_string).collect(),
            "--rooms" => room_sample = value.parse().map_err(|e| format!("rooms: {e}"))?,
            // The tower with its plans detailed: about 2,000 2D elements a storey.
            "--annotation" => annotation = value.parse().map_err(|e| format!("annotation: {e}"))?,
            // The tower's drawing set: four sheets a storey and the project's.
            "--sheets" => sheets = value.parse().map_err(|e| format!("sheets: {e}"))?,
            "--repeat" => repeats = value.parse().map_err(|e| format!("repeat: {e}"))?,
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    if !(1..=50).contains(&repeats) {
        return Err("repeat must be 1–50".into());
    }
    if !["highrise", "tower"].contains(&fixture.as_str()) {
        return Err(format!("--fixture is highrise or tower, not {fixture}"));
    }
    let skipped = |step: &str| skip.iter().any(|s| s == step);
    let fixture_name = if input.is_some() { "private".to_string() } else { format!("synthetic-{fixture}") };
    let mut report = json!({"version": env!("CARGO_PKG_VERSION"), "fixture": fixture_name, "skipped": skip,
        "logical_cpus": std::thread::available_parallelism().map_or(1, usize::from), "resolution": [1280, 720], "ms": {}});
    let mut s = Session::new();
    let result = (|| {
        timed(&mut report, "load", || {
            if let Some(path) = input {
                imported = Some(s.execute("open", &json!({"path": path}))?);
            } else {
                let storeys = storeys.unwrap_or(if fixture == "tower" { 100 } else { 20 });
                let params = if fixture == "tower" {
                    json!({"storeys": storeys, "annotation": annotation, "sheets": sheets})
                } else {
                    json!({"storeys": storeys})
                };
                s.execute(&fixture, &params)?;
            }
            Ok(())
        })?;
        if let Some(reply) = imported {
            report["import_skipped_notices"] = json!(reply["skipped"].as_array().map_or(0, Vec::len));
        }
        let mut counts = BTreeMap::new();
        for e in s.model.elements.values() {
            *counts.entry(e.category()).or_insert(0usize) += 1;
        }
        report["counts"] = json!(counts);
        report["elements"] = json!(s.model.elements.len());
        report["levels"] = json!(s.model.levels().len());
        if let Some((now, peak)) = memory() {
            report["memory_mb"] = json!({"after_load": now, "peak": peak});
        }
        timed(&mut report, "check", || s.model.check())?;
        if !skipped("rooms") {
            // Each room's boundary as the model finds it: a sample of the rooms, spread over the storeys, and what every
            // room would take at that rate (what `inspect`, schedules and IFC export ask for).
            let rooms: Vec<_> = s
                .model
                .elements
                .values()
                .filter_map(|e| match e {
                    Element::Room(r) => Some(r),
                    _ => None,
                })
                .collect();
            let step = (rooms.len() / room_sample.max(1)).max(1);
            let sample: Vec<_> = rooms.iter().step_by(step).take(room_sample).collect();
            let start = Instant::now();
            let enclosed = sample.iter().filter(|r| black_box(s.model.room_region(r)).is_some()).count();
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            let each = ms / sample.len().max(1) as f64;
            report["rooms"] = json!({"count": rooms.len(), "sampled": sample.len(), "enclosed": enclosed});
            report["ms"]["room_boundary_each"] = json!(each);
            report["ms"]["room_boundaries_all_estimated"] = json!(each * rooms.len() as f64);
        }
        if !skipped("inspect") {
            timed(&mut report, "inspect_command", || s.execute("inspect", &json!({})))?;
        }
        let editable = s.model.elements.iter().find(|(_, e)| e.column().is_some() || matches!(e, Element::Wall(_))).map(|(id, _)| *id);
        // A wall with doors in it, which walls are joined to: its doors slide, its joined walls stretch.
        let hosting = s.model.elements.values().find_map(|e| match e {
            Element::Door(o) => s.model.elements.id(o.host),
            _ => None,
        });
        // 2D: a detail line and a text note of the first plan.
        let first = |f: fn(&Element) -> bool| s.model.elements.iter().find(|(_, e)| f(e)).map(|(id, _)| *id);
        let line = first(|e| matches!(e, Element::DetailLine(_)));
        let note = first(|e| matches!(e, Element::Text(_)));
        for (name, id) in [("edit", editable), ("edit_wall", hosting), ("edit_line", line), ("edit_text", note)] {
            let Some(id) = id else { continue };
            let (mut edits, mut undos) = (Vec::new(), Vec::new());
            // A wall slides along itself, its doors with it: the walls joined to its ends stretch along their own lines,
            // so they stay parallel to the walls dimensions measure them with (moved across, the corner walls would turn).
            let by = match s.model.elements.get(id) {
                Some(Element::Wall(w)) => {
                    let d = (w.end - w.start).unit() * 10.0;
                    json!([d.0.round(), d.1.round()])
                }
                _ => json!([10, 10]),
            };
            for _ in 0..repeats {
                let start = Instant::now();
                s.execute("move", &json!({"ids": [id], "by": by}))?;
                edits.push(start.elapsed().as_secs_f64() * 1000.0);
                let start = Instant::now();
                s.execute("undo", &json!({}))?;
                undos.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            edits.sort_by(f64::total_cmp);
            undos.sort_by(f64::total_cmp);
            report["ms"][format!("{name}_median")] = json!(edits[edits.len() / 2]);
            report["ms"][format!("{name}_undo_median")] = json!(undos[undos.len() / 2]);
            report[format!("{name}_samples_ms")] = json!(edits);
        }
        // A new dimension across an office, by points on its walls (the first storey's), and its undo.
        if fixture == "tower" {
            let (mut made, mut undos) = (Vec::new(), Vec::new());
            for _ in 0..repeats {
                let start = Instant::now();
                s.execute("dimension", &json!({"refs": [[0, 2000], [3000, 2000], [6000, 2000]], "at": [1500, 1200]}))?;
                made.push(start.elapsed().as_secs_f64() * 1000.0);
                let start = Instant::now();
                s.execute("undo", &json!({}))?;
                undos.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            made.sort_by(f64::total_cmp);
            undos.sort_by(f64::total_cmp);
            report["ms"]["dimension_median"] = json!(made[made.len() / 2]);
            report["ms"]["dimension_undo_median"] = json!(undos[undos.len() / 2]);
        }
        // A point snapped near Level 1's walls, as the pointer moves while drawing: the first fills what the model keeps.
        if !skipped("snap") {
            let level = s.model.levels().first().map(|(id, _)| *id).ok_or("no levels")?;
            let (reach, snaps) = (bimcraft_core::snap::Reach { point: 300.0, line: 300.0 }, bimcraft_core::snap::Snaps::default());
            let mut times = Vec::new();
            for i in 0..repeats.max(5) * 4 {
                let p = bimcraft_core::geom::P2(3000.0 * (i % 10) as f64 + 50.0, 2050.0);
                let start = Instant::now();
                black_box(bimcraft_core::snap::snap(&s.model, level, p, reach, &[], false, &snaps));
                times.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            report["ms"]["snap_first"] = json!(times[0]);
            times.sort_by(f64::total_cmp);
            report["ms"]["snap_median"] = json!(times[times.len() / 2]);
        }
        // What the window waits for after an edit: the edited model's first plan, door schedule and rooms, each asked of a
        // model that has worked nothing out yet, as the frame after a command finds it.
        if !skipped("after_edit") {
            measure_after_edit(&mut report, &mut s, editable, repeats, skipped("plan"), skipped("inspect"))?;
        }
        // A range of commands on the first storey, each with its plan drawn again from the one before, undone.
        if !skipped("commands") && !skipped("plan") {
            measure_commands(&mut report, &mut s, repeats)?;
        }
        if sheets {
            measure_sheets(&mut report, &mut s, repeats, skipped("scene"))?;
        }
        let text = timed(&mut report, "native_serialize", || s.model.to_json())?;
        report["native_bytes"] = json!(text.len());
        if !skipped("reopen") {
            let reopened = timed(&mut report, "native_read", || bimcraft_core::model::Model::from_json(&text))?;
            if reopened.elements.len() != s.model.elements.len() {
                return Err("the project read back has another number of elements".into());
            }
        }
        // The views a section measures: the drawing set's, else made now.
        let sections = if skipped("sections") { Vec::new() } else { section_views(&mut s)? };
        for (name, id) in &sections {
            measure_section(&mut report, &s, name, *id)?;
            if !skipped("after_edit") {
                measure_section_after_edit(&mut report, &mut s, (name, *id), editable, repeats)?;
            }
        }
        let level = s.model.levels().first().map(|(id, _)| *id).ok_or("no levels")?;
        if skipped("plan") {
            return finish(&mut report, &s, output, text, None, None);
        }
        let d = timed(&mut report, "plan_fit_draw", || Ok(render::plan(&s.model, level, 1280, 720)))?;
        report["plan_primitives"] = json!(d.prims.len());
        timed(&mut report, "plan_redraw", || Ok(black_box(render::draw(&s.model, level, d.view))))?;
        let png = timed(&mut report, "plan_png", || render::png(&d))?;
        if skipped("scene") {
            return finish(&mut report, &s, output, text, Some(png), None);
        }
        let scene = timed(&mut report, "scene_build", || Ok(view3d::Scene::new(&s.model)))?;
        // The sections' pictures from the whole scene too: the same pixels as their own.
        for (name, id) in &sections {
            let view = render::section_fit(&s.model, *id, 1600, 1000);
            let whole = timed(&mut report, &format!("{name}_picture_from_whole_scene"), || {
                render::section_image(&s.model, &scene, *id, view, &[]).ok_or_else(|| format!("{name} has no picture"))
            })?;
            let same = report[format!("{name}_picture_hash")] == json!(hash(&mut whole.rgba.iter().copied()));
            report[format!("{name}_picture_same_as_whole_scene")] = json!(same);
        }
        let cam = scene.fit(view3d::AZIMUTH, view3d::ELEVATION, 1280, 720);
        let mut frames = Vec::new();
        let mut last = None;
        for i in 0..repeats + 1 {
            let start = Instant::now();
            let image = black_box(scene.render(&cam.orbit(i as f64, 0.0), &[]));
            if i > 0 {
                frames.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            last = Some(image);
        }
        frames.sort_by(f64::total_cmp);
        report["ms"]["frame_median"] = json!(frames[frames.len() / 2]);
        report["frame_samples_ms"] = json!(frames);
        let picture = last.map(|image| image.png()).transpose()?;
        finish(&mut report, &s, output, text, Some(png), picture)
    })();
    if let Some((_, peak)) = memory() {
        report["memory_mb"]["peak"] = json!(peak);
    }
    // Keep partial reports on import failures. Errors can include private names;
    // keep reports from private inputs inside the ignored fixture directory.
    if let Err(e) = &result {
        report["error"] = json!(e);
    }
    let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    if let Some(path) = report_path {
        std::fs::write(path, &text).map_err(|e| e.to_string())?;
    }
    println!("{text}");
    result
}

/// The north elevation and a section through the middle, by name and id: the model's, or made.
fn section_views(s: &mut Session) -> Result<Vec<(&'static str, u64)>, String> {
    let find = |s: &Session, name: &str| {
        s.model.elements.iter().find_map(|(id, e)| match e {
            Element::Section(v) | Element::Elevation(v) if v.name == name => Some(*id),
            _ => None,
        })
    };
    if find(s, "North Elevation").is_none() {
        s.execute("elevation", &json!({"facing": "north", "name": "North Elevation"}))?;
    }
    if find(s, "Section A").is_none() {
        let [lo, hi] = s.model.model_extent();
        let y = (lo.1 + hi.1) / 2.0 + 1500.0;
        s.execute("section", &json!({"start": [lo.0, y], "end": [hi.0, y], "name": "Section A"}))?;
    }
    Ok([("elevation", "North Elevation"), ("section", "Section A")]
        .into_iter()
        .filter_map(|(key, name)| Some((key, find(s, name)?)))
        .collect())
}

/// The bytes' FNV-1a hash, in hex.
fn hash(bytes: &mut dyn Iterator<Item = u8>) -> String {
    format!("{:016x}", bytes.fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)))
}

/// A section's or an elevation's work at 1600 × 1000 px, step by step: framed, its hidden-line picture (of what can show
/// in it), and the drawing over it.
fn measure_section(report: &mut Value, s: &Session, name: &str, id: u64) -> Result<(), String> {
    let view = timed(report, &format!("{name}_fit"), || Ok(render::section_fit(&s.model, id, 1600, 1000)))?;
    let picture = timed(report, &format!("{name}_picture"), || {
        render::section_picture(&s.model, id, view, &[]).ok_or_else(|| format!("{name} has no picture"))
    })?;
    let d = timed(report, &format!("{name}_drawing"), || Ok(render::section_over(&s.model, id, view, &picture)))?;
    report[format!("{name}_primitives")] = json!(d.prims.len());
    // Both at once, as the desktop asks for them: the whole model's work done once.
    timed(report, &format!("{name}_picture_and_drawing"), || Ok(render::section_picture_and_over(&s.model, id, view, view, &[])))?;
    // Again with the model's work kept, as the desktop keeps it between a pan or a zoom and the next.
    let work = timed(report, &format!("{name}_work"), || Ok(render::SectionWork::new(&s.model)))?;
    let zoomed = render::View { scale: view.scale * 1.25, ..view };
    timed(report, &format!("{name}_picture_and_drawing_work_kept"), || {
        Ok(render::section_picture_and_over_with(&s.model, &work, id, zoomed, zoomed, &[]))
    })?;
    // A worker's first frame of a snapshot, both ways: the same pixels and drawing, the components' exact points asked only
    // where they decide an end.
    let first_frame = |report: &mut Value, how: &str, work: render::SectionWork| -> Result<(String, String), String> {
        let m = &s.model;
        let fit = timed(report, &format!("{name}_{how}_fit"), || Ok(render::section_fit_with(m, &work, id, 1600, 1000)))?;
        let over = timed(report, &format!("{name}_{how}_overlay"), || Ok(render::SectionOverlay::new(m, &work, id, fit)))?;
        let image = timed(report, &format!("{name}_{how}_picture"), || {
            render::section_picture_with(m, &work, id, fit, &[]).ok_or_else(|| format!("{name} has no picture"))
        })?;
        let drawn = timed(report, &format!("{name}_{how}_draw"), || Ok(over.draw(m, Some(&image))))?;
        report[format!("{name}_{how}_resolved")] = json!(work.preparation_stats().resolved_components);
        report[format!("{name}_{how}_deferred")] = json!(work.preparation_stats().deferred_components);
        Ok((hash(&mut image.rgba.iter().copied()), hash(&mut render::png(&drawn)?.into_iter())))
    };
    let full = first_frame(report, "full", work)?;
    let lazy = timed(report, &format!("{name}_deferred_work"), || Ok(render::SectionWork::new_deferred(&s.model)))?;
    let deferred = first_frame(report, "deferred", lazy)?;
    if full != deferred {
        return Err(format!("{name}: the deferred work's frame isn't the full work's: {full:?} and {deferred:?}"));
    }
    // What the picture is, to the pixel, and what is drawn over it: the same before and after a change that only speeds it.
    report[format!("{name}_picture_hash")] = json!(hash(&mut picture.rgba.iter().copied()));
    report[format!("{name}_drawing_hash")] = json!(hash(&mut render::png(&d)?.into_iter()));
    Ok(())
}

/// A local edit (a column or a wall moved 10 mm) and what is asked of the model it makes before anything else: Level 1's
/// plan drawn again in the same view, the door schedule's table, every room's boundary (`inspect`), each undone after. These
/// are the costs an edit leaves the window, beside the edit's own; the median of `repeats`.
fn measure_after_edit(
    report: &mut Value,
    s: &mut Session,
    id: Option<u64>,
    repeats: usize,
    plan_skipped: bool,
    inspect_skipped: bool,
) -> Result<(), String> {
    let Some(id) = id else { return Ok(()) };
    let level = s.model.levels().first().map(|(id, _)| *id).ok_or("no levels")?;
    let view = (!plan_skipped).then(|| render::plan(&s.model, level, 1280, 720).view);
    let since = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
    let (mut plans, mut tables, mut inspects) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..repeats {
        s.execute("move", &json!({"ids": [id], "by": [10, 10]}))?;
        if let Some(view) = view {
            let start = Instant::now();
            black_box(render::draw(&s.model, level, view));
            plans.push(since(start));
        }
        let start = Instant::now();
        let (view_id, sc) = bimcraft_core::schedule::standard(&s.model, "door");
        black_box(bimcraft_core::schedule::table_kept(&s.model, view_id, &sc)?);
        tables.push(since(start));
        if !inspect_skipped {
            let start = Instant::now();
            black_box(s.execute("inspect", &json!({}))?);
            inspects.push(since(start));
        }
        s.execute("undo", &json!({}))?;
    }
    for (name, mut samples) in [("plan_redraw_after_edit", plans), ("door_table_after_edit", tables), ("inspect_after_edit", inspects)] {
        if samples.is_empty() {
            continue;
        }
        samples.sort_by(f64::total_cmp);
        report["ms"][format!("{name}_median")] = json!(samples[samples.len() / 2]);
    }
    Ok(())
}

/// What the window waits for after each of a range of commands on the first storey: the command, its plan drawn again from
/// the draw before ([`render::draw_near_kept`]: what an edit reached, the rest kept), its undo and the plan after it; and the
/// plan drawn whole, for the same view, beside them. A command the tower refuses is reported as such, not timed.
fn measure_commands(report: &mut Value, s: &mut Session, repeats: usize) -> Result<(), String> {
    let level = s.model.levels().first().map(|(id, _)| *id).ok_or("no levels")?;
    let view = render::plan(&s.model, level, 1280, 720).view;
    let level_guid = s.model.guid(level);
    let first = |s: &Session, f: &dyn Fn(&Element) -> bool| {
        s.model.elements.iter().find(|(_, e)| f(e) && s.model.level_of(e) == Some(level_guid)).map(|(id, _)| *id)
    };
    let wall = first(s, &|e| matches!(e, Element::Wall(_)));
    let door = first(s, &|e| matches!(e, Element::Door(_)));
    let room = first(s, &|e| matches!(e, Element::Room(_)));
    let column = first(s, &|e| e.column().is_some());
    let component = first(s, &|e| matches!(e, Element::Component(_)));
    let line = s.model.elements.iter().find(|(_, e)| matches!(e, Element::DetailLine(_))).map(|(id, _)| *id);
    let ids = |id: Option<u64>| json!([id.unwrap_or(0)]);
    let commands: Vec<(&str, &str, Value)> = vec![
        ("wall_new", "wall", json!({"points": [[1000, 1000], [2500, 1000]], "height": 3000, "level": level})),
        ("wall_move", "move", json!({"ids": ids(wall), "by": [0, 10]})),
        ("wall_copy", "copy", json!({"ids": ids(wall), "by": [0, 500]})),
        ("wall_delete", "delete", json!({"ids": ids(wall)})),
        ("door_move", "move", json!({"ids": ids(door), "by": [100, 0]})),
        ("room_new", "room", json!({"point": [1500, 1500], "level": level})),
        ("room_rename", "modify", json!({"ids": ids(room), "name": "Bench"})),
        ("column_move", "move", json!({"ids": ids(column), "by": [10, 10]})),
        ("component_rotate", "rotate", json!({"ids": ids(component), "about": [0, 0], "angle": 90})),
        ("text_new", "text", json!({"text": "Note", "at": [1500, 1500]})),
        ("detail_line_new", "detail_line", json!({"start": [1000, 1000], "end": [2000, 2000]})),
        ("detail_line_move", "move", json!({"ids": ids(line), "by": [100, 100]})),
        (
            "filled_region_new",
            "filled_region",
            json!({"sketch": [[[1000, 1000], [2000, 1000]], [[2000, 1000], [2000, 2000]], [[2000, 2000], [1000, 2000]], [[1000, 2000], [1000, 1000]]]}),
        ),
    ];
    let since = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied()
    };
    let mut whole = Vec::new();
    for _ in 0..repeats {
        let start = Instant::now();
        black_box(render::draw_near(&s.model, level, view));
        whole.push(since(start));
    }
    report["ms"]["plan_near_whole_median"] = json!(median(whole));
    for (name, command, params) in commands {
        let (_, mut kept) = render::draw_near_kept(&s.model, level, view, false, None);
        let (mut edits, mut agains, mut undos, mut back) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut refused = None;
        for _ in 0..repeats {
            let start = Instant::now();
            if let Err(e) = s.execute(command, &params) {
                refused = Some(e);
                break;
            }
            edits.push(since(start));
            let start = Instant::now();
            let (d, next) = render::draw_near_kept(&s.model, level, view, false, Some(kept));
            agains.push(since(start));
            black_box(d);
            let start = Instant::now();
            s.execute("undo", &json!({}))?;
            undos.push(since(start));
            let start = Instant::now();
            let (d, next) = render::draw_near_kept(&s.model, level, view, false, Some(next));
            back.push(since(start));
            black_box(d);
            kept = next;
        }
        report["commands"][name] = match refused {
            Some(e) => json!({"refused": e}),
            None => json!({"command_median": median(edits), "plan_again_median": median(agains), "undo_median": median(undos),
                "plan_after_undo_median": median(back)}),
        };
    }
    Ok(())
}

/// A section or elevation after an edit (`edited` moved 10 mm and back), as the desktop's worker makes it: the work brought up
/// to date in place, the drawing over it, and the picture from the one before; the first update (which makes the grid of the
/// work's boxes) apart from the rest, and how many came from what was kept.
fn measure_section_after_edit(
    report: &mut Value,
    s: &mut Session,
    (name, id): (&str, u64),
    edited: Option<u64>,
    repeats: usize,
) -> Result<(), String> {
    let Some(edited) = edited else { return Ok(()) };
    let mut before = std::sync::Arc::clone(&s.model);
    let mut work = render::SectionWork::new_deferred(&before);
    let view = render::section_fit_with(&before, &work, id, 1600, 1000);
    let picture = |m: &bimcraft_core::model::Model, work: &render::SectionWork, kept| {
        render::section_picture_kept_cancellable(m, work, (id, view), &[], kept, &|| false).ok_or_else(|| format!("{name} has no picture"))
    };
    let (_, mut kept) = picture(&before, &work, None)?;
    let since = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
    let (mut updates, mut overlays, mut pictures, mut again) = (Vec::new(), Vec::new(), Vec::new(), 0);
    for n in 0..=repeats {
        s.execute("move", &json!({"ids": [edited], "by": [0, if n % 2 == 0 { 10 } else { -10 }]}))?;
        let m = std::sync::Arc::clone(&s.model);
        let start = Instant::now();
        if work.update_in_place(&before, &m, &|| false) != Some(true) {
            work = render::SectionWork::new_deferred(&m);
        }
        let update = since(start);
        before = std::sync::Arc::clone(&m);
        let start = Instant::now();
        black_box(render::SectionOverlay::new(&m, &work, id, view));
        let overlay = since(start);
        let start = Instant::now();
        let (image, next) = picture(&m, &work, Some(kept))?;
        let made = since(start);
        black_box(image);
        again += usize::from(next.again());
        kept = next;
        if n == 0 {
            report["ms"][format!("{name}_after_edit_first_update")] = json!(update);
        } else {
            updates.push(update);
            overlays.push(overlay);
            pictures.push(made);
        }
    }
    for (what, mut samples) in [("update", updates), ("drawing", overlays), ("picture_kept", pictures)] {
        samples.sort_by(f64::total_cmp);
        report["ms"][format!("{name}_after_edit_{what}_median")] = json!(samples.get(samples.len() / 2));
    }
    report[format!("{name}_after_edit_pictures_kept")] = json!(again);
    Ok(())
}

/// The median of `repeats` runs of `f`, ms.
fn median(repeats: usize, mut f: impl FnMut() -> Result<(), String>) -> Result<f64, String> {
    let mut times = Vec::new();
    for _ in 0..repeats {
        let start = Instant::now();
        f()?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    Ok(times[times.len() / 2])
}

/// The drawing set's work: drawing a storey's sheet and the project's, a new sheet with a view placed on it, a viewport
/// moved and a note on a sheet edited, each undone.
fn measure_sheets(report: &mut Value, s: &mut Session, repeats: usize, scene_skipped: bool) -> Result<(), String> {
    let sheet = |s: &Session, number: &str| {
        s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Sheet(sh) if sh.number == number).then_some(*id))
    };
    report["sheets"] = json!(s.model.elements.values().filter(|e| matches!(e, Element::Sheet(_))).count());
    for (name, number) in [("plan", "A1-001"), ("enlarged", "A3-001"), ("elevations", "A5-001"), ("schedule", "A7-002")] {
        // Elevations are drawn from the 3D scene: skipped with it.
        if name == "elevations" && scene_skipped {
            continue;
        }
        let Some(id) = sheet(s, number) else { continue };
        let d = timed(report, &format!("sheet_{name}_draw"), || {
            bimcraft_core::sheet::draw(&s.model, id).ok_or_else(|| format!("sheet {number} doesn't draw"))
        })?;
        report[format!("sheet_{name}_primitives")] = json!(d.prims.len());
    }
    // The new sheets' paper, A1 landscape: a title block of nothing but its size, as the tower's own sheets have, and its sheet
    // type, made before the clock starts and undone after.
    {
        use bimcraft_core::family::title_block::{SHEET_HEIGHT, SHEET_WIDTH};
        let paper =
            json!([{"name": SHEET_WIDTH, "kind": "length", "value": 841.0}, {"name": SHEET_HEIGHT, "kind": "length", "value": 594.0}]);
        s.execute("family", &json!({"name": "Extra Sheet", "category": "title_block", "types": {"A1": {}}, "parameters": paper}))?;
        s.execute("type", &json!({"category": "sheet", "name": "Extra A1", "title_block": "Extra Sheet: A1"}))?;
    }
    let ms = median(repeats, || {
        s.execute("sheet", &json!({"number": "X-001", "name": "Extra", "type": "Extra A1"}))?;
        s.execute("undo", &json!({}))?;
        Ok(())
    })?;
    report["ms"]["sheet_new_and_undo_median"] = json!(ms);
    // A new sheet and a view placed on it: the wall schedule, which comes to be as it's placed.
    let ms = median(repeats, || {
        s.execute("sheet", &json!({"number": "X-001", "name": "Extra", "type": "Extra A1"}))?;
        s.execute("place", &json!({"sheet": "X-001", "view": "Wall Schedule"}))?;
        s.execute("undo", &json!({}))?;
        s.execute("undo", &json!({}))?;
        Ok(())
    })?;
    report["ms"]["sheet_place_and_undo_median"] = json!(ms);
    s.execute("undo", &json!({}))?;
    s.execute("undo", &json!({}))?;
    let viewport = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(_)).then_some(*id));
    let note = s.model.elements.iter().find_map(|(id, e)| {
        matches!(e, Element::Text(n) if matches!(s.model.elements.get(n.view), Some(Element::Sheet(_)))).then_some(*id)
    });
    for (name, id) in [("viewport_move", viewport), ("sheet_note_move", note)] {
        let Some(id) = id else { continue };
        let ms = median(repeats, || {
            s.execute("move", &json!({"ids": [id], "by": [10, 10]}))?;
            s.execute("undo", &json!({}))?;
            Ok(())
        })?;
        report["ms"][format!("{name}_and_undo_median")] = json!(ms);
    }
    Ok(())
}

/// The files, with `--output`: the project, its IFC (unless skipped), the plan and the 3D picture.
fn finish(
    report: &mut Value,
    s: &Session,
    output: Option<&String>,
    text: String,
    plan: Option<Vec<u8>>,
    picture: Option<Vec<u8>>,
) -> Result<(), String> {
    let Some(dir) = output else { return Ok(()) };
    let dir = std::path::Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = report["fixture"].as_str().unwrap_or("model").trim_start_matches("synthetic-").to_string();
    std::fs::write(dir.join(format!("{name}.bimc")), text).map_err(|e| e.to_string())?;
    let skipped = report["skipped"].as_array().is_some_and(|a| a.iter().any(|s| s == "ifc"));
    if !skipped {
        let ifc = timed(report, "ifc_export", || Ok(bimcraft_core::ifc::export(&s.model)))?;
        std::fs::write(dir.join(format!("{name}.ifc")), ifc).map_err(|e| e.to_string())?;
    }
    if let Some(png) = plan {
        std::fs::write(dir.join("plan.png"), png).map_err(|e| e.to_string())?;
    }
    if let Some(png) = picture {
        std::fs::write(dir.join("3d.png"), png).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
