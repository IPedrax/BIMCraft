//! An issue signs off the exact model the reviewer saw. A borrow advances the log,
//! but only another model commit invalidates a review.
use super::*;
use crate::commands::absent;

#[derive(Default)]
pub(super) struct ReviewGuard {
    issue: bool,
    depends_on_register: bool,
    created_revisions: BTreeSet<String>,
}

impl ReviewGuard {
    pub(super) fn observe(&mut self, name: Option<&str>, command: &str, p: &Value) {
        let id = find(command).map_or(command, |c| c.id);
        let reference = |v: &Value| {
            v.as_str().is_some_and(|s| {
                // A creation's GUID follows the same row through replay. Other reply fields can depend on the register.
                s.strip_prefix('@').and_then(|path| path.strip_suffix(".guid")).is_some_and(|name| self.created_revisions.contains(name))
                    || Guid::parse(s).is_some_and(|g| g.pending().is_none())
            })
        };
        match id {
            "revision" => {
                self.issue |= p.get("issued").is_some_and(|v| v == true || is_reference(v));
                if let Some(name) = name
                    && absent(p.get("id"))
                {
                    self.created_revisions.insert(name.to_owned());
                }
            }
            "revision_cloud" if p.get("id").is_none() || p.get("revision").is_some() => {
                self.depends_on_register |= !reference(&p["revision"]);
            }
            "element_revision" => self.depends_on_register |= !reference(&p["revision"]),
            // An omitted revision selects the open row. Explicit null leaves the sketch unassigned.
            "detail_line" if !absent(p.get("cloud")) && !p.get("revision").is_some_and(Value::is_null) => {
                self.depends_on_register |= !reference(&p["revision"]);
            }
            _ => {}
        }
    }

    pub(super) fn check(&self, later: &[Changeset]) -> Result<(), String> {
        if self.issue && later.iter().any(|entry| entry.kind == Kind::Commit) {
            return Err(
                "The central model changed after review. Undo the pending issue, refresh and review the new version before issuing.".into(),
            );
        }
        if self.depends_on_register
            && later.iter().any(|entry| {
                entry.settings.iter().any(|name| {
                    matches!(name.as_str(), "revisions" | "revision_system" | "revisions_by_sheet" | "*")
                        || name.starts_with("revision_numberings/")
                })
            })
        {
            return Err(
                "The revision register changed. Undo the pending cloud, refresh, then choose the intended revision and redraw the cloud."
                    .into(),
            );
        }
        Ok(())
    }
}

impl Replica {
    /// Capture the resolved revision, even if the user drew a region without opening
    /// the picker. A newly made row gets a different GUID on replay. Name that row
    /// by its creating command, just as we do for locally made model elements.
    pub(super) fn record_clouds(&mut self, before: &Model, mut lines: Vec<Line>, replies: &[Value]) {
        let mut local = BTreeMap::new();
        // Insert only before the first command: we know its input model and relative references within the script keep their offsets.
        if let Some((line, reply)) = lines.first().zip(replies.first())
            && let Some((revision, guid)) = implicit_revision(before, line, reply)
        {
            local.insert(guid.clone(), format!("@{}.guid", revision.name));
            self.lines.push(revision);
            self.replies.push(json!({"guid": guid}));
        }
        for (line, reply) in lines.iter_mut().zip(replies) {
            match find(&line.command).map(|cmd| cmd.id) {
                Some("revision") if absent(line.params.get("id")) => {
                    if let Some(g) = reply["guid"].as_str() {
                        local.insert(g.to_owned(), format!("@{}.guid", line.name));
                    }
                }
                Some(id @ ("revision_cloud" | "element_revision" | "detail_line")) => {
                    if id == "revision_cloud" && line.params.get("id").is_some() && line.params.get("revision").is_none() {
                        continue;
                    }
                    let (value, key) = if id == "detail_line" {
                        (&reply["revision_guid"], "revision_guid")
                    } else {
                        (&reply["cloud"]["revision"], "cloud.revision")
                    };
                    let Some(g) = value.as_str() else { continue };
                    if Guid::parse(g).is_some_and(|guid| self.base.revision(guid).is_some()) {
                        line.params["revision"] = json!(g);
                    } else if let Some(on) = local.get(g).or_else(|| self.made_guids.get(g).and_then(Option::as_ref)) {
                        line.params["revision"] = json!(on);
                    } else {
                        // A later line may have created or found a row. Its reply can still name it within this script.
                        local.insert(g.to_owned(), format!("@{}.{key}", line.name));
                    }
                }
                _ => {}
            }
        }
        self.lines.extend(lines);
        self.replies.extend(replies.iter().cloned());
    }

