use super::*;

impl Replica {
    /// Preview a script with the same portable file reads as pending work.
    pub fn script_dry_run(&mut self, folder: &folder::Folder, text: &str) -> Result<Value, String> {
        let result = (|| {
            let text = self.stage_script(text)?;
            admit(&Batch::Script(text.clone()), self.session.central_root.as_deref()).map_err(refusal)?;
            let mut scratch = Session::new();
            scratch.adopt_shared(Arc::clone(&self.session.model));
            scratch.make_in(self.session.made_in());
            scratch.no_files = true;
            scratch.central_root = self.session.central_root.clone();
            scratch.central_staging = self.session.central_staging.clone();
            scratch.path = self.session.path.clone();
            // Writer identity, rather than a display name, decides who holds the lease.
            scratch.held = folder
                .leases()
                .iter()
                .filter(|(_, lease)| lease.writer != folder.writer())
                .map(|(&guid, lease)| (guid, lease.author.clone()))
                .collect();
            scratch.script_dry_run(&text)
        })();
        self.prune_staging();
        result
    }

    /// Send the pending work to the folder. Both a rejected batch and a storage error leave the copy and its pending work intact.
    pub fn push_to(&mut self, folder: &mut folder::Folder) -> Result<Result<Accepted, Rejected>, String> {
        self.push_with(folder, false)
    }

    pub(super) fn push_with(&mut self, folder: &mut folder::Folder, borrowing: bool) -> Result<Result<Accepted, Rejected>, String> {
        let made_in = self.pending_in.clone().unwrap_or_else(|| self.session.made_in());
        if folder.pending_submission().is_none() {
            folder.heartbeat_health()?;
            self.publish_staging(folder)?;
        }
        let batch = Batch::Script(self.pending());
        let reply = if borrowing {
            folder.submit_borrowed(&self.author, self.version, made_in, batch)?
        } else {
            folder.submit_in(&self.author, self.version, made_in, batch)?
        };
        if reply.is_ok() {
            self.adopt_head(folder.central().head(), folder.version());
            self.lines.clear();
            self.replies.clear();
            self.pending_in = None;
            self.scripts = 0;
            self.prune_staging();
            self.remap();
        }
        Ok(reply)
    }

    /// Catch up with the folder before replaying this copy's pending work.
    pub fn pull_from(&mut self, folder: &mut folder::Folder) -> Result<Vec<ChangeSummary>, String> {
        if folder.pending_submission().is_some() {
            return Err("retry the pending push before pulling to avoid applying its changes twice".into());
        }
        folder.refresh()?;
        folder.include_base(self.version)?;
        let changes = self.pull_with(folder.central(), |replica| {
            let head = if replica.version == folder.version() {
                folder.central().head()
            } else {
                folder.catch_up(&replica.base, replica.version)?.map_or_else(|| folder.central().head(), Arc::new)
            };
            replica.adopt_head(head, folder.version());
            Ok(())
        })?;
        Ok(changes.iter().map(ChangeSummary::from).collect())
    }

    /// Drop the most recent pending line, replaying the remaining work from its original base.
    pub fn undo_pending(&mut self) -> Result<(), String> {
        self.undo_with(1, None)
    }

