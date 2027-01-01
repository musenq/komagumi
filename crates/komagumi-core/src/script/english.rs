//! 英語の台本を読む。`PAGE ONE`、`Panel 1`、`MIA: ...`、`CAPTION: ...`、`SFX: ...` の書き方。

use super::{Heading, Line, PanelMark, Script, Turn, identified, thought};
use crate::manuscript::Shape;

/// 話す人の名前として読む、長さと語の数
const NAME: [usize; 2] = [30, 4];

pub(super) fn read(source: &str, blocks: bool) -> Script {
    let rows: Vec<String> = source.lines().map(|row| row.trim().replace("**", "")).collect();
    let raw: Vec<&str> = source.lines().map(str::trim).collect();
    let cues: Vec<_> = rows.iter().filter(|r| heading(r).is_none()).filter_map(|r| cue(r)).collect();
    // 名前が大文字の台本では、「Wide shot: the roof」のような説明を、セリフと間違えない
    let loud = cues.iter().any(|c| is_loud(c.name));
    let headed = rows.iter().any(|row| heading(row).is_some());
    // 映画の台本のように、名前だけの行の次にセリフを書く形。「OK」だけのセリフと間違えないよう、見出しのある台本だけ
    let alone = |at: usize| {
        let next = rows.get(at + 1).is_some_and(|next| !next.is_empty() && heading(next).is_none());
        (cues.is_empty() && headed && next).then(|| name_alone(&rows[at])).flatten()
    };
    let named = !cues.is_empty() || (0..rows.len()).any(|at| alone(at).is_some());

    let mut script = Script::default();
    let (mut turn, mut open, mut at) = (Turn::default(), false, 0);
    while at < rows.len() {
        let (mut row, mut written) = (rows[at].as_str(), raw[at]);
        let who = alone(at);
        at += 1;
        if row.is_empty() {
            open = false;
            continue;
        }
        if let Some((found, rest)) = heading(row) {
            open = false;
            turn.take(found);
            if rest.is_empty() {
                continue;
            }
            (row, written) = (rest, rest);
        }
        let found = if let Some(who) = who {
            // 「(beat)」のような、話し方の行は飛ばす
            while rows.get(at).is_some_and(|r| thought(r).is_some()) {
                at += 1;
            }
            let lines = rows[at.min(rows.len())..].iter().take_while(|r| !r.is_empty() && heading(r).is_none()).count();
            let text = raw[at..at + lines].join(" ");
            at += lines;
            if text.is_empty() {
                continue;
            }
            Some(who.says(&text))
        } else {
            cue(row).filter(|c| !loud || is_loud(c.name)).map(|c| c.says(c.text(written)))
        };
        let found = match found {
            Some(found) => found,
            None if open && blocks => {
                if let Some(last) = script.lines.last_mut() {
                    last.text = format!("{} {written}", last.text);
                }
                continue;
            }
            None if named || is_note(row) => {
                open = false;
                script.skipped.push(written.to_owned());
                continue;
            }
            None => match thought(row) {
                Some(text) => Line { text, shape: Some(Shape::Cloud), ..Line::default() },
                None => Line { text: unquoted(written).into(), ..Line::default() },
            },
        };
        open = true;
        script.lines.push(Line { page: turn.page, panel: turn.panel.clone(), ..found });
    }
    script
}

/// 説明とみなす書き出し
fn is_note(row: &str) -> bool {
    ["//", "#", "[", "*"].iter().any(|mark| row.starts_with(mark)) || row.to_lowercase().starts_with("note:")
}

/// セリフの前に書く、話す人
#[derive(Clone, Copy)]
struct Cue<'a> {
    name: &'a str,
    /// 「(O.S.)」のような、かっこの中
    how: &'a str,
}

/// `MIA: text`、`3. MIA (thinking): text`
fn cue(row: &str) -> Option<Cue<'_>> {
    let (head, text) = row.split_once(':')?;
    // セリフに付けた番号
    let number = head.trim_start_matches(|c: char| c.is_ascii_digit());
    let head = match number.strip_prefix(['.', ')']) {
        Some(rest) if number.len() < head.len() => rest.trim_start(),
        _ => head,
    };
    let digit = |c: char| c.is_ascii_digit();
    // 「See you at 10:30」の「:」ではない
    let clock = head.ends_with(digit) && text.starts_with(digit);
    (!text.trim().is_empty() && !clock && !is_note(row)).then(|| who(head)).flatten()
}

/// 名前だけの行
fn name_alone(row: &str) -> Option<Cue<'_>> {
    who(row).filter(|c| is_loud(c.name))
}

