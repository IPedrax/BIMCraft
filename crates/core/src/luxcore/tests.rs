use serde_json::{Value, json};

use super::{output_path, parse_render};
use crate::engine::{Files, Session, find, touches_files};

#[test]
fn info_is_a_normal_answer_when_luxcore_is_missing() {
    let mut s = Session::new();
    let missing = std::env::temp_dir().join("bimcraft-missing-luxcore-never-exists").join("luxcoreconsole");
    s.luxcore_console = Some(missing);
    let info = s.execute("luxcore_render_info", &json!({})).unwrap();
    assert_eq!(info["available"], json!(false));
    assert_eq!(info["reason"], json!("luxcore_missing"));
    assert_eq!(info["binary"], Value::Null);
    assert_eq!(info["version"], Value::Null);
    assert_eq!(info["engines"], json!([]));
    assert_eq!(info["opencl"]["available"], json!(false));
    assert_eq!(info["opencl"]["devices"], json!([]));
    assert_eq!(info["defaults"]["width"], json!(1920));
    assert_eq!(info["defaults"]["height"], json!(1080));
    assert_eq!(info["defaults"]["engine"], json!("PATHCPU"));
    assert_eq!(info["defaults"]["samples"], json!(128));
}

#[test]
fn render_parameter_errors_begin_with_their_code() {
    let mut s = Session::new();
    for (params, code) in [
        (json!({"unknown": 1}), "bad_param"),
        (json!({"width": 1}), "bad_param"),
        (json!({"width": 1920.5}), "bad_param"),
        (json!({"height": "1080"}), "bad_param"),
        (json!({"engine": "GPU"}), "bad_param"),
        (json!({"samples": 0}), "bad_param"),
        (json!({"exposure": 6}), "bad_param"),
        (json!({"lighting": "lamps"}), "bad_param"),
        (json!({"sun_date": "2026-02-30"}), "bad_param"),
        (json!({"sun_time": "25:00"}), "bad_param"),
        (json!({"interior_intensity": 101}), "bad_param"),
        (json!({"timeout_s": 0}), "bad_param"),
        (json!({"path": "render.jpg"}), "unsupported_format"),
        (json!({"view": "no such view"}), "unsupported_view"),
        (json!({"lighting": "hdri", "hdri_path": "/missing-bimcraft-test.hdr"}), "hdri_missing"),
    ] {
        let error = s.execute("luxcore_render", &params).unwrap_err();
        assert!(error.starts_with(code), "{params}: {error}");
    }
}

#[test]
fn commands_are_registered_with_the_expected_file_labels() {
    let info = find("luxcore_render_info").unwrap();
    let render = find("luxcore_render").unwrap();
    let status = find("luxcore_render_status").unwrap();
    let cancel = find("luxcore_render_cancel").unwrap();
    let materials = find("luxcore_materials").unwrap();
    let preview = find("luxcore_material_preview").unwrap();
    assert_eq!(info.files, Files::None);
    assert_eq!(render.files, Files::Write);
    assert_eq!(status.files, Files::None);
    assert_eq!(cancel.files, Files::None);
    assert_eq!(materials.files, Files::None);
    assert_eq!(preview.files, Files::None);
    assert_eq!(touches_files(render, &json!({})), Some(Files::Write));
    assert_eq!(touches_files(info, &json!({})), None);
    assert_eq!(touches_files(preview, &json!({"name": "Brick"})), None);
}

