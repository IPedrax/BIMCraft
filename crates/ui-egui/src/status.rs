//! The status box's text as a layout job: folder paths named in the message become underlined links, and a pointer on a
//! link is matched to its folder through the glyphs of the laid-out message.

use std::ops::Range;
use std::path::PathBuf;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontId, Galley, Stroke, Vec2};

/// How long a message in the box over the views is shown, counted only while the user is at work: [`NoteClock::tick`].
#[derive(Default)]
pub(crate) struct NoteClock {
    /// The message the count is of.
    text: String,
    /// Seconds it has been shown with the user at work.
    age: f64,
    /// When the user last moved the pointer or pressed anything, in the window's time.
    input: f64,
    /// A message that stays until it is dismissed, as a save that failed: work may be lost while it goes unread.
    stays: Option<String>,
}

impl NoteClock {
    /// A note's seconds before any for its length.
    const NOTE: f64 = 4.0;
    /// An error's: it says why something didn't happen, and is read more slowly.
    const ERROR: f64 = 6.0;
    /// Seconds a character adds, and the most a message is given.
    const PER_CHAR: f64 = 0.05;
    const MOST: f64 = 20.0;
    /// How long after the last input the user still counts as at work.
    const AT_WORK: f64 = 2.0;
    /// The most one frame counts: a frame that hung is no time the message was read in.
    const FRAME: f64 = 0.1;
    /// What a message has left, at least, once the pointer is off it.
    const AFTER_HELD: f64 = 1.5;

    /// The seconds at work `text` is shown for.
    pub(crate) fn lasts(text: &str, error: bool) -> f64 {
        let base = if error { Self::ERROR } else { Self::NOTE };
        (base + text.chars().count() as f64 * Self::PER_CHAR).min(Self::MOST)
    }

    /// The message shown now stays until it is dismissed or another takes its place.
    pub(crate) fn stay(&mut self, text: &str) {
        self.stays = Some(text.to_string());
    }

    /// Whether the user counts as at work at `now`, so the box is worth another frame soon.
    pub(crate) fn counting(&self, now: f64) -> bool {
        self.stays.is_none() && now - self.input <= Self::AT_WORK
    }

    /// A frame with `text` shown (none when empty): whether its time is up. `input` is the user doing anything this
    /// frame; `held` keeps it, as the pointer on it or what it speaks of still being there. Time counts only while the
    /// user is at work, so a message that came up with nobody there is still there when they are back.
    pub(crate) fn tick(&mut self, text: &str, error: bool, now: f64, dt: f64, input: bool, held: bool) -> bool {
        if text != self.text {
            self.text = text.to_string();
            self.age = 0.0;
            self.input = now;
            if self.stays.as_deref() != Some(text) {
                self.stays = None;
            }
        }
        if text.is_empty() || self.stays.is_some() {
            return false;
        }
        if input {
            self.input = now;
        }
        let lasts = Self::lasts(text, error);
        if held {
            self.age = self.age.min(lasts - Self::AFTER_HELD);
            return false;
        }
        if now - self.input <= Self::AT_WORK {
            self.age += dt.clamp(0.0, Self::FRAME);
        }
        self.age >= lasts
    }
}

/// Byte range in the message and the folder it opens.
pub(crate) type LinkSpan = (Range<usize>, PathBuf);

/// Whether `c` can be part of a path, so a path boundary is not crossed.
fn path_char(c: char) -> bool {
    c == '/' || c == '\\' || c.is_alphanumeric() || c == '_' || c == '-'
}

