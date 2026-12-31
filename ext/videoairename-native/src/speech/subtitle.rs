//! Word timings to readable transcript and SRT cues.

use tinyasr::Word;

const MAX_CUE_CHARS: usize = 24;
const LINE_WIDTH: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f32,
    pub end: f32,
    pub text: String,
}

fn needs_space(prev: &str, word: &Word) -> bool {
    if word.join || prev.is_empty() {
        return false;
    }
    let first = word.text.chars().next().unwrap_or(' ');
    if ",.!?;:%)]}，。！？；：、）》」』".contains(first) {
        return false;
    }
    let last = prev.chars().last().unwrap_or(' ');
    !"([{（《「『".contains(last)
}

fn visible_len(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

fn append_word(text: &mut String, word: &Word) {
    let prev = text.as_str();
    if needs_space(prev, word) {
        text.push(' ');
    }
    text.push_str(word.text.trim());
}

fn hard_wrap(word: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    chars.chunks(width).map(|chunk| chunk.iter().collect()).collect()
}

/// Wraps a cue into lines of at most `width` visible chars, preferring word boundaries for spaced text.
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if text.chars().all(|c| !c.is_whitespace()) {
        let chars: Vec<char> = text.chars().collect();
        return chars.chunks(width).map(|c| c.iter().collect()).collect();
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate_len = if current.is_empty() { 0 } else { current.chars().count() + 1 } + word.chars().count();
        if candidate_len <= width {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        } else {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if word.chars().count() > width {
                let parts = hard_wrap(word, width);
                if let Some((last, rest)) = parts.split_last() {
                    lines.extend(rest.iter().cloned());
                    current = last.clone();
                }
            } else {
                current.push_str(word);
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

pub fn cues_from_words(pieces: &[Vec<Word>]) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut current = String::new();
    let mut start = 0.0_f32;
    let mut end = 0.0_f32;
    let mut last_end: Option<f32> = None;

    let flush = |cues: &mut Vec<Cue>, current: &mut String, start: f32, end: f32| {
        let text = current.trim().to_string();
        current.clear();
        if text.is_empty() {
            return;
        }
        let mut end = end.max(start);
        if end <= start {
            let len = visible_len(&text).max(1) as f32;
            end = start + (0.35 + len * 0.07).min(3.0);
        }
        let lines = wrap_text(&text, LINE_WIDTH);
        cues.push(Cue { start, end, text: lines.join("\n") });
    };

    for piece in pieces {
        for word in piece {
            let text = word.text.trim();
            if text.is_empty() {
                continue;
            }
            let mut clean_word = word.clone();
            clean_word.text = text.to_string();
            let gap = last_end.map(|e| word.start - e).unwrap_or(0.0);
            let extra_space = if current.is_empty() || !needs_space(&current, &clean_word) { 0 } else { 1 };
            let would_len = visible_len(&current) + extra_space + visible_len(text);
            if !current.is_empty() && (gap > 1.2 || would_len > MAX_CUE_CHARS) {
                flush(&mut cues, &mut current, start, end);
            }
            if current.is_empty() {
                start = word.start.max(0.0);
            }
            append_word(&mut current, &clean_word);
            end = word.end.max(end);
            last_end = Some(word.end);
        }
    }
    flush(&mut cues, &mut current, start, end);
    cues
}

pub fn format_timestamp(seconds: f32) -> String {
    let total_ms = (seconds.max(0.0) as f64 * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    format!("{:02}:{:02}:{:02},{:03}", total_s / 3600, (total_s % 3600) / 60, total_s % 60, ms)
}

impl Cue {
    pub fn srt_block(&self, index: usize) -> String {
        format!(
            "{}\n{} --> {}\n{}\n",
            index,
            format_timestamp(self.start),
            format_timestamp(self.end),
            self.text
        )
    }
}

pub fn srt_from_words(pieces: &[Vec<Word>]) -> String {
    let cues = cues_from_words(pieces);
    let mut out = String::new();
    for (i, cue) in cues.iter().enumerate() {
        out.push_str(&cue.srt_block(i + 1));
        out.push('\n');
    }
    out
}

pub fn transcript_from_words(pieces: &[Vec<Word>]) -> String {
    let mut out = String::new();
    let mut last_end: Option<f32> = None;
    for piece in pieces {
        for word in piece {
            let text = word.text.trim();
            if text.is_empty() {
                continue;
            }
            let mut clean_word = word.clone();
            clean_word.text = text.to_string();
            if let Some(prev_end) = last_end {
                if word.start - prev_end > 1.5 && !out.ends_with('\n') {
                    out.push('\n');
                } else if needs_space(out.as_str(), &clean_word) {
                    out.push(' ');
                }
            }
            out.push_str(text);
            last_end = Some(word.end);
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f32, end: f32, join: bool) -> Word {
        Word { text: text.into(), start, end, join }
    }

    #[test]
    fn chinese_chars_join_without_spaces() {
        let pieces = vec![vec![
            w("你", 0.0, 0.2, true),
            w("好", 0.2, 0.4, true),
            w("世", 0.4, 0.6, true),
            w("界", 0.6, 0.8, true),
        ]];
        assert_eq!(transcript_from_words(&pieces), "你好世界");
        let srt = srt_from_words(&pieces);
        assert!(srt.contains("00:00:00,000 --> 00:00:00,800"));
        assert!(srt.contains("你好世界"));
    }

    #[test]
    fn english_words_get_spaces_but_punctuation_does_not() {
        let pieces = vec![vec![
            w("Hello", 0.0, 0.3, false),
            w("world", 0.3, 0.6, false),
            w(".", 0.6, 0.7, false),
        ]];
        assert_eq!(transcript_from_words(&pieces), "Hello world.");
    }

    #[test]
    fn long_and_paused_speech_splits_into_multiple_cues() {
        let mut words = Vec::new();
        for i in 0..30 {
            words.push(w("汉", i as f32 * 0.1, i as f32 * 0.1 + 0.08, true));
        }
        words.push(w("pause", 10.0, 10.4, false));
        let cues = cues_from_words(&[words]);
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[0].text.replace('\n', "").chars().count(), 24);
        assert_eq!(cues[1].text, "汉".repeat(6));
        assert_eq!(cues[2].text, "pause");
    }

    #[test]
    fn wraps_spaced_text_at_word_boundaries() {
        let lines = wrap_text("the quick brown fox jumps", 16);
        assert!(lines.iter().all(|l| l.chars().count() <= 16));
        assert_eq!(lines, vec!["the quick brown", "fox jumps"]);
        assert_eq!(format_timestamp(3723.456), "01:02:03,456");
        assert_eq!(format_timestamp(-5.0), "00:00:00,000");
    }
}
