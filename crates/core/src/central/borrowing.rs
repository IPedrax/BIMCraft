//! Automatic borrowing for a person editing a private copy of a central folder.
use super::*;
use std::path::Path;

#[cfg(test)]
mod tests;

/// One writer and its working copy. A second window on the same project has its own writer ID.
pub struct BorrowingReplica {
    folder: folder::Folder,
    replica: Replica,
}

/// The authority accepted the edits. Releasing the grants is a separate publication.
#[derive(Debug)]
pub struct Synced {
    pub accepted: Accepted,
    /// The release version, or a failure to resolve by retrying `release(&[])` on this copy.
    pub release: Result<u64, String>,
}

impl BorrowingReplica {
    /// Initialize a folder and join it with a fresh writer. `author` is a display name.
    pub fn create_at(path: &Path, author: &str, model: Model) -> Result<Self, String> {
        Self::join(folder::Folder::initialize_at(path, model)?, author)
    }

    /// Open an existing folder with a fresh writer. `author` is a display name.
    pub fn open_at(path: &Path, author: &str) -> Result<Self, String> {
        Self::join(folder::Folder::open_at(path)?, author)
    }

    fn join(folder: folder::Folder, author: &str) -> Result<Self, String> {
        let replica = Replica::join_folder(&folder, author)?;
        Ok(Self { folder, replica })
    }

    /// The model, pending lines and original base version, including unsynchronized edits.
    pub fn replica(&self) -> &Replica {
        &self.replica
    }

    /// The current working model for a view to share.
    pub fn shared_model(&self) -> Arc<Model> {
        Arc::clone(&self.replica.session.model)
    }

    /// The clipboard last set by a command on this copy.
    pub fn clipboard(&self) -> Option<Arc<str>> {
        self.replica.session.clipboard.clone()
    }

    /// The most recently observed head, grants and heartbeat health.
    pub fn folder(&self) -> &folder::Folder {
        &self.folder
    }

    /// Includes an uncertain borrow, even if its edit was rolled back and no grant is visible yet.
    pub fn needs_release(&self) -> bool {
        self.folder.needs_release()
    }

    fn editable(&self) -> Result<(), String> {
        if self.folder.pending_submission().is_some() {
            return Err("retry the pending sync before changing this copy".into());
        }
        if self.folder.release_pending() {
            return Err("retry the pending release before changing this copy".into());
        }
        Ok(())
    }

    /// Set the view's creation context before starting work. Replay starts from one context for the pending batch.
    pub fn set_edit_context(&mut self, made_in: MadeIn) -> Result<(), String> {
        if self.replica.session.made_in() == made_in {
            return Ok(());
        }
        self.editable()?;
        if !self.replica.lines.is_empty() {
            return Err("Sync or undo the pending work before changing the phase or design option used for edits".into());
        }
        self.replica.session.make_in(made_in);
        Ok(())
    }

    /// Keep a command only if this writer can borrow every existing element it changes.
    pub fn run(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        self.editable()?;
        self.replica.run_with(id, params, Some(&mut self.folder))
    }

    /// Run commands with literal JSON parameters as one transaction and one borrowing request.
    pub fn batch(&mut self, commands: &[(&str, Value)]) -> Result<Vec<Value>, String> {
        self.editable()?;
        let mut text = String::new();
        for (id, params) in commands {
            let command = find(id).ok_or_else(|| format!("unknown command `{id}` in a shared batch"))?;
            let mut params = params.clone();
            escape_script_literals(&mut params);
            text.push_str(&format!("{} {params}\n", command.id));
        }
        self.replica.script_with(&text, Some(&mut self.folder))
    }

    /// Preview on a scratch session, with the same folder and borrowed elements as the writer.
    pub fn script_dry_run(&mut self, text: &str) -> Result<Value, String> {
        self.replica.script_dry_run(&self.folder, text)
    }

    /// One transaction and one request for the entire script's effect, including cascades.
    pub fn script(&mut self, text: &str) -> Result<Vec<Value>, String> {
        self.editable()?;
        self.replica.script_with(text, Some(&mut self.folder))
    }

    /// Drop the last pending line. Ownership lasts until sync, discard or explicit release.
    pub fn undo_pending(&mut self) -> Result<(), String> {
        self.undo_lines(1)
    }

    /// Drop exactly `count` pending lines in one step, replaying the kept prefix before adopting it.
    pub fn undo_lines(&mut self, count: usize) -> Result<(), String> {
        self.editable()?;
        self.replica.undo_with(count, Some(&mut self.folder))
    }

    /// Poll the log without rebasing pending edits. Return lost GUIDs even when another grant's
    /// renewal has failed. Check `folder().heartbeat_health()` separately for renewal errors.
    pub fn refresh(&mut self) -> Result<Vec<Guid>, String> {
        self.folder.refresh_log()?;
        Ok(self.folder.take_breaks())
    }

    /// Request the full set again after a break or a heartbeat failure. The original base still applies.
    pub fn reborrow(&mut self) -> Result<(), String> {
        self.editable()?;
        let guids = existing_changes(&self.replica.base, &self.replica.base, self.replica.model(), &self.replica.session.along());
        if !guids.is_empty() {
            self.folder.lease_for_edit(&self.replica.author, self.replica.version, &guids)?;
        }
        Ok(())
    }

