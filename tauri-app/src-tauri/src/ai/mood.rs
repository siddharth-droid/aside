//! Pulls hidden tags out of the reply stream, so they never reach the answer text or the stored history:
//! - `[mood:x]` starts each reply and becomes the orb's mood;
//! - `[remember: …]` is a note the model leaves for the memory curator (see `crate::memory`);
//! - `[point: x1 y1 x2 y2 | label]` marks something in a screen capture to light up, as a box on a
//!   0–1000 scale relative to the capture (Qwen3-VL's native grounding format; see `crate::points`).

pub const MOODS: [&str; 7] = [
    "neutral",
    "happy",
    "amused",
    "curious",
    "unsure",
    "concerned",
    "annoyed",
];

const TAG: &str = "[mood:";
const MAX_TAG: usize = 32;
const NOTE: &str = "[remember:";
const MAX_NOTE: usize = 400;
const POINT: &str = "[point:";
const MAX_POINT: usize = 120;
const GUIDE: &str = "[guide:";
const MAX_GUIDE: usize = 32;

/// Follow-along Show me state emitted by the vision model: whether another screen step follows after clicking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    Next,
    Done,
}

impl Guide {
    fn parse(body: &str) -> Option<Guide> {
        match body.trim().to_ascii_lowercase().as_str() {
            "next" | "continue" | "more" => Some(Guide::Next),
            "done" | "finish" | "finished" | "complete" => Some(Guide::Done),
            _ => None,
        }
    }
}

/// Something in a capture to light up: a box on a 0–1000 scale relative to the capture, and a short label.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub label: String,
}

impl Point {
    /// Parses `x1 y1 x2 y2 | label` (commas or spaces). Rejects boxes outside 0–1000, empty boxes, and
    /// boxes covering most of the capture (that isn't pointing at anything).
    fn parse(body: &str) -> Option<Point> {
        let (coords, label) = match body.split_once('|') {
            Some((coords, label)) => (coords, label.trim()),
            None => (body, ""),
        };
        let n: Vec<f64> = coords
            .split(|c: char| c == ',' || c.is_whitespace() || c == '(' || c == ')')
            .filter(|t| !t.is_empty())
            .map(|t| t.parse::<f64>())
            .collect::<Result<_, _>>()
            .ok()?;
        if n.len() != 4 || n.iter().any(|v| !(0.0..=1000.0).contains(v)) {
            return None;
        }
        let (x1, x2) = (n[0].min(n[2]), n[0].max(n[2]));
        let (y1, y2) = (n[1].min(n[3]), n[1].max(n[3]));
        let area = (x2 - x1) * (y2 - y1);
        if x2 - x1 < 1.0 || y2 - y1 < 1.0 || area > 0.6 * 1_000_000.0 {
            return None;
        }
        Some(Point { x1, y1, x2, y2, label: label.chars().take(40).collect() })
    }
}

/// Everything pulled out of a reply.
#[derive(Default)]
pub struct Tags {
    pub moods: Vec<String>,
    pub notes: Vec<String>,
    pub points: Vec<Point>,
    pub guide: Option<Guide>,
}

#[derive(Default)]
pub struct MoodFilter {
    pending: String,
    skip_space: bool,
}

impl MoodFilter {
    /// Feeds one chunk. Returns the text that is safe to show, and collects any complete tags.
    pub fn push(&mut self, text: &str, tags: &mut Tags) -> String {
        self.pending.push_str(text);
        let mut out = String::new();
        loop {
            let Some(start) = self.pending.find('[') else {
                let rest = std::mem::take(&mut self.pending);
                self.emit(&mut out, &rest);
                break;
            };
            let before = self.pending[..start].to_string();
            self.emit(&mut out, &before);
            let rest = self.pending[start..].to_string();
            let lower = rest.to_ascii_lowercase();

            let partial = |tag: &str| lower.len() < tag.len() && tag.starts_with(&lower);
            if partial(TAG) || partial(NOTE) || partial(POINT) || partial(GUIDE) {
                self.pending = rest;
                break;
            }
            let (prefix, max) = if lower.starts_with(TAG) {
                (TAG, MAX_TAG)
            } else if lower.starts_with(NOTE) {
                (NOTE, MAX_NOTE)
            } else if lower.starts_with(POINT) {
                (POINT, MAX_POINT)
            } else if lower.starts_with(GUIDE) {
                (GUIDE, MAX_GUIDE)
            } else {
                self.emit(&mut out, "[");
                self.pending = rest[1..].to_string();
                continue;
            };
            match rest.find(']') {
                Some(end) => {
                    let body = rest[prefix.len()..end].trim();
                    if prefix == TAG {
                        let mood = body.to_ascii_lowercase();
                        if MOODS.contains(&mood.as_str()) {
                            tags.moods.push(mood);
                        }
                        self.skip_space = true;
                    } else if prefix == POINT {
                        if let Some(point) = Point::parse(body) {
                            tags.points.push(point);
                        }
                    } else if prefix == GUIDE {
                        if let Some(guide) = Guide::parse(body) {
                            tags.guide = Some(guide);
                        }
                    } else if !body.is_empty() {
                        tags.notes.push(body.to_string());
                    }
                    self.pending = rest[end + 1..].to_string();
                }
                None if rest.len() > max => {
                    self.emit(&mut out, "[");
                    self.pending = rest[1..].to_string();
                }
                None => {
                    self.pending = rest;
                    break;
                }
            }
        }
        out
    }