    pub(super) fn map_revision_guids(&mut self) {
        for (line, reply) in self.lines.iter().zip(&self.replies) {
            let (g, key) = match find(&line.command).map(|cmd| cmd.id) {
                Some("revision") => (&reply["guid"], "guid"),
                Some("revision_cloud" | "element_revision") => (&reply["cloud"]["revision"], "cloud.revision"),
                Some("detail_line") => (&reply["revision_guid"], "revision_guid"),
                _ => continue,
            };
            let Some(g) = g.as_str() else { continue };
            if Guid::parse(g).is_some_and(|guid| self.base.revision(guid).is_none()) {
                self.made_guids.entry(g.to_owned()).or_insert_with(|| Some(format!("@{}.{key}", line.name)));
            }
        }
    }
}

/// A first cloud with no open row creates one. Make that creation explicit in the pending script.
fn implicit_revision(before: &Model, line: &Line, reply: &Value) -> Option<(Line, String)> {
    if line.params.get("revision").is_some() || before.open_revision().is_some() {
        return None;
    }
    let guid = match find(&line.command)?.id {
        "revision_cloud" if line.params.get("id").is_none() => reply["cloud"]["revision"].as_str()?,
        "detail_line" => reply["revision_guid"].as_str()?,
        _ => return None,
    };
    let revision = Line {
        name: format!("implicit_{}", line.name),
        command: "revision".to_owned(),
        params: json!({"system": before.revision_system}),
        implicit_revision: true,
    };
    Some((revision, guid.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOX: &str = r#"revision_cloud {"region":[[50,50,100],[600,700,1100]]}"#;
    const NEXT: &str = r#"revision {"description":"New opening"}"#;

    fn start() -> (Central, Guid) {
        let mut session = Session::new();
        session.script(r#"revision {"description":"Owner changes"}"#).unwrap();
        let g = session.model.open_revision().unwrap();
        (Central::new((*session.model).clone()).unwrap(), g)
    }

    #[test]
    fn replay_keeps_the_chosen_row_when_someone_opens_another() {
        let (mut c, g) = start();
        let mut ana = Replica::join(&c, "Ana");
        ana.run("revision_cloud", &json!({"region":[[20,0,0],[40,50,100]]})).unwrap();
        ana.script(BOX).unwrap();
        assert!(ana.pending().contains(&g.to_string()));
        c.submit("Bo", 0, Batch::Script(NEXT.into())).unwrap();
        assert!(matches!(c.submit("Cy", 0, Batch::Script(BOX.into())), Err(Rejected::Invalid { .. })));
        ana.pull(&c).unwrap();
        ana.push(&mut c).unwrap();
        assert_eq!(c.head().project_clouds().count(), 2);
        assert!(c.head().project_clouds().all(|(_, cloud)| cloud.revision == g));
    }

    #[test]
    fn an_unpublished_revision_is_named_by_the_line_that_created_it() {
        let (mut c, _) = start();
        let mut ana = Replica::join(&c, "Ana");
        let replies = ana.script(&format!("@roof = revision {{\"id\":null,\"description\":\"Roof\"}}\n{BOX}")).unwrap();
        ana.run("revision_cloud", &json!({"revision":replies[0]["guid"],"region":[[0,0,0],[100,100,150]]})).unwrap();
        let pending = ana.pending();
        c.submit("Bo", 0, Batch::Script(NEXT.into())).unwrap();
        let remote = c.head().open_revision().unwrap();
        assert!(matches!(ana.push(&mut c), Err(Rejected::Conflict { settings, .. }) if settings.contains("revisions")));

        ana.pull(&c).unwrap();
        assert_eq!(ana.pending(), pending);
        let replayed = ana.model().open_revision().unwrap();
        assert_ne!(replayed, remote);
        assert_eq!(ana.model().revision(replayed).unwrap().1.description, "Roof");
        assert_eq!(ana.model().project_clouds().count(), 2);
        assert!(ana.model().project_clouds().all(|(_, cloud)| cloud.revision == replayed));

        ana.push(&mut c).unwrap();
        let m = c.head();
        let published = m.open_revision().unwrap();
        assert_eq!(m.revision(published).unwrap().1.description, "Roof");
        assert!(m.revision(remote).is_some());
        assert_eq!(m.project_clouds().count(), 2);
        assert!(m.project_clouds().all(|(_, cloud)| cloud.revision == published));
    }

    #[test]
    fn a_stale_script_cannot_use_an_indirect_lookup_or_a_revision_number() {
        let (mut c, _) = start();
        c.submit("Bo", 0, Batch::Script(NEXT.into())).unwrap();
        for (setup, revision) in [
            ("", json!(1)),
            ("@pick = revisions\n", json!("@pick.revisions.0.guid")),
            ("@pick = revision {\"id\":1}\n", json!("@pick.guid")),
            ("@pick = revision {}\n", json!("@pick.number")),
        ] {
            let script = format!("{setup}revision_cloud {{\"revision\":{revision},\"region\":[[50,50,100],[600,700,1100]]}}");
            assert!(matches!(c.submit("Ana", 0, Batch::Script(script)), Err(Rejected::Invalid { error, .. })
                if error.starts_with("The revision register changed.")));
        }
        assert_eq!(c.head().project_clouds().count(), 0);
    }

    #[test]
    fn a_first_project_cloud_can_refresh_and_still_publish_its_own_revision() {
        let mut c = Central::new((*Session::new().model).clone()).unwrap();
        let mut ana = Replica::join(&c, "Ana");
        let params = json!({"region":[[0,0,0],[100,100,150]]});
        let first = ana.run("revision_cloud", &params).unwrap();
        assert_eq!(ana.replies().len(), 2);
        assert_eq!(ana.replies()[1], first);
        ana.undo_pending().unwrap();
        assert!(ana.pending().is_empty());
        assert!(ana.model().revisions.is_empty());

        ana.run("revision_cloud", &params).unwrap();
        ana.script(BOX).unwrap();
        let pending = ana.pending();
        c.submit("Bo", 0, Batch::Script(NEXT.into())).unwrap();
        let remote = c.head().open_revision().unwrap();
        assert!(matches!(ana.push(&mut c), Err(Rejected::Conflict { .. })));
        ana.pull(&c).unwrap();
        assert_eq!(ana.pending(), pending);
        assert_eq!(ana.replies().len(), 3);
        let replayed = ana.model().open_revision().unwrap();
        assert_ne!(replayed, remote);
        assert!(ana.model().project_clouds().all(|(_, cloud)| cloud.revision == replayed));

        let accepted = ana.push(&mut c).unwrap();
        assert_eq!(accepted.results.len(), 3);
        let m = c.head();
        assert_eq!(m.revisions.len(), 2);
        assert_eq!(m.project_clouds().count(), 2);
        assert!(m.project_clouds().all(|(_, cloud)| cloud.revision != remote && Some(cloud.revision) == m.open_revision()));
    }

    #[test]
    fn an_unseen_cloud_blocks_both_issuing_and_rebasing_a_pending_approval() {
        let (mut c, g) = start();
        let mut ana = Replica::join(&c, "Ana");
        ana.run("revision", &json!({"id":g,"issued":true})).unwrap();
        let pending = ana.pending();
        c.submit("Bo", 0, Batch::Script(BOX.into())).unwrap();
        assert!(matches!(ana.push(&mut c), Err(Rejected::Invalid { .. })));
        assert!(ana.pull(&c).is_err());
        assert_eq!(ana.pending(), pending);
        assert!(!c.head().revision(g).unwrap().1.issued);
        ana.discard(&c);
        ana.run("revision", &json!({"id":g,"issued":true})).unwrap();
        ana.push(&mut c).unwrap();
        assert!(c.head().revision(g).unwrap().1.issued);
    }

    #[test]
    fn a_cloud_cannot_jump_to_another_revision_when_the_chosen_one_was_issued() {
        let (mut c, g) = start();
        let mut ana = Replica::join(&c, "Ana");
        ana.script(BOX).unwrap();
        let pending = ana.pending();
        c.submit("Bo", 0, Batch::Commands(vec![("revision".into(), json!({"id":g,"issued":true}))])).unwrap();
        assert!(ana.push(&mut c).is_err());
        assert_eq!(ana.pending(), pending);
        assert_eq!(c.head().project_clouds().count(), 0);
    }

    fn sketch() -> Value {
        json!({"cloud":"paper", "start":[0,0], "end":[1200,600]})
    }

    #[test]
    fn plain_lines_and_unassigned_sketches_can_refresh_when_the_register_changes() {
        let (mut c, _) = start();
        let mut ana = Replica::join(&c, "Ana");
        let mut plain = sketch();
        plain["cloud"] = Value::Null;
        ana.run("detail_line", &plain).unwrap();
        let mut unassigned = sketch();
        unassigned["revision"] = Value::Null;
        unassigned["tag"] = json!(false);
        ana.run("detail_line", &unassigned).unwrap();

        c.submit("Bo", 0, Batch::Script(NEXT.into())).unwrap();
        ana.pull(&c).unwrap();
        ana.push(&mut c).unwrap();
        let m = c.head();
        assert_eq!(m.revisions.len(), 2);
        let lines: Vec<_> = m.elements.iter().filter_map(|(_, e)| if let Element::DetailLine(l) = e { Some(l) } else { None }).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines.iter().filter(|l| l.cloud.is_some()).count(), 1);
        assert!(lines.iter().all(|l| l.revision.is_none()));
    }

    #[test]
    fn sketched_clouds_keep_their_row_when_a_newer_row_opens() {
        let (mut c, g) = start();
        let mut ana = Replica::join(&c, "Ana");
        ana.run("detail_line", &sketch()).unwrap();
        c.submit("Bo", 0, Batch::Script(NEXT.into())).unwrap();
        ana.pull(&c).unwrap();
        ana.push(&mut c).unwrap();
        let m = c.head();
        let line = m.clouds_drawn().next().unwrap().1;
        assert_eq!(line.revision.as_ref().unwrap().guid(), Some(g));
    }

    #[test]
    fn a_deleted_sketch_revision_is_never_recreated_as_a_number() {
        let (mut c, g) = start();
        let mut ana = Replica::join(&c, "Ana");
        let mut params = sketch();
        params["revision"] = json!(g);
        ana.run("detail_line", &params).unwrap();
        let pending = ana.pending();
        c.submit("Bo", 0, Batch::Commands(vec![("revision_delete".into(), json!({"id":g}))])).unwrap();
        assert!(ana.push(&mut c).is_err());
        assert!(ana.pull(&c).is_err());
        assert_eq!(ana.pending(), pending);
        assert!(c.head().revisions.is_empty());
        assert_eq!(c.head().clouds_drawn().count(), 0);

        // Numbers supplied by an author can still create a named revision.
        params["revision"] = json!("17");
        c.submit("Bo", c.version(), Batch::Commands(vec![("detail_line".into(), params)])).unwrap();
        assert_eq!(c.head().revisions[0].number.as_deref(), Some("17"));
    }

    #[test]
    fn a_first_sketch_keeps_its_implicit_revision_and_relative_references_on_refresh() {
        let mut c = Central::new((*Session::new().model).clone()).unwrap();
        let mut ana = Replica::join(&c, "Ana");
        let mut params = sketch();
        params["tag"] = json!(false);
        let first = format!("detail_line {params}");
        params["revision"] = json!("$last.revision_guid");
        let delete_first = r#"delete {"ids":["$-2.id"]}"#;
        let replies = ana.script(&format!("{first}\ndetail_line {params}\n{delete_first}")).unwrap();
        assert_eq!(replies.len(), 3);
        assert!(replies[0]["revision_guid"].is_string());
        assert_eq!(ana.replies().len(), 4);
        assert_eq!(&ana.replies()[1..], replies.as_slice());
        ana.script(BOX).unwrap();
        c.submit("Bo", 0, Batch::Script(NEXT.into())).unwrap();
        let remote = c.head().open_revision().unwrap();
        ana.pull(&c).unwrap();
        ana.push(&mut c).unwrap();
        let m = c.head();
        assert_eq!(m.revisions.len(), 2);
        assert_ne!(m.open_revision(), Some(remote));
        assert_eq!(m.clouds_drawn().count(), 1);
        assert!(m.clouds_drawn().all(|(_, l)| l.revision.as_ref().unwrap().guid() == m.open_revision()));
        assert_eq!(m.project_clouds().count(), 1);
        assert!(m.project_clouds().all(|(_, cloud)| Some(cloud.revision) == m.open_revision()));
    }
}
