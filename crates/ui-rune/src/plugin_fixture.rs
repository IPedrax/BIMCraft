//! A plugin for the tests, run with no WebAssembly toolchain: a module assembled here by hand, whose every function answers one fixed JSON text, under a
//! manifest that declares a panel and a function. The window's tests of plugin tabs and panels use it, and the sandbox is the real one.

use std::path::PathBuf;

use bimcraft_plugin::Plugins;

/// The manifest of the plugin `rooms`: a panel of one of each widget that holds a value, a table and a text, and the function it calls.
pub const MANIFEST: &str = r#"{
    "id": "rooms", "version": "1", "name": "Rooms", "abi": 2,
    "panels": [{
        "id": "areas", "title": "Area Summary", "on_open": "summary", "refresh": "summary",
        "widgets": [
            {"type": "label", "text": "Totals"},
            {"type": "number", "id": "min", "label": "Min", "unit": "length"},
            {"type": "checkbox", "id": "outer", "label": "Outer only"},
            {"type": "select", "id": "mode", "label": "Mode", "options": [{"value": "sum", "label": "Sum"}, {"value": "list", "label": "List"}]},
            {"type": "button", "id": "run", "label": "Summarise", "function": "summary"},
            {"type": "table", "id": "rows", "columns": [{"key": "level", "label": "Level"}, {"key": "area", "label": "Area"}]},
            {"type": "text_panel", "id": "note"}
        ]
    }],
    "functions": [{"id": "summary", "label": "Area Summary", "tab": "Areas", "panel": "Rooms"}]
}"#;

/// What the function answers: the panel's values, its text and its table.
pub const ANSWER: &str =
    r#"{"panel":{"values":{"min":1500,"outer":true,"mode":"list"},"text":"Counted 3","table":{"rows":[["L1",12.5]]}}}"#;

fn uleb(mut n: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn sleb(mut n: i64, out: &mut Vec<u8>) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if (n == 0 && byte & 0x40 == 0) || (n == -1 && byte & 0x40 != 0) {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn section(id: u8, body: &[u8], out: &mut Vec<u8>) {
    out.push(id);
    uleb(body.len() as u64, out);
    out.extend_from_slice(body);
}

/// A module with the three exports the host asks for, whose `bimcraft_run` returns `reply` (kept at offset 16 of its memory) whatever it is asked.
pub fn module(reply: &str) -> Vec<u8> {
    let mut m = b"\0asm\x01\0\0\0".to_vec();
    // Types: (i32) -> i32 for the allocator, (i32 x4) -> i64 for the run.
    section(1, &[2, 0x60, 1, 0x7f, 1, 0x7f, 0x60, 4, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7e], &mut m);
    section(3, &[2, 0, 1], &mut m);
    section(5, &[1, 0, 1], &mut m);
    let mut exports = vec![3];
    for (name, kind, index) in [("memory", 2u8, 0u8), ("bimcraft_alloc", 0, 0), ("bimcraft_run", 0, 1)] {
        exports.push(name.len() as u8);
        exports.extend_from_slice(name.as_bytes());
        exports.extend_from_slice(&[kind, index]);
    }
    section(7, &exports, &mut m);
    // The allocator always answers 1024; the run answers (16 << 32) | length, the place and the size of the reply.
    let alloc = [0, 0x41, 0x80, 0x08, 0x0b];
    let mut run = vec![0, 0x42];
    sleb((16i64 << 32) | reply.len() as i64, &mut run);
    run.push(0x0b);
    let mut code = vec![2];
    for body in [alloc.to_vec(), run] {
        uleb(body.len() as u64, &mut code);
        code.extend_from_slice(&body);
    }
    section(10, &code, &mut m);
    let mut data = vec![1, 0, 0x41, 0x10, 0x0b];
    uleb(reply.len() as u64, &mut data);
    data.extend_from_slice(reply.as_bytes());
    section(11, &data, &mut m);
    m
}

/// A folder of its own for the test `name`, holding the plugin `rooms`.
pub fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-rune-fixture-{}-{name}", std::process::id()));
    let at = dir.join("rooms");
    assert!(std::fs::create_dir_all(&at).is_ok(), "a folder");
    assert!(std::fs::write(at.join("plugin.json"), MANIFEST).is_ok(), "the manifest");
    dir
}

/// The plugin `rooms` loaded from a folder of its own, running a module that answers `reply`; the folder to remove after.
pub fn loaded(name: &str, reply: &str) -> (Plugins, PathBuf) {
    let dir = folder(name);
    let plugins = Plugins::load_from_with_module(Some(&dir), module(reply));
    assert!(
        plugins.plugins.first().is_some_and(|p| p.status.is_loaded()),
        "the plugin loads: {:?}",
        plugins.plugins.first().map(|p| &p.status)
    );
    (plugins, dir)
}