#[test]
fn material_preview_is_read_only_and_respects_overrides() {
    use crate::model::Material;
    use crate::texture::{Kind, Texture};

    let mut s = Session::new();
    let mat = Material {
        color: [0xb2, 0x5c, 0x46],
        transparency: 0,
        texture: Some(Texture { kind: Kind::Brick, size: [900.0, 600.0], angle: 0.0, offset: [0.0, 0.0], image: String::new() }),
        ..Material::default()
    };
    s.model_mut().materials.insert("Brick".into(), mat);
    let before = s.seen();
    let undo = s.undo_len();

    let base = s.execute("luxcore_material_preview", &json!({"name": "Brick"})).unwrap();
    assert!(base["image"].as_str().unwrap().starts_with("data:image/png;base64,"));
    assert_eq!(base["width"], json!(128));
    assert_eq!(base["height"], json!(128));
    let encoded = base["image"].as_str().unwrap().trim_start_matches("data:image/png;base64,");
    assert!(encoded.len() * 3 / 4 <= 128 * 1024);

    // Identical parameters hit the session's preview cache.
    assert_eq!(s.execute("luxcore_material_preview", &json!({"name": "Brick"})).unwrap(), base);

    let glass = s.execute("luxcore_material_preview", &json!({"name": "Brick", "glass_preset": "clear"})).unwrap();
    let green = s.execute("luxcore_material_preview", &json!({"name": "Brick", "color": "#00ff00"})).unwrap();
    let plain = s.execute("luxcore_material_preview", &json!({"name": "Brick", "use_texture": false})).unwrap();
    assert_ne!(glass["image"], base["image"]);
    assert_ne!(green["image"], base["image"]);
    assert_ne!(plain["image"], base["image"]);

    assert_eq!(s.seen(), before, "a preview never changes the model");
    assert_eq!(s.undo_len(), undo, "a preview never creates an Undo step");

    for (params, code) in [
        (json!({"name": "No such material"}), "unknown_material"),
        (json!({"color": "green"}), "bad_param"),
        (json!({"transparency": 101}), "bad_param"),
        (json!({"glass_preset": "mirror"}), "bad_param"),
        (json!({"width": 16}), "bad_param"),
        (json!({"unknown": 1}), "bad_param"),
    ] {
        let error = s.execute("luxcore_material_preview", &params).unwrap_err();
        assert!(error.starts_with(code), "{params}: {error}");
    }
}

#[test]
fn unknown_jobs_are_refused_without_touching_a_model() {
    let mut s = Session::new();
    for cmd in ["luxcore_render_status", "luxcore_render_cancel"] {
        let error = s.execute(cmd, &json!({"job": "lx-999"})).unwrap_err();
        assert!(error.starts_with("job_unknown"), "{cmd}: {error}");
        let error = s.execute(cmd, &json!({})).unwrap_err();
        assert!(error.starts_with("bad_param"), "{cmd}: {error}");
    }
}

#[test]
fn clipping_a_triangle_to_a_section_box_keeps_it_inside() {
    let corners = [[0.0, 0.0, 0.0], [2000.0, 0.0, 0.0], [0.0, 2000.0, 0.0]];
    let normals = [[0.0, 0.0, 1.0]; 3];
    let section = Some(([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0]));
    let clipped = super::scene::clip_triangle(corners, normals, section);
    assert!(!clipped.is_empty());
    let mut area = 0.0;
    for (tri, ns) in clipped {
        for p in tri {
            for (v, b) in p.iter().zip([1000.0f64; 3]) {
                assert!((0.0..=b).contains(v), "{p:?}");
            }
        }
        for n in ns {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-6, "{n:?}");
        }
        let a = [tri[1][0] - tri[0][0], tri[1][1] - tri[0][1], tri[1][2] - tri[0][2]];
        let b = [tri[2][0] - tri[0][0], tri[2][1] - tri[0][1], tri[2][2] - tri[0][2]];
        let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        area += 0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
    }
    assert!((area - 1_000_000.0).abs() < 1.0, "clipped area {area}");
    let unchanged = super::scene::clip_triangle(corners, normals, None);
    assert_eq!(unchanged.len(), 1);
    assert_eq!(unchanged[0].0, corners);
}

#[test]
fn default_output_paths_are_deterministic() {
    let mut s = Session::new();
    s.model_mut().name = "My Project".into();
    let params = parse_render(&s, &json!({})).unwrap();
    let path = output_path(&s, &params).unwrap();
    assert!(path.to_string_lossy().ends_with("My-Project-luxcore.png"));
    let dir = std::env::temp_dir().join("bimcraft-luxcore-test");
    s.path = Some(dir.join("home.bimc"));
    let path = output_path(&s, &params).unwrap();
    assert_eq!(path, dir.join("home-luxcore.png"));
}
