use serde_json::json;

use crate::engine::Session;
use crate::model::Id;
use crate::revision_tests::{cloud, id_of, refused, revision, run, sheets};

fn region(s: &mut Session, revision: Id) -> Id {
    id_of(&run(
        s,
        "revision_cloud",
        json!({
            "revision": revision, "region": [[1000, 1000, 0], [3000, 2500, 3000]], "mark": "Volume"
        }),
    ))
}

#[test]
fn revision_cloud_schedule_lists_one_row_per_cloud_of_the_current_system() {
    let (mut s, level) = sheets();
    let permit = revision(&mut s, "Permit");
    let walls: Vec<_> = s.model.elements.iter().filter(|(_, e)| e.category() == "wall").take(2).map(|(id, _)| *id).collect();
    let linked = id_of(&run(
        &mut s,
        "revision_cloud",
        json!({
            "revision": permit, "hosts": walls, "mark": "Group", "comments": "Two walls", "show": "tag"
        }),
    ));
    let free = region(&mut s, permit);
    let manual = cloud(&mut s, json!(level), 4000.0, 2000.0, json!({"revision": permit, "mark": "Manual"}));
    run(&mut s, "revision_system", json!({"name": "Construction", "current": true}));
    let construction = revision(&mut s, "Construction");
    let other = region(&mut s, construction);

    let query = json!({
        "category": "revisioncloud",
        "fields": ["Revision", "Revision Description", "Show", "Mark", "Comments", "Count"]
    });
    let out = run(&mut s, "schedule", query.clone());
    assert_eq!(out["elements"], json!([[other]]));
    assert_eq!(out["rows"], json!([["1", "Construction", "cloud_and_tag", "Volume", null, 1.0]]));
    run(&mut s, "revision_system", json!({"name": "Main", "current": true}));
    let out = run(&mut s, "schedule", query);
    assert_eq!(out["elements"], json!([[linked], [free], [manual]]));
    assert_eq!(
        out["rows"],
        json!([
            ["1", "Permit", "tag", "Group", "Two walls", 1.0],
            ["1", "Permit", "cloud_and_tag", "Volume", null, 1.0],
            ["1", "Permit", "cloud_and_tag", "Manual", null, 1.0]
        ])
    );
}

#[test]
fn revision_cloud_schedule_uses_the_numbers_of_its_placed_views_when_counting_by_sheet() {
    let (mut s, level) = sheets();
    run(&mut s, "revision_settings", json!({"by_sheet": true}));
    revision(&mut s, "Earlier revision");
    let permit = revision(&mut s, "Permit");
    let id = region(&mut s, permit);
    run(&mut s, "revision_cloud", json!({"id": id, "views": [level]}));
    let view = s.model.view_name(level).unwrap().to_string();

    let out = run(
        &mut s,
        "schedule",
        json!({
            "category": "revisioncloud",
            "fields": ["Revision", "Sheet Number", "Sheet Name", "View Name", "Length"]
        }),
    );
    assert_eq!(out["elements"], json!([[id]]));
    assert_eq!(out["rows"], json!([["1", "A1", "A1", view, null]]));
}

#[test]
fn revision_cloud_schedule_edits_the_clouds_own_text_and_respects_issue_status() {
    let mut s = Session::new();
    let permit = revision(&mut s, "Permit");
    let id = region(&mut s, permit);
    let out = run(
        &mut s,
        "schedule_edit",
        json!({"schedule": "revisioncloud", "set": [
            {"id": id, "field": "Mark", "value": "P3"},
            {"id": id, "field": "Comments", "value": "Revised opening"}
        ]}),
    );
    assert_eq!(out["changed"].as_array().unwrap().len(), 2);
    let cloud = s.model.project_cloud(id).unwrap();
    assert_eq!((cloud.mark.as_str(), cloud.comments.as_str()), ("P3", "Revised opening"));
    run(&mut s, "undo", json!({}));
    let cloud = s.model.project_cloud(id).unwrap();
    assert_eq!((cloud.mark.as_str(), cloud.comments.as_str()), ("Volume", ""));
    run(&mut s, "revision", json!({"id": permit, "issued": true}));
    let error = refused(
        &mut s,
        "schedule_edit",
        json!({"schedule": "revisioncloud", "set": [
            {"id": id, "field": "Comments", "value": "Issued text"}
        ]}),
    );
    assert!(error.contains("revision is issued"), "{error}");
}