/// Finds each folder's displayed path in `text` as a whole path, sorted by position and non-overlapping.
///
/// A shorter path that is a prefix of a longer one loses to it, and an occurrence next to a path character
/// (`/tmp/a` in `/tmp/a/plan.pdf` or `/tmp/ab`) is not a link.
pub(crate) fn link_spans(text: &str, folders: &[PathBuf]) -> Vec<LinkSpan> {
    let mut found: Vec<LinkSpan> = Vec::new();
    for folder in folders {
        let needle = folder.display().to_string();
        if needle.is_empty() {
            continue;
        }
        for (start, _) in text.match_indices(&needle) {
            let end = start + needle.len();
            let before = text[..start].chars().next_back();
            let after = text[end..].chars().next();
            if before.is_some_and(path_char) || after.is_some_and(path_char) {
                continue;
            }
            found.push((start..end, folder.clone()));
        }
    }
    found.sort_by(|a, b| a.0.start.cmp(&b.0.start).then_with(|| b.0.len().cmp(&a.0.len())));
    let mut spans: Vec<LinkSpan> = Vec::new();
    for (range, folder) in found {
        if spans.last().is_some_and(|(last, _)| range.start < last.end) {
            continue;
        }
        spans.push((range, folder));
    }
    spans
}

/// Lays the message out as one job, with its link spans in `link_color` and underlined.
pub(crate) fn layout_job(text: &str, spans: &[LinkSpan], font: FontId, color: Color32, link_color: Color32, wrap_width: f32) -> LayoutJob {
    let plain = TextFormat { font_id: font, color, ..Default::default() };
    let link = TextFormat { color: link_color, underline: Stroke::new(1.0, link_color), ..plain.clone() };
    let mut job = LayoutJob::default();
    let mut at = 0;
    for (range, _) in spans {
        if range.start > at {
            job.append(&text[at..range.start], 0.0, plain.clone());
        }
        job.append(&text[range.clone()], 0.0, link.clone());
        at = range.end;
    }
    job.append(&text[at..], 0.0, plain);
    job.wrap.max_width = wrap_width;
    job.halign = Align::LEFT;
    job
}

/// The folder whose link glyph lies under `pos`, in the galley's own coordinates.
pub(crate) fn link_at(galley: &Galley, pos: Vec2, spans: &[LinkSpan]) -> Option<PathBuf> {
    if spans.is_empty() {
        return None;
    }
    let mut byte = 0usize;
    for placed in &galley.rows {
        let offset = placed.pos.to_vec2();
        for glyph in &placed.row.glyphs {
            let end = byte + glyph.chr.len_utf8();
            let rect = glyph.logical_rect().translate(offset);
            if pos.x >= rect.left()
                && pos.x <= rect.right()
                && pos.y >= rect.top()
                && pos.y <= rect.bottom()
                && let Some((_, folder)) = spans.iter().find(|(range, _)| byte < range.end && end > range.start)
            {
                return Some(folder.clone());
            }
            byte = end;
        }
        if placed.ends_with_newline {
            byte += 1;
        }
    }
    None
}

