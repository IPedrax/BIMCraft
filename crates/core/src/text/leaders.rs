//! Leaders belong to the note. An automatic shoulder follows the lettering, an explicit one stays with its target.

use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::model::{MAX_POINTS, Note, point};

/// Coordinates in the note's view, including paper coordinates on a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Leader {
    Point(P2),
    Bent { end: P2, elbow: P2 },
}

impl Leader {
    pub fn end(self) -> P2 {
        match self {
            Self::Point(p) | Self::Bent { end: p, .. } => p,
        }
    }

    pub fn elbow(self) -> Option<P2> {
        match self {
            Self::Point(_) => None,
            Self::Bent { elbow, .. } => Some(elbow),
        }
    }
}

impl Note {
    /// One iterator for old notes and new, in the order in which the leaders were added.
    pub fn leaders(&self) -> impl Iterator<Item = Leader> + '_ {
        self.leader.into_iter().map(Leader::Point).chain(self.leaders.iter().copied())
    }

    pub(crate) fn leader_points(&self) -> impl Iterator<Item = P2> + '_ {
        self.leaders().flat_map(|l| std::iter::once(l.end()).chain(l.elbow()))
    }

    pub(crate) fn check_leaders(&self, who: &str) -> Result<(), String> {
        if self.leader.is_some() && !self.leaders.is_empty() {
            return Err(format!("{who}: give either `leader` or `leaders`"));
        }
        if self.leaders.len() > MAX_POINTS {
            return Err(format!("{who}: a note takes at most {MAX_POINTS} leaders"));
        }
        for p in self.leader_points() {
            point(&format!("{who} leader"), p)?;
        }
        Ok(())
    }

    pub(crate) fn map_leaders(&mut self, f: impl Fn(P2) -> P2) {
        self.leader = self.leader.map(&f);
        for l in &mut self.leaders {
            *l = match *l {
                Leader::Point(p) => Leader::Point(f(p)),
                Leader::Bent { end, elbow } => Leader::Bent { end: f(end), elbow: f(elbow) },
            };
        }
    }
}