    /// Releases whatever is still held at the end of the stream.
    pub fn finish(&mut self) -> String {
        let rest = std::mem::take(&mut self.pending);
        let mut out = String::new();
        self.emit(&mut out, &rest);
        out
    }

    fn emit(&mut self, out: &mut String, text: &str) {
        if self.skip_space {
            let trimmed = text.trim_start();
            if !trimmed.is_empty() {
                self.skip_space = false;
            }
            out.push_str(trimmed);
        } else {
            out.push_str(text);
        }
    }
}

/// Removes every hidden tag from a finished reply.
pub fn strip(reply: &str) -> String {
    let mut filter = MoodFilter::default();
    let mut tags = Tags::default();
    let mut out = filter.push(reply, &mut tags);
    out.push_str(&filter.finish());
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chunks: &[&str]) -> (String, Vec<String>) {
        let (out, moods, _) = run_all(chunks);
        (out, moods)
    }

    fn run_all(chunks: &[&str]) -> (String, Vec<String>, Vec<String>) {
        let (out, tags) = run_tags(chunks);
        (out, tags.moods, tags.notes)
    }

    fn run_tags(chunks: &[&str]) -> (String, Tags) {
        let mut filter = MoodFilter::default();
        let mut tags = Tags::default();
        let mut out = String::new();
        for chunk in chunks {
            out.push_str(&filter.push(chunk, &mut tags));
        }
        out.push_str(&filter.finish());
        (out, tags)
    }

    #[test]
    fn pulls_out_points_and_rejects_bad_boxes() {
        let (out, tags) = run_tags(&[
            "1. Open **File** [point: 12, 30, 60,", " 70 | File menu]\n2. Then [point: 0 0 1000 1000 | everything]",
            " and [point: 5 5 nope 9]done",
        ]);
        assert_eq!(out, "1. Open **File** \n2. Then  and done");
        assert_eq!(tags.points.len(), 1);
        assert_eq!(tags.points[0], Point { x1: 12.0, y1: 30.0, x2: 60.0, y2: 70.0, label: "File menu".into() });
    }

    #[test]
    fn pulls_out_memory_notes_split_across_chunks() {
        let (out, moods, notes) = run_all(&["[mood:happy] Done.
[rem", "ember: prefers Power", "Shell]"]);
        assert_eq!(out.trim_end(), "Done.");
        assert_eq!(moods, vec!["happy".to_string()]);
        assert_eq!(notes, vec!["prefers PowerShell".to_string()]);
    }

    #[test]
    fn strips_a_leading_tag() {
        assert_eq!(
            run(&["[mood:happy] Paris."]),
            ("Paris.".into(), vec!["happy".into()])
        );
    }

    #[test]
    fn handles_a_tag_split_across_chunks() {
        assert_eq!(
            run(&["[mo", "od:Curi", "ous]", " ", "Yes."]),
            ("Yes.".into(), vec!["curious".into()])
        );
    }

    #[test]
    fn keeps_ordinary_brackets() {
        assert_eq!(
            run(&["See [1] and [m", "ore]."]),
            ("See [1] and [more].".into(), vec![])
        );
    }

    #[test]
    fn drops_unknown_moods_but_still_strips_them() {
        assert_eq!(run(&["[mood:ecstatic]Hi"]), ("Hi".into(), vec![]));
    }

    #[test]
    fn strip_cleans_stored_replies() {
        assert_eq!(strip("[mood:unsure] Maybe."), "Maybe.");
    }

    #[test]
    fn pulls_out_guide_tags_across_chunks() {
        let (out, tags) = run_tags(&[
            "[mood:curious] Click File [point: 10 10 80 40 | File] [gui",
            "de: next]",
        ]);
        assert_eq!(out.trim_end(), "Click File");
        assert_eq!(tags.guide, Some(Guide::Next));

        let (out2, tags2) = run_tags(&["All set. [guide: done]"]);
        assert_eq!(out2.trim_end(), "All set.");
        assert_eq!(tags2.guide, Some(Guide::Done));
    }
}