/// The rectangle of the glyph at byte `byte` of the laid-out text, in the galley's own coordinates.
#[cfg(test)]
pub(crate) fn glyph_rect(galley: &Galley, byte_index: usize) -> Option<egui::Rect> {
    let mut byte = 0usize;
    for placed in &galley.rows {
        let offset = placed.pos.to_vec2();
        for glyph in &placed.row.glyphs {
            let end = byte + glyph.chr.len_utf8();
            if (byte..end).contains(&byte_index) {
                return Some(glyph.logical_rect().translate(offset));
            }
            byte = end;
        }
        if placed.ends_with_newline {
            byte += 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `frames` frames a tenth of a second apart from `now` on; the time when it went, if it did.
    fn run(c: &mut NoteClock, text: &str, error: bool, mut now: f64, frames: usize, input: bool, held: bool) -> Option<f64> {
        for _ in 0..frames {
            now += 0.1;
            if c.tick(text, error, now, 0.1, input, held) {
                return Some(now);
            }
        }
        None
    }

    #[test]
    fn a_message_is_shown_for_its_length_of_time_at_work() {
        let mut c = NoteClock::default();
        let gone = run(&mut c, "Copied.", false, 0.0, 1000, true, false).unwrap();
        assert!((4.0..5.0).contains(&gone), "{gone}");
        let mut c = NoteClock::default();
        let text = "Pictures go in floor plans, sections, elevations, drafting views and sheets: open one, then paste.";
        let gone = run(&mut c, text, true, 0.0, 1000, true, false).unwrap();
        assert!((10.0..12.0).contains(&gone), "{gone}");
        assert!(NoteClock::lasts(&"x".repeat(5000), true) <= 20.0);
    }

    #[test]
    fn time_away_and_a_frame_that_hung_do_not_count() {
        let mut c = NoteClock::default();
        assert_eq!(run(&mut c, "Copied.", false, 0.0, 10_000, false, false), None, "nobody there");
        let mut c = NoteClock::default();
        assert!(!c.tick("Copied.", false, 0.0, 0.0, true, false));
        assert!(!c.tick("Copied.", false, 60.0, 60.0, true, false), "one long frame is a tenth of a second");
    }

    #[test]
    fn a_new_message_starts_again_and_one_held_or_told_to_stay_does_not_go() {
        let mut c = NoteClock::default();
        assert_eq!(run(&mut c, "Copied.", false, 0.0, 30, true, false), None);
        assert_eq!(run(&mut c, "Pasted.", false, 3.0, 30, true, false), None, "its own time from the start");
        assert_eq!(run(&mut c, "Pasted.", false, 6.0, 1000, true, true), None, "held");
        let gone = run(&mut c, "Pasted.", false, 106.0, 1000, true, false).unwrap();
        assert!((107.4..107.8).contains(&gone), "a moment more once let go: {gone}");
        c.tick("Could not save.", true, 200.0, 0.1, true, false);
        c.stay("Could not save.");
        assert_eq!(run(&mut c, "Could not save.", true, 200.0, 10_000, true, false), None);
        assert!(run(&mut c, "Copied.", false, 2000.0, 1000, true, false).is_some(), "the next one goes as any");
    }

    fn folder(path: &str) -> PathBuf {
        PathBuf::from(path)
    }

    #[test]
    fn link_spans_finds_paths_at_the_edges_and_before_punctuation() {
        let text = "Exported Sample House.pdf to /home/kat.";
        let spans = link_spans(text, &[folder("/home/kat")]);
        assert_eq!(spans, vec![(29..38, folder("/home/kat"))]);
        assert_eq!(&text[29..38], "/home/kat");

        let text = "Scripts are now kept in /home/kat/pyaddins/scripts";
        let spans = link_spans(text, &[folder("/home/kat/pyaddins/scripts")]);
        assert_eq!(spans, vec![(24..50, folder("/home/kat/pyaddins/scripts"))]);

        let text = "Export cancelled: 2 files written to /tmp/out before it stopped.";
        let spans = link_spans(text, &[folder("/tmp/out")]);
        assert_eq!(spans, vec![(37..45, folder("/tmp/out"))]);

        let text = "Couldn't export: /tmp/out: Permission denied";
        let spans = link_spans(text, &[folder("/tmp/out")]);
        assert_eq!(spans, vec![(17..25, folder("/tmp/out"))]);

        for punctuation in [".", ",", ")", " (PDF)", "\nnext"] {
            let text = format!("Saved to /tmp/out{punctuation}");
            let spans = link_spans(&text, &[folder("/tmp/out")]);
            assert_eq!(spans.len(), 1, "{text:?}");
            assert_eq!(&text[spans[0].0.clone()], "/tmp/out");
        }
        let text = "/tmp/out at the start";
        let spans = link_spans(text, &[folder("/tmp/out")]);
        assert_eq!(spans, vec![(0..8, folder("/tmp/out"))]);
    }

    #[test]
    fn link_spans_keeps_spaces_and_unicode_in_paths() {
        let path = "/home/kat/My Exports/Проект";
        let text = "Exported plan.pdf to /home/kat/My Exports/Проект.";
        let spans = link_spans(text, &[folder(path)]);
        assert_eq!(spans, vec![(21..21 + path.len(), folder(path))]);
        assert_eq!(&text[spans[0].0.clone()], path);
    }

    #[test]
    fn link_spans_ignores_paths_that_are_only_part_of_a_longer_path() {
        let p = folder("/tmp/a");
        assert!(link_spans("Exported to /tmp/a/plan.pdf.", std::slice::from_ref(&p)).is_empty());
        assert!(link_spans("Saved in /tmp/ab.", std::slice::from_ref(&p)).is_empty());
        assert!(link_spans("logs in /var/tmp/a.", std::slice::from_ref(&p)).is_empty());
        assert!(link_spans("See /tmp/a-x here.", std::slice::from_ref(&p)).is_empty());
        assert!(link_spans("Empty folders", &[folder("")]).is_empty());
        assert!(link_spans("Exported to /tmp/b.", &[p]).is_empty());
    }

    #[test]
    fn link_spans_handles_repeats_several_folders_and_nested_paths_deterministically() {
        let text = "Moved /tmp/a and /tmp/b, then /tmp/a again.";
        let spans = link_spans(text, &[folder("/tmp/b"), folder("/tmp/a")]);
        let starts: Vec<usize> = spans.iter().map(|(r, _)| r.start).collect();
        let mut sorted = starts.clone();
        sorted.sort_unstable();
        assert_eq!(starts, sorted, "sorted by position");
        assert_eq!(spans.len(), 3, "{spans:?}");
        assert!(spans.iter().all(|(_, f)| f == &folder("/tmp/a") || f == &folder("/tmp/b")));

        // The longer path wins over its prefix.
        let text = "Kept in /tmp/work and /tmp.";
        let spans = link_spans(text, &[folder("/tmp"), folder("/tmp/work")]);
        assert_eq!(spans, vec![(8..17, folder("/tmp/work")), (22..26, folder("/tmp"))]);

        // The same folder twice is one span only.
        let spans = link_spans("Exported to /tmp/out.", &[folder("/tmp/out"), folder("/tmp/out")]);
        assert_eq!(spans.len(), 1);
    }

    #[test]
    fn with_folder_adds_only_present_paths_once() {
        let status = crate::Status { text: "Exported plan.pdf to /tmp/out.".into(), error: false, folders: Vec::new() };
        let status = status.with_folder(folder("/tmp/out"));
        assert_eq!(status.folders, vec![folder("/tmp/out")]);
        let status = status.with_folder(folder("/tmp/out"));
        assert_eq!(status.folders, vec![folder("/tmp/out")], "no duplicates");
        let status = status.with_folder(folder("/tmp/elsewhere"));
        assert_eq!(status.folders, vec![folder("/tmp/out")], "a path absent from the text is not added");
        assert_eq!(status.text, "Exported plan.pdf to /tmp/out.");
        assert!(!status.error);

        let status = crate::Status { text: "Saved to /tmp/out".into(), error: true, folders: Vec::new() }.with_folder(folder(""));
        assert!(status.folders.is_empty(), "an empty displayed path is ignored");
        assert!(crate::Status::default().folders.is_empty());
    }

    #[test]
    fn link_at_finds_the_folder_under_a_glyph_and_none_elsewhere() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let text = "Exported plan.pdf to /tmp/out.";
        let spans = link_spans(text, &[folder("/tmp/out")]);
        let job = layout_job(text, &spans, FontId::monospace(14.0), Color32::WHITE, Color32::LIGHT_BLUE, 380.0);
        let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
        let (range, _) = &spans[0];
        for byte in [range.start, (range.start + range.end) / 2, range.end - 1] {
            let rect = glyph_rect(&galley, byte).expect("the glyph");
            assert_eq!(link_at(&galley, rect.center().to_vec2(), &spans), Some(folder("/tmp/out")), "byte {byte}");
        }
        let plain = glyph_rect(&galley, 0).expect("the first glyph");
        assert_eq!(link_at(&galley, plain.center().to_vec2(), &spans), None);
        let dot = glyph_rect(&galley, text.len() - 1).expect("the full stop");
        assert_eq!(link_at(&galley, dot.center().to_vec2(), &spans), None);
        assert_eq!(link_at(&galley, plain.center().to_vec2(), &[]), None);
    }
}
