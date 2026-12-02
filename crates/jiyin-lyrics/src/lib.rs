//! Lyrics as the app shows them: timed lines, word timing and the stretches
//! with nothing sung. This is a translation of MyGo Music's
//! `internal/lyrics`, including its quirks, so the stage animates the same.

use jiyin_core::{LyricLine, Lyrics};
use std::time::Duration;

/// A line of timed lyrics, with its translation if any, and when each of its
/// words is sung.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    pub at: Duration,
    pub end: Duration,
    pub text: String,
    pub translation: String,
    pub words: Vec<Word>,
}

/// A word of a line, or a character of Chinese or Japanese, with when it is
/// sung.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    pub start: Duration,
    pub end: Duration,
}

/// Reads lyrics in the LRC format: a line may carry several times, and credits
/// come as lines of their own.
pub fn parse_lrc(lrc: &str) -> Vec<Line> {
    let mut out = Vec::new();
    for raw in lrc.split('\n') {
        let stamps = lrc_times(raw);
        if stamps.is_empty() {
            continue;
        }
        let text = raw[stamps.last().unwrap().1..].trim().to_string();
        for (from, _) in stamps {
            let Some(at) = parse_stamp(&raw[from..]) else {
                continue;
            };
            out.push(Line {
                at,
                text: text.clone(),
                ..Line::default()
            });
        }
    }
    out.sort_by(|a, b| a.at.cmp(&b.at));
    out
}