fn who(head: &str) -> Option<Cue<'_>> {
    let (name, how) = match head.split_once('(') {
        Some((name, how)) => (name, how.trim_end().strip_suffix(')')?),
        None => (head, ""),
    };
    let name = name.trim();
    let whole = name.chars().all(|c| c.is_alphanumeric() || " .'’#&/-".contains(c));
    let sized = name.chars().count() <= NAME[0] && name.split_whitespace().count() <= NAME[1];
    (whole && sized && name.starts_with(char::is_uppercase)).then_some(Cue { name, how })
}

fn is_loud(name: &str) -> bool {
    !name.chars().any(char::is_lowercase)
}

impl Cue<'_> {
    /// 強調の `**` を残した、セリフの所
    fn text<'a>(&self, written: &'a str) -> &'a str {
        let text = written.split_once(':').map_or(written, |t| t.1.trim());
        // `**MIA:** text` のように、名前を太くしてあるとき
        if written.starts_with("**") && text.matches("**").count() % 2 == 1 {
            return text.strip_prefix("**").map_or(text, str::trim_start);
        }
        text
    }

    /// 話す人と、かっこの中の書き方から、形を決める
    fn says(&self, text: &str) -> Line {
        let (name, how) = (self.name.to_uppercase(), self.how.to_uppercase());
        // 「CAPTION 2」のような番号と、「CAPTION - MIA」のような続きを除く
        let kind = name.trim_end_matches(|c: char| c.is_ascii_digit() || " #".contains(c));
        let kind = kind.split(" -").next().unwrap_or(kind).trim();
        let is = |names: &[&str]| names.contains(&kind);
        let text = unquoted(text);
        let (shape, text) = match thought(text) {
            Some(text) => (Some(Shape::Cloud), text),
            None => (None, text.to_owned()),
        };
        let shape = if is(&["CAPTION", "CAPTIONS", "CAP", "NARRATION", "NARRATOR", "NARR"]) {
            Some(Shape::Box)
        } else if is(&["SFX", "FX", "SOUND", "SOUND EFFECT", "SOUND FX"]) {
            Some(Shape::None)
        } else if is(&["THOUGHT", "THOUGHTS"]) || ["THOUGHT", "THINK"].iter().any(|w| how.contains(w)) {
            Some(Shape::Cloud)
        } else if ["BURST", "SHOUT", "YELL", "SCREAM"].iter().any(|w| how.contains(w)) {
            Some(Shape::Burst)
        } else {
            shape
        };
        let person = !is(&["THOUGHT", "THOUGHTS"]) && !matches!(shape, Some(Shape::Box | Shape::None));
        Line { speaker: person.then(|| self.name.to_owned()), text, shape, ..Line::default() }
    }
}

/// 全体を囲む引用符を除く
fn unquoted(text: &str) -> &str {
    let inner = [('"', '"'), ('“', '”')].into_iter().find_map(|(a, b)| text.strip_prefix(a)?.strip_suffix(b));
    inner.filter(|t| !t.is_empty() && !t.contains(['"', '“', '”'])).unwrap_or(text)
}

/// `PAGE ONE (5 PANELS)`、`Panel 1.` などの見出しと、その後ろの文
fn heading(row: &str) -> Option<(Heading, &str)> {
    if let Some(found) = identified(row) {
        return Some((found, ""));
    }
    let mut rest = row.trim_start_matches(|c: char| "#*=-–—[( \t".contains(c));
    let mut found = Heading::default();
    loop {
        if let (None, None, Some((n, after))) = (found.page, &found.panel, numbered(rest, &["pages", "page"])) {
            (found.page, rest) = (Some(n), after);
        } else if let (None, Some((n, after))) = (&found.panel, numbered(rest, &["panel"])) {
            (found.panel, rest) = (Some(PanelMark::Nth(n as usize)), after);
        } else {
            break;
        }
        // 「Page 2 of the letter is missing.」のような、ふつうの文
        let trimmed = rest.trim_start_matches(|c: char| ".:,-–—*=#)]| \t".contains(c));
        if rest.starts_with(' ') && trimmed.starts_with(char::is_lowercase) {
            return None;
        }
        rest = trimmed;
    }
    (found.page.is_some() || found.panel.is_some()).then(|| (found, if is_count(rest) { "" } else { rest }))
}

/// 「(5 PANELS)」のような、コマの数や、ページの並びの書き添え
fn is_count(rest: &str) -> bool {
    let plain = rest.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let words: Vec<_> = plain.split_whitespace().collect();
    match words.as_slice() {
        [n, "panel" | "panels"] => number(n).is_some(),
        ["splash" | "spread"] | ["splash" | "full" | "double", "page" | "spread"] => true,
        ["double", "page", "spread"] | ["double-page", "spread"] => true,
        _ => false,
    }
}