    pub(super) fn undo_with(&mut self, count: usize, borrow: Option<&mut folder::Folder>) -> Result<(), String> {
        if self.lines.is_empty() {
            return Err("nothing to undo in the pending work".into());
        }
        if count == 0 || count > self.lines.len() {
            return Err(format!("the number of pending lines to undo must be from 1 to {}", self.lines.len()));
        }
        let mut kept = self.lines.len() - count;
        // The implicit row belongs to the cloud on the next line, so undo removes both together.
        if kept > 0 && self.lines[kept - 1].implicit_revision {
            kept -= 1;
        }
        let text: String = self.lines[..kept].iter().map(|line| format!("@{} = {} {}\n", line.name, line.command, line.params)).collect();
        let made_in = self.pending_in.clone().unwrap_or_else(|| self.session.made_in());
        let mut scratch = Session::new();
        scratch.adopt_shared(Arc::clone(&self.base));
        scratch.author = Some(self.author.clone());
        scratch.no_files = true;
        scratch.central_root = self.session.central_root.clone();
        scratch.central_staging = self.session.central_staging.clone();
        scratch.path = self.session.path.clone();
        scratch.make_in(made_in);
        let replies = scratch.script_atomic(&text).map_err(|why| format!("the remaining pending work no longer runs: {why}"))?;

        if let Some(folder) = borrow {
            // Undo can bring back a change that a later line cancelled and the user released.
            self.borrow_changes(folder, &self.base, &scratch)?;
        }
        self.session.make_in(scratch.made_in());
        let along = scratch.along();
        self.session.adopt_shared(scratch.model);
        self.session.along_before = along;
        self.lines.truncate(kept);
        self.replies = replies;
        if self.lines.is_empty() {
            self.pending_in = None;
            self.scripts = 0;
        }
        self.remap();
        self.prune_staging();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Element;

    fn shared() -> (tempfile::TempDir, folder::Folder, [Id; 2]) {
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::new();
        let walls = [1000, 4000].map(|y| {
            let id = session.model.next_id;
            session.execute("wall", &json!({"points": [[0, y], [3000, y]]})).unwrap();
            id
        });
        let folder = folder::Folder::create_at(dir.path(), (*session.model).clone()).unwrap();
        (dir, folder, walls)
    }

    fn wall_y(model: &Model, id: Id) -> f64 {
        let Some(Element::Wall(wall)) = model.elements.get(id) else { panic!("missing wall {id}") };
        wall.start.1
    }

    #[test]
    fn undo_pending_replays_settings_and_remaps_references_on_its_base() {
        let (_dir, mut folder, _) = shared();
        let mut replica = Replica::join(folder.central(), "writer");
        let phases = replica.model().phases.clone();
        replica.run("phase", &json!({"now": phases[1]})).unwrap();
        // This context outlives that push, so no pending phase line supplies it to the next batch.
        replica.push_to(&mut folder).unwrap().unwrap();
        let context = replica.made_in();
        replica.run("material", &json!({"name": "Survey stone", "density": 2200})).unwrap();
        replica
            .script(
                r#"@wall = wall {"points": [[0, 7000], [3000, 7000]]}
move {"ids": ["@wall.ids.0"], "by": [0, 5]}"#,
            )
            .unwrap();
        replica.run("phase", &json!({"now": phases[0]})).unwrap();
        assert_ne!(replica.made_in(), context);

        let version = replica.version();
        replica.undo_pending().unwrap();
        assert_eq!(replica.version(), version);
        assert_eq!(replica.made_in(), context);
        assert_eq!(replica.model().materials["Survey stone"].density, 2200.0);
        assert_eq!(replica.replies().len(), 3);
        let wall = replica.replies()[1]["ids"][0].as_u64().unwrap();
        assert_eq!(wall_y(replica.model(), wall), 7005.0);
        let guid = replica.model().elements.guid(wall).unwrap();
        replica.run("move", &json!({"ids": [guid], "by": [0, 7]})).unwrap();
        assert!(replica.pending().lines().last().unwrap().contains("@s0_wall.ids.0"));
        let accepted = replica.push_to(&mut folder).unwrap().unwrap();
        let written = accepted.results[1]["ids"][0].as_u64().unwrap();
        assert_eq!(wall_y(&folder.central().head(), written), 7012.0);
        assert_eq!(folder.central().history().last().unwrap().made_in, context);

        replica.run("move", &json!({"ids": [written], "by": [0, 1]})).unwrap();
        replica.undo_pending().unwrap();
        assert_eq!(wall_y(replica.model(), written), 7012.0);
        assert_eq!(replica.made_in(), context);
        assert!(replica.pending().is_empty() && replica.replies().is_empty());
        assert!(replica.pending_in.is_none() && replica.made.is_empty() && replica.made_guids.is_empty());
    }

    #[test]
    fn undo_pending_keeps_the_copy_when_the_remaining_script_fails() {
        let (_dir, folder, [wall, other]) = shared();
        let mut replica = Replica::join(folder.central(), "writer");
        for id in [wall, other, wall] {
            replica.run("move", &json!({"ids": [id], "by": [0, 10]})).unwrap();
        }
        // Force a failure after the retained script has already run one command.
        replica.lines[1].params = json!({"ids": [99_999_999], "by": [0, 10]});
        let pending = replica.pending();
        let replies = replica.replies().to_vec();
        let model = Arc::clone(&replica.session.model);
        let base = Arc::clone(&replica.base);
        let context = replica.made_in();
        assert!(replica.undo_pending().unwrap_err().contains("remaining pending work"));
        assert_eq!(replica.pending(), pending);
        assert_eq!(replica.replies(), replies);
        assert_eq!(replica.made_in(), context);
        assert_eq!(replica.version(), 0);
        assert!(Arc::ptr_eq(&replica.session.model, &model) && Arc::ptr_eq(&replica.base, &base));
    }

    #[test]
    fn folder_replicas_rebase_disjoint_pushes_and_pull_pending_work() {
        let (dir, mut first, [wall, other]) = shared();
        let mut second = folder::Folder::open_at(dir.path()).unwrap();
        let mut a = Replica::join(first.central(), "writer-a");
        let mut b = Replica::join(second.central(), "writer-b");
        a.run("move", &json!({"ids": [wall], "by": [0, 10]})).unwrap();
        b.run("move", &json!({"ids": [other], "by": [0, 20]})).unwrap();
        assert_eq!(a.push_to(&mut first).unwrap().unwrap().version, 1);
        a.run("move", &json!({"ids": [wall], "by": [0, 5]})).unwrap();
        let pending = a.pending();
        let accepted = b.push_to(&mut second).unwrap().unwrap();
        assert_eq!(accepted.version, 2);
        assert_eq!(accepted.rebased_over, [(1, "writer-a".to_string())]);
        assert!(b.pending().is_empty());
        assert_eq!(wall_y(b.model(), wall), 1010.0);
        assert_eq!(wall_y(b.model(), other), 4020.0);

        let changes = a.pull_from(&mut first).unwrap();
        assert_eq!(changes.iter().map(|entry| entry.version).collect::<Vec<_>>(), [2]);
        assert_eq!(a.version(), 2);
        assert_eq!(a.pending(), pending);
        assert_eq!(wall_y(a.model(), wall), 1015.0);
        assert_eq!(wall_y(a.model(), other), 4020.0);
        assert_eq!(wall_y(&first.central().head(), wall), 1010.0);
    }

    #[test]
    fn folder_replica_keeps_its_pending_work_on_conflict_or_storage_error() {
        let (dir, mut first, [wall, _]) = shared();
        let mut second = folder::Folder::open_at(dir.path()).unwrap();
        let mut replica = Replica::join(second.central(), "writer-b");
        let params = json!({"ids": [wall], "by": [0, 10]});
        replica.run("move", &params).unwrap();
        let pending = replica.pending();
        let replies = replica.replies().to_vec();
        let model = Arc::clone(&replica.session.model);
        let batch = Batch::Commands(vec![("move".into(), params)]);
        first.submit("writer-a", 0, batch.clone()).unwrap().unwrap();
        let assert_unchanged = |replica: &Replica| {
            assert_eq!(replica.pending(), pending);
            assert_eq!(replica.replies(), replies);
            assert_eq!(replica.version(), 0);
            assert!(Arc::ptr_eq(&replica.session.model, &model));
        };

        let result = replica.push_to(&mut second).unwrap();
        assert!(matches!(result, Err(Rejected::Conflict { with, .. }) if with == [(1, "writer-a".to_string())]));
        assert_unchanged(&replica);

        // The second handle already knows version 1. Damage the next entry to make refresh fail.
        first.submit("writer-a", 1, batch).unwrap().unwrap();
        std::fs::write(dir.path().join("log/00000000000000000002.json"), b"{").unwrap();
        assert!(replica.push_to(&mut second).is_err());
        assert_unchanged(&replica);
    }
}
