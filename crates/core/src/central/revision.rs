//! An issue signs off the exact model the reviewer saw. A borrow advances the log,
//! but only another model commit invalidates a review.
use super::*;

#[derive(Default)]
pub(super) struct ReviewGuard {
    issue: bool,
    depends_on_register: bool,
}

impl ReviewGuard {
    pub(super) fn observe(&mut self, command: &str, p: &Value) {
        let id = find(command).map_or(command, |c| c.id);
        let reference = |v: &Value| v.as_str().and_then(Guid::parse).is_some_and(|g| g.pending().is_none());
        match id {
            "revision" => self.issue |= p.get("issued").is_some_and(|v| v == true || is_reference(v)),
            "revision_cloud" if p.get("id").is_none() || p.get("revision").is_some() => {
                self.depends_on_register |= !reference(&p["revision"]);
            }
            "element_revision" => self.depends_on_register |= !reference(&p["revision"]),
            "detail_line" if p.get("cloud").is_some() => self.depends_on_register |= !reference(&p["revision"]),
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
            return Err("The revision register changed. Refresh and choose the intended revision before publishing this cloud.".into());
        }
        Ok(())
    }
}

impl Replica {
    /// Capture the resolved revision, even if the user drew a region without opening
    /// the picker. A newly made row gets a different GUID on replay. Name that row
    /// by its creating command, just as we do for locally made model elements.
    pub(super) fn bind_clouds(&self, lines: &mut [Line], replies: &[Value]) {
        let mut local = BTreeMap::new();
        for (line, reply) in lines.iter_mut().zip(replies) {
            match find(&line.command).map(|cmd| cmd.id) {
                Some("revision") if line.params.get("id").is_none() => {
                    if let Some(g) = reply["guid"].as_str() {
                        local.insert(g, format!("@{}.guid", line.name));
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
                        // This line started the first open revision itself.
                        local.insert(g, format!("@{}.{key}", line.name));
                    }
                }
                _ => {}
            }
        }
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
        let reply = ana.run("revision", &json!({"description":"Roof"})).unwrap();
        ana.run("revision_cloud", &json!({"revision":reply["guid"],"region":[[0,0,0],[100,100,150]]})).unwrap();
        ana.script(BOX).unwrap();
        ana.push(&mut c).unwrap();
        let m = c.head();
        assert_eq!(m.project_clouds().count(), 2);
        assert!(m.project_clouds().all(|(_, cloud)| Some(cloud.revision) == m.open_revision()));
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
    fn a_first_sketch_names_its_implicit_revision_for_following_clouds() {
        let mut c = Central::new((*Session::new().model).clone()).unwrap();
        let mut ana = Replica::join(&c, "Ana");
        let mut params = sketch();
        params["tag"] = json!(false);
        let first = ana.run("detail_line", &params).unwrap();
        assert!(first["revision_guid"].is_string());
        params["revision"] = first["revision_guid"].clone();
        ana.run("detail_line", &params).unwrap();
        ana.script(BOX).unwrap();
        ana.push(&mut c).unwrap();
        let m = c.head();
        assert_eq!(m.revisions.len(), 1);
        assert_eq!(m.clouds_drawn().count(), 2);
        assert!(m.clouds_drawn().all(|(_, l)| l.revision.as_ref().unwrap().guid() == m.open_revision()));
        assert_eq!(m.project_clouds().count(), 1);
        assert!(m.project_clouds().all(|(_, cloud)| Some(cloud.revision) == m.open_revision()));
    }
}