/// 名前のあとの番号と、その後ろ。「PAGES 2-3」は、最初の番号にする
fn numbered<'a>(text: &'a str, names: &[&str]) -> Option<(u32, &'a str)> {
    let rest = names.iter().find_map(|name| {
        let head = text.get(..name.len())?;
        head.eq_ignore_ascii_case(name).then(|| &text[name.len()..])
    })?;
    let rest = rest.strip_prefix(' ')?.trim_start_matches([' ', '#']);
    let word = |text: &'a str| {
        let end = text.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(text.len());
        (&text[..end], &text[end..])
    };
    let (first, after) = word(rest);
    let n = number(first)?;
    // 「TWENTY-TWO」と「2-3」
    if let Some(next) = after.strip_prefix(['-', '–', ' ']) {
        let (second, end) = word(next);
        let more = number(second);
        if let Some(one) =
            more.filter(|one| *one < 10 && n >= 20 && n % 10 == 0 && !first.starts_with(|c: char| c.is_ascii_digit()))
        {
            return Some((n + one, end));
        }
        if more.is_some() && !after.starts_with(' ') {
            return Some((n, end));
        }
    }
    Some((n, after))
}

/// `3` か `three`
fn number(word: &str) -> Option<u32> {
    const ONES: [&str; 19] = [
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let word = word.to_lowercase();
    let at = |list: &[&str]| list.iter().position(|w| *w == word).map(|i| i as u32);
    let digits = word.parse().ok().filter(|n| *n > 0);
    digits.or_else(|| at(&ONES).map(|i| i + 1)).or_else(|| at(&TENS).map(|i| (i + 2) * 10))
}

#[cfg(test)]
mod tests {
    use super::super::{PageMark, read};
    use super::*;

    fn told(source: &str, blocks: bool) -> Vec<String> {
        let show = |l: &Line| {
            let page = if let PageMark::Number(n) = l.page { n.to_string() } else { "-".into() };
            let panel = if let Some(PanelMark::Nth(n)) = l.panel { n.to_string() } else { "-".into() };
            let shape = l.shape.map_or("", |s| s.name());
            format!("{page}/{panel} {}|{shape}|{}", l.speaker.as_deref().unwrap_or(""), l.text)
        };
        read(source, blocks).lines.iter().map(show).collect()
    }

    #[test]
    fn a_comic_script_is_read() {
        let source = "PAGE ONE (3 PANELS)\n\nPanel 1. Wide shot of the school.\n\nCAPTION: Lunch break.\n\
            MIA: This is the **best** melon bread!\n\nPanel 2\nKen looks away: he is bored.\n\
            KEN (thinking): Not again...\n2. KEN (O.S.): \"You said that yesterday.\"\nSFX: GRRR\n\n\
            PAGE TWENTY-TWO - FIVE PANELS\nPANEL THREE: Rain.\nMR. LEE (shouting): Get down!\n";
        let lines = [
            "1/1 |box|Lunch break.",
            "1/1 MIA||This is the **best** melon bread!",
            "1/2 KEN|cloud|Not again...",
            "1/2 KEN||You said that yesterday.",
            "1/2 |none|GRRR",
            "22/3 MR. LEE|burst|Get down!",
        ];
        assert_eq!(told(source, false), lines);
        assert_eq!(read(source, false).skipped, ["Wide shot of the school.", "Ken looks away: he is bored.", "Rain."]);
    }

    #[test]
    fn names_on_their_own_lines_are_read() {
        let source = "PAGES 2-3\nPANEL 1\nThe roof.\n\nMIA\n(softly)\nIt's raining.\nAgain.\n\nKEN\nRun!";
        assert_eq!(told(source, false), ["2/1 MIA||It's raining. Again.", "2/1 KEN||Run!"]);
        assert_eq!(read(source, false).skipped, ["The roof."]);
    }

    #[test]
    fn plain_english_lines_are_speeches() {
        let source = "OK\nPage 2 of the letter is missing.\nSee you at 10:30\n(I wonder...)\n**Mia:** Hi!";
        assert_eq!(
            told("OK\nPage 2 of the letter is missing.\nSee you at 10:30\n(I wonder...)", false),
            ["-/- ||OK", "-/- ||Page 2 of the letter is missing.", "-/- ||See you at 10:30", "-/- |cloud|I wonder...",]
        );
        assert_eq!(told(source, false), ["-/- Mia||Hi!"]);
        assert_eq!(told("Mia: One\ntwo\n\nKen: Three", true), ["-/- Mia||One two", "-/- Ken||Three"]);
    }
}