    /// Give back clean elements. An empty selection means all grants, so any dirty element blocks it.
    /// After an uncertain release retry with the same selection, even if the grants have since changed.
    pub fn release(&mut self, guids: &[Guid]) -> Result<u64, String> {
        if self.folder.pending_submission().is_some() {
            return Err("retry the pending sync before releasing elements".into());
        }
        if !self.replica.lines.is_empty() {
            let dirty = existing_changes(&self.replica.base, &self.replica.base, self.replica.model(), &self.replica.session.along());
            let blocked = if guids.is_empty() { dirty.first() } else { guids.iter().find(|guid| dirty.contains(guid)) };
            if let Some(guid) = blocked {
                return Err(format!("{guid} has pending edits. Sync or undo them before releasing it"));
            }
        }
        self.folder.release(&self.replica.author, guids)
    }

    /// Refresh a clean copy without writing a log entry or dropping an uncertain submission.
    pub fn reload(&mut self) -> Result<(), String> {
        self.editable()?;
        if !self.replica.lines.is_empty() {
            return Err("sync or discard the pending edits before reloading".into());
        }
        self.folder.refresh_log()?;
        self.replica.discard(self.folder.central());
        Ok(())
    }

    /// Drop pending edits and take the latest head. On release failure the edits have already been discarded.
    pub fn discard(&mut self) -> Result<u64, String> {
        self.editable()?;
        self.folder.refresh_log()?;
        self.replica.discard(self.folder.central());
        self.release(&[])
    }

    /// Submit the pending changes once. Rejections keep the working copy and its grants.
    /// An uncertain submission is retried by calling sync again on this copy, without editing it.
    /// After acceptance any error in `Synced::release` concerns only the separate release.
    pub fn sync(&mut self) -> Result<Result<Synced, Rejected>, String> {
        if self.folder.release_pending() {
            return Err("retry the pending release before syncing".into());
        }
        // A break can have removed the last grant while the local heartbeat was failing.
        if self.folder.pending_submission().is_none() && self.folder.heartbeat_health().is_err() {
            self.folder.refresh_log()?;
        }
        let result = self.replica.push_with(&mut self.folder, true)?;
        Ok(result.map(|accepted| Synced { accepted, release: self.release(&[]) }))
    }
}

fn escape_script_literals(params: &mut Value) {
    match params {
        Value::String(s) if s.starts_with(['@', '$']) => s.insert(0, s.as_bytes()[0] as char),
        Value::Array(values) => values.iter_mut().for_each(escape_script_literals),
        Value::Object(values) => values.values_mut().for_each(escape_script_literals),
        _ => {}
    }
}

/// A locally created ID may already mean something else at the head. Only GUIDs of elements
/// present at the original base can be borrowed. Include the old side of deletions and replacements.
/// A viewport only moved `along`, for its drawing to stay still, needs no borrowing: it is nobody's edit.
fn existing_changes(base: &Model, before: &Model, after: &Model, along: &crate::sheet::Along) -> BTreeSet<Guid> {
    let mut existing = BTreeSet::new();
    for id in after.diff(before).0.into_iter().filter(|id| !along.only(before, after, *id)) {
        for guid in [before.elements.guid(id), after.elements.guid(id)].into_iter().flatten() {
            if base.elements.id(guid).is_some() {
                existing.insert(guid);
            }
        }
    }
    existing
}

impl Replica {
    pub(super) fn borrow_changes(&self, folder: &mut folder::Folder, before: &Model, after: &Session) -> Result<(), String> {
        acquire(folder, &self.author, self.version, &self.base, before, after)
    }

    /// Run once, then borrow before the transaction returns and before recording any lines or results.
    pub(super) fn borrow_edit<T>(
        &mut self,
        folder: &mut folder::Folder,
        before: &Model,
        label: &str,
        run: impl FnOnce(&mut Session) -> Result<T, String>,
    ) -> Result<T, String> {
        // A clipboard-only command is absent from the log. Replay starts with no
        // clipboard, so a separate paste needs explicit text. A script can still
        // copy and paste together. Preserve the desktop clipboard for its next use.
        let clipboard = self.session.clipboard.take();
        let result = self.session.transaction(label, |session| {
            let value = run(session)?;
            acquire(folder, &self.author, self.version, &self.base, before, session)?;
            Ok(value)
        });
        if result.is_err() || self.session.clipboard.is_none() {
            self.session.clipboard = clipboard;
        }
        result
    }
}

fn acquire(folder: &mut folder::Folder, author: &str, version: u64, base: &Model, before: &Model, after: &Session) -> Result<(), String> {
    let guids = existing_changes(base, before, &after.model, &after.along());
    // Edits under existing grants remain local, including during an outage. When a new
    // grant is needed check the whole set together. Sync always checks the actual replay.
    if guids.iter().any(|guid| !folder.owns(guid)) {
        folder.lease_for_edit(author, version, &guids)?;
    }
    Ok(())
}
