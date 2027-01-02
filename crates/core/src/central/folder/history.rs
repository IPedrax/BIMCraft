//! Historical model reads and revision issues from the immutable log.

use super::*;
use serde_json::{Map, Value};

/// One version at which a revision became issued.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueRecord {
    pub version: u64,
    pub revision: Guid,
    pub author: String,
    pub description: String,
    pub system: String,
    /// The project revision number at issue time. Sheet-specific numbers are in the issued model.
    pub number: String,
}

pub(super) struct IssueIndex {
    version: u64,
    previous: String,
    // Only the three settings used by Model::revision_numbers are kept here.
    numbering: Model,
    records: Vec<IssueRecord>,
}

impl<S: Share> Folder<S> {
    /// The issues through a verified version, oldest first. Reissuing the same
    /// revision records another issue. Imported issued rows enter the history when reissued.
    pub fn issue_history(&self, through: u64) -> Result<Vec<IssueRecord>, String> {
        self.check_history_version(through)?;
        if through == 0 {
            return Ok(Vec::new());
        }
        let mut cache = self.issue_index.lock().map_err(|_| "the central issue index is unavailable")?;
        let index = match &mut *cache {
            Some(index) => index,
            cache => {
                let Restored { central, previous, .. } = Self::checkpoint(&self.share, 0)?.ok_or("missing central snapshot 0")?;
                let model = central.head();
                let mut numbering = Model::new("");
                numbering.revisions = model.revisions.clone();
                numbering.revision_numberings = model.revision_numberings.clone();
                numbering.revisions_by_sheet = model.revisions_by_sheet;
                cache.insert(IssueIndex { version: 0, previous, numbering, records: Vec::new() })
            }
        };
        if through > index.version {
            let mut numbering = index.numbering.clone();
            let mut issues = Vec::new();
            let head = self.version();
            self.walk_history(index.version, head, index.previous.clone(), &self.previous, |change| {
                record_issues(&mut numbering, change, &mut issues)
            })?;
            index.version = head;
            index.previous.clone_from(&self.previous);
            index.numbering = numbering;
            index.records.extend(issues);
        }
        let end = index.records.partition_point(|record| record.version <= through);
        Ok(index.records[..end].to_vec())
    }

    /// Read the exact model at any verified folder version, including versions
    /// outside in-memory retention. Apply recorded deltas without rerunning commands.
    pub fn model_at_version(&self, version: u64) -> Result<Arc<Model>, String> {
        self.check_history_version(version)?;
        if let Some(model) = self.central.model_at(version) {
            return Ok(model);
        }

        let mut checkpoint_version = version - version % EVERY;
        let restored = loop {
            if let Some(restored) = Self::checkpoint(&self.share, checkpoint_version)? {
                break restored;
            }
            checkpoint_version = checkpoint_version.checked_sub(EVERY).ok_or("missing central snapshot 0")?;
        };
        let mut model = restored.central.head();
        if checkpoint_version == version {
            return Ok(model);
        }

        let (end, anchor) = self.history_anchor(version)?;
        self.walk_history(checkpoint_version, end, restored.previous, &anchor, |change| {
            if change.version <= version {
                model = self.apply_change(&model, &change)?;
            }
            Ok(())
        })?;
        Ok(model)
    }

    fn check_history_version(&self, version: u64) -> Result<(), String> {
        if version > self.version() {
            return Err(format!("central version {version} is beyond the verified version {}", self.version()));
        }
        Ok(())
    }

    /// Authenticate a historical interval against the next checkpoint's log anchor
    /// or the already verified head. The reader needs no later project or linked files.
    fn history_anchor(&self, version: u64) -> Result<(u64, String), String> {
        if let Some(next) = (version - version % EVERY).checked_add(EVERY) {
            for v in (next..self.version()).step_by(EVERY as usize) {
                if let Some(checkpoint) = Self::checkpoint_record(&self.share, v)? {
                    return Ok((v, checkpoint.anchor));
                }
            }
        }
        Ok((self.version(), self.previous.clone()))
    }

    fn walk_history(
        &self,
        from: u64,
        through: u64,
        mut previous: String,
        anchor: &str,
        mut visit: impl FnMut(Changeset) -> Result<(), String>,
    ) -> Result<(), String> {
        for version in (from..through).map(|v| v + 1) {
            let bytes = self.winner(&log(version)).map_err(|err| format!("missing central log version {version}: {err}"))?;
            let entry = Entry::parse(&bytes, version, Some(&previous))?;
            visit(entry.change)?;
            previous = hash(&bytes);
        }
        if previous != anchor {
            return Err(format!("broken central hash chain at version {through}"));
        }
        Ok(())
    }
}

fn setting<T: DeserializeOwned>(settings: &Map<String, Value>, key: &str, version: u64) -> Result<Option<T>, String> {
    settings
        .get(key)
        .map(|value| T::deserialize(value).map_err(|why| format!("central version {version} has invalid {key}: {why}")))
        .transpose()
}

fn record_issues(model: &mut Model, change: Changeset, out: &mut Vec<IssueRecord>) -> Result<(), String> {
    let Some(Delta::Settings { settings, .. }) = change.delta.as_deref() else { return Ok(()) };
    let version = change.version;
    if let Some(numberings) = setting(settings, "revision_numberings", version)? {
        model.revision_numberings = numberings;
    }
    if let Some(by_sheet) = setting(settings, "revisions_by_sheet", version)? {
        model.revisions_by_sheet = by_sheet;
    }
    let Some(revisions) = setting(settings, "revisions", version)? else { return Ok(()) };
    let previously_issued: BTreeSet<Guid> = model.revisions.iter().filter(|r| r.issued).map(|r| r.guid).collect();
    model.revisions = revisions;
    let issued_now = |r: &crate::revisions::Revision| r.issued && !previously_issued.contains(&r.guid);
    if model.revisions.iter().any(issued_now) {
        for (r, number) in model.revisions.iter().zip(model.revision_numbers()).filter(|(r, _)| issued_now(r)) {
            out.push(IssueRecord {
                version,
                revision: r.guid,
                author: change.author.clone(),
                description: r.description.clone(),
                system: r.system.clone(),
                number,
            });
        }
    }
    Ok(())
}