/// Every `[mm:ss]`, `[mm:ss.xx]` or `[mm:ss:xx]` in a line, as the byte range
/// of the bracket and the byte where it ends.
fn lrc_times(raw: &str) -> Vec<(usize, usize)> {
    let bytes = raw.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'[' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == i + 1 || j >= bytes.len() || bytes[j] != b':' {
            i += 1;
            continue;
        }
        j += 1;
        let seconds_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == seconds_start {
            i += 1;
            continue;
        }
        if j < bytes.len() && (bytes[j] == b'.' || bytes[j] == b':') {
            j += 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
        }
        if j < bytes.len() && bytes[j] == b']' {
            out.push((i, j + 1));
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out
}

/// Parses one stamp, which must start with `[`.
fn parse_stamp(stamp: &str) -> Option<Duration> {
    let body = stamp.strip_prefix('[')?;
    let end = body.find(']')?;
    let body = &body[..end];
    let mut parts = body.splitn(3, |c| c == ':' || c == '.');
    let minutes: u64 = parts.next()?.parse().ok()?;
    let seconds: u64 = parts.next()?.parse().ok()?;
    let mut frac = Duration::ZERO;
    if let Some(frac_text) = parts.next() {
        let value: u64 = frac_text.parse().ok()?;
        frac = Duration::from_secs(value);
        for _ in 0..frac_text.len() {
            frac /= 10;
        }
    }
    Some(Duration::from_secs(minutes * 60 + seconds) + frac)
}

/// Makes the lines to show from what a source answers: its own timed lines
/// where it has them, else its LRC.
pub fn from_source(lyrics: Option<&Lyrics>) -> Vec<Line> {
    let Some(lyrics) = lyrics else {
        return Vec::new();
    };
    if lyrics.lines.is_empty() {
        return build(
            lyrics.lrc.as_deref().unwrap_or_default(),
            lyrics.translation.as_deref().unwrap_or_default(),
        );
    }
    let ms = |n: i64| Duration::from_millis(n.max(0) as u64);
    let mut out: Vec<Line> = Vec::with_capacity(lyrics.lines.len());
    for sl in &lyrics.lines {
        out.push(source_line(sl, ms));
    }
    out.retain(|line| !line.text.is_empty());
    out.sort_by(|a, b| a.at.cmp(&b.at));
    // A line without an end lasts until the next; one without words shares
    // its time among them.
    for i in 0..out.len() {
        if out[i].end <= out[i].at {
            let mut end = out[i].at + Duration::from_secs(6);
            if i + 1 < out.len() {
                end = end.min(out[i + 1].at);
            }
            out[i].end = end;
        }
        if out[i].words.is_empty() {
            out[i].words = spread_words(&out[i].text, out[i].at, out[i].end);
        }
    }
    out
}

fn source_line(sl: &LyricLine, ms: impl Fn(i64) -> Duration) -> Line {
    let mut line = Line {
        at: ms(sl.start),
        end: ms(sl.end),
        text: sl.text.clone().unwrap_or_default().trim().to_string(),
        translation: sl.translation.clone().unwrap_or_default(),
        words: Vec::new(),
    };
    for w in &sl.words {
        line.words.push(Word {
            text: w.text.clone(),
            start: ms(w.start),
            end: ms(w.end),
        });
    }
    if line.text.is_empty() {
        line.text = sl.words.iter().map(|w| w.text.as_str()).collect::<String>();
        line.text = line.text.trim().to_string();
    }
    line
}

/// Makes the lines to show from timed lines and their translation, the words
/// of each sharing its time.
pub fn build(lrc: &str, translation: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = parse_lrc(lrc)
        .into_iter()
        .filter(|l| !l.text.is_empty())
        .collect();
    for i in 0..lines.len() {
        let mut end = lines[i].at + Duration::from_secs(6);
        if i + 1 < lines.len() {
            end = end.min(lines[i + 1].at);
        }
        lines[i].end = end;
        lines[i].words = spread_words(&lines[i].text, lines[i].at, end);
    }
    // Translations go to the line nearest their time.
    for t in parse_lrc(translation) {
        if t.text.is_empty() {
            continue;
        }
        let mut best: Option<usize> = None;
        let mut best_gap = Duration::from_millis(1500);
        for (i, line) in lines.iter().enumerate() {
            let gap = line.at.abs_diff(t.at);
            if gap < best_gap {
                best = Some(i);
                best_gap = gap;
            }
        }
        if let Some(i) = best {
            if lines[i].translation.is_empty() {
                lines[i].translation = t.text;
            }
        }
    }
    lines
}

/// Splits text into words, each Chinese, Japanese or Korean character one of
/// them, and shares the time from start to end among them by their lengths,
/// for lines whose words have no times of their own.
pub fn spread_words(text: &str, start: Duration, end: Duration) -> Vec<Word> {
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, words: &mut Vec<String>| {
        if !cur.is_empty() {
            words.push(std::mem::take(cur));
        }
    };
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !cur.is_empty() {
                cur.push(' ');
                flush(&mut cur, &mut words);
            }
        } else if is_cjk(ch) {
            flush(&mut cur, &mut words);
            words.push(ch.to_string());
        } else {
            cur.push(ch);
        }
    }
    flush(&mut cur, &mut words);
    if words.is_empty() {
        return Vec::new();
    }
    let total: usize = words.iter().map(|w| w.trim().chars().count()).sum();
    // Singing takes most of the line, not the pause before the next.
    let span = end.saturating_sub(start).mul_f64(0.85);
    let mut at = start;
    let mut out = Vec::with_capacity(words.len());
    for w in &words {
        let len = w.trim().chars().count() as u32;
        let d = span * len / total.max(1) as u32;
        out.push(Word {
            text: w.clone(),
            start: at,
            end: at + d,
        });
        at += d;
    }
    out
}

fn is_cjk(ch: char) -> bool {
    matches!(ch as u32,
        0x2E80..=0x2EFF        // CJK Radicals
        | 0x3040..=0x309F      // Hiragana
        | 0x30A0..=0x30FF      // Katakana
        | 0x3130..=0x318F      // Hangul Compatibility Jamo
        | 0x3400..=0x4DBF      // CJK Extension A
        | 0x4E00..=0x9FFF      // CJK Unified Ideographs
        | 0xAC00..=0xD7AF      // Hangul Syllables
        | 0xF900..=0xFAFF      // CJK Compatibility Ideographs
        | 0x20000..=0x2FA1F    // CJK Extensions B-F
    )
}

