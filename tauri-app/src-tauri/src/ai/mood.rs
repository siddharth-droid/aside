//! Pulls hidden tags out of the reply stream, so they never reach the answer text or the stored history:
//! `[mood:x]`, which starts each reply and becomes the orb's mood, and `[remember: …]`, a note the model
//! leaves for the memory curator (see `crate::memory`).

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

#[derive(Default)]
pub struct MoodFilter {
    pending: String,
    skip_space: bool,
}

impl MoodFilter {
    /// Feeds one chunk. Returns the text that is safe to show, and pushes any complete, known moods
    /// and any memory notes.
    pub fn push(&mut self, text: &str, moods: &mut Vec<String>, notes: &mut Vec<String>) -> String {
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
            if partial(TAG) || partial(NOTE) {
                self.pending = rest;
                break;
            }
            let (prefix, max) = if lower.starts_with(TAG) {
                (TAG, MAX_TAG)
            } else if lower.starts_with(NOTE) {
                (NOTE, MAX_NOTE)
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
                            moods.push(mood);
                        }
                        self.skip_space = true;
                    } else if !body.is_empty() {
                        notes.push(body.to_string());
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
    let (mut moods, mut notes) = (Vec::new(), Vec::new());
    let mut out = filter.push(reply, &mut moods, &mut notes);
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
        let mut filter = MoodFilter::default();
        let (mut moods, mut notes) = (Vec::new(), Vec::new());
        let mut out = String::new();
        for chunk in chunks {
            out.push_str(&filter.push(chunk, &mut moods, &mut notes));
        }
        out.push_str(&filter.finish());
        (out, moods, notes)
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
}