/// Answers `"ja"` for lyrics in Japanese, any of whose lines has kana, and
/// `""` for any others, which take the app's language.
pub fn lang(lines: &[Line]) -> &'static str {
    for line in lines {
        for ch in line.text.chars() {
            if is_kana(ch) && ch != 'ー' && ch != '・' {
                return "ja";
            }
        }
    }
    ""
}

fn is_kana(ch: char) -> bool {
    matches!(ch as u32, 0x3040..=0x309F | 0x30A0..=0x30FF)
}

/// Returns the line sung at `pos`, or -1 before the first.
pub fn index(lines: &[Line], pos: Duration) -> isize {
    let mut lo = 0usize;
    let mut hi = lines.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if lines[mid].at > pos {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo as isize - 1
}

/// A stretch of a song with nothing sung: its intro, an interlude, or its
/// outro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quiet {
    pub from: Duration,
    pub to: Duration,
}

/// Returns the stretches of a song `length` long, of at least `least`, in
/// which none of `lines` is sung. Credits, as 作词 and 作曲, are not sung.
pub fn quiets(lines: &[Line], length: Duration, least: Duration) -> Vec<Quiet> {
    let mut out = Vec::new();
    let mut add = |from: Duration, to: Duration| {
        if to.saturating_sub(from) >= least {
            out.push(Quiet { from, to });
        }
    };
    let mut at = Duration::ZERO;
    let mut sung = false;
    for line in lines {
        if is_credit(&line.text) {
            continue;
        }
        add(at, line.at);
        at = at.max(line.end);
        sung = true;
    }
    if sung && !length.is_zero() {
        add(at, length);
    }
    out
}

/// What credit lines begin with.
const CREDIT_NAMES: &[&str] = &[
    "作词", "作曲", "编曲", "制作", "监制", "混音", "录音", "母带", "和声", "吉他", "贝斯",
    "鼓", "键盘", "弦乐", "出品", "发行", "OP", "SP", "词", "曲", "Lyrics", "Music",
    "Composer", "Arranger", "Producer",
];

/// Whether a line names who made the song, as "作词 : 林夕", rather than being
/// sung.
pub fn is_credit(text: &str) -> bool {
    let Some(i) = text.find([':', '：']) else {
        return false;
    };
    if i == 0 || text[..i].chars().count() > 12 {
        return false;
    }
    let head = text[..i].trim();
    CREDIT_NAMES.iter().any(|name| {
        head == *name || (name.chars().count() > 1 && head.starts_with(name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_several_times_and_fractions() {
        let lines = parse_lrc("[00:01.50][00:31.5]hello\n[01:02:03]world");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].at, Duration::from_millis(1500));
        assert_eq!(lines[1].at, Duration::from_millis(31500));
        assert_eq!(lines[2].at, Duration::from_millis(62030));
        assert_eq!(lines[0].text, "hello");
    }

    #[test]
    fn translations_go_to_the_nearest_line() {
        let lines = build("[00:01.00]a\n[00:05.00]b", "[00:01.20]甲\n[00:04.00]乙");
        assert_eq!(lines[0].translation, "甲");
        assert_eq!(lines[1].translation, "乙");
    }

    #[test]
    fn words_are_split_for_cjk() {
        let words = spread_words("你好 world", Duration::ZERO, Duration::from_secs(4));
        let texts: Vec<_> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, vec!["你", "好", "world"]);
        let end = words.last().unwrap().end.as_secs_f64();
        assert!((end - 3.4).abs() < 0.001, "{end}");
    }

    #[test]
    fn finds_the_sung_line() {
        let lines = build("[00:01.00]a\n[00:05.00]b", "");
        assert_eq!(index(&lines, Duration::ZERO), -1);
        assert_eq!(index(&lines, Duration::from_secs(2)), 0);
        assert_eq!(index(&lines, Duration::from_secs(6)), 1);
    }

    #[test]
    fn credits_are_not_sung() {
        assert!(is_credit("作词 : 林夕"));
        assert!(is_credit("Lyrics: Someone"));
        assert!(!is_credit("这是一句歌词"));
        assert!(!is_credit("词不达意的时候"));
    }
}
