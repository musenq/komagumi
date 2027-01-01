//! 英語の組み方。引用符の向き、語の分け方、フキダシに収まる行の分け方。

use crate::text::{MARK, Run, Unit, Wrap, marked, split_ruby, strokes};

/// 漢字やかなのような、全角の文字か。英語の文の中でも、日本語の書体で組む
pub fn is_wide(c: char) -> bool {
    ('\u{2E80}'..='\u{D7FF}').contains(&c) || ('\u{F900}'..='\u{FAFF}').contains(&c) || ('\u{FF00}'..).contains(&c)
}

/// まっすぐな引用符を、向きのある形にする
pub fn curl(text: &str) -> String {
    /// 前を省いた言葉。始まりの引用符ではなく、アポストロフィを付ける
    const SHORTENED: [&str; 10] = ["em", "til", "cause", "cuz", "tis", "twas", "round", "bout", "n", "kay"];
    let mut out = String::with_capacity(text.len());
    let mut before = ' ';
    for (at, c) in text.char_indices() {
        let opens = before.is_whitespace() || "([{-–—“‘".contains(before);
        let after = &text[at + c.len_utf8()..];
        out.push(match c {
            '"' if opens => '“',
            '"' => '”',
            '\'' if opens => {
                let word: String = after.chars().take_while(|c| c.is_alphabetic()).collect();
                let shortened = SHORTENED.contains(&word.to_lowercase().as_str());
                if shortened || after.starts_with(|c: char| c.is_ascii_digit()) { '’' } else { '‘' }
            }
            '\'' => '’',
            c => c,
        });
        if c != MARK {
            before = out.chars().next_back().unwrap_or(c);
        }
    }
    out
}

/// 大文字の `I` にいつも横棒が付く、内蔵の書体か
pub fn bars_every_i(font: &str) -> bool {
    ["comic", "comic-italic"].contains(&font)
}

/// 横棒の付いた `I` は「私」だけに使い、言葉の中では、高さの同じ `l` の字形にする。英語のマンガの書き方
pub fn unbar(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let capital = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| c.is_uppercase());
    let pick = |(i, c): (usize, &char)| match c {
        'I' if capital(i.checked_sub(1)) || capital(Some(i + 1)) => 'l',
        c => *c,
    };
    chars.iter().enumerate().map(pick).collect()
}

/// 行を分けてよい所で区切る。語の間と、語の中のハイフンとダッシュのあと
pub fn words(line: &str, strong: &mut bool) -> Vec<Unit> {
    let mut out = Vec::new();
    for piece in split_ruby(line) {
        let parts = strokes(&piece.text, strong);
        if piece.ruby.is_some() {
            let runs = parts.into_iter().map(|(text, on)| Run::Sideways(marked(text, on))).collect();
            out.push(Unit { runs, ruby: piece.ruby });
            continue;
        }
        let chars: Vec<(char, bool)> = parts.iter().flat_map(|(text, on)| text.chars().map(|c| (c, *on))).collect();
        let mut start = 0;
        for at in 1..=chars.len() {
            if at < chars.len() && !splits(&chars[start..at], chars[at].0) {
                continue;
            }
            let runs = chars[start..at].chunk_by(|a, b| a.1 == b.1);
            let text: String = runs.map(|r| marked(r.iter().map(|c| c.0).collect(), r[0].1)).collect();
            out.push(Unit { runs: vec![Run::Sideways(text)], ruby: None });
            start = at;
        }
    }
    out
}

/// `word` と `next` の間で、行を分けてよいか
fn splits(word: &[(char, bool)], next: char) -> bool {
    let dash = |c: char| "-–—".contains(c);
    let Some(last) = word.last().map(|c| c.0) else { return false };
    match last {
        ' ' => next != ' ',
        c if dash(c) => next.is_alphanumeric() && word.iter().any(|c| c.0.is_alphanumeric()),
        c => is_wide(c) && !"、。，．！？」』）ー".contains(next) || is_wide(next) && next.is_alphabetic(),
    }
}

/// 語を行に分ける。`measure` は、ひと続きの文字の長さ（文字の大きさを1とした値）
pub fn fold(words: Vec<Unit>, wrap: Wrap, measure: impl Fn(&Run) -> f32) -> Vec<Vec<Unit>> {
    let letters = |u: &Unit| u.chars().count() as f32;
    let length = |u: &Unit| u.runs.iter().map(&measure).sum::<f32>();
    let size: &dyn Fn(&Unit) -> f32 = if matches!(wrap, Wrap::At(_)) { &letters } else { &length };
    let all: Vec<Word> = words
        .iter()
        .map(|u| {
            let bare = Unit { runs: u.runs.iter().map(without_space).collect(), ruby: None };
            Word { full: size(u), bare: size(&bare), text: u.chars().collect::<String>().trim_end().into() }
        })
        .collect();
    let total = span(&all);
    let longest = all.iter().map(|w| w.bare).fold(0.0, f32::max);
    let cuts = match wrap {
        Wrap::Auto | Wrap::Never => vec![],
        Wrap::Balloon => {
            // 横が縦より少し長い、楕円に合う形にする
            let width = (total * 1.84).sqrt().clamp(5.5, 13.0).max(longest);
            best(&all, ((total / width + 0.35).round() as usize).max(1), true)
        }
        Wrap::Caption => {
            let width = (total * 3.4).sqrt().clamp(8.0, 20.0).max(longest);
            best(&all, (total / width).ceil() as usize, false)
        }
        Wrap::Lines(n) => best(&all, n as usize, true),
        Wrap::At(n) => {
            let most = (n as f32).max(longest);
            let fits = |cuts: &[usize]| lines(cuts, all.len()).all(|[a, b]| span(&all[a..b]) <= most);
            (1..=all.len()).map(|count| best(&all, count, false)).find(|cuts| fits(cuts)).unwrap_or_default()
        }
    };
    lines(&cuts, words.len())
        .map(|[start, end]| {
            let mut line = words[start..end].to_vec();
            if let Some(last) = line.last_mut() {
                last.runs = last.runs.iter().map(without_space).collect();
            }
            line
        })
        .collect()
}

/// 行の長さを決めるための、1つの語
struct Word {
    /// うしろの空白も入れた長さ
    full: f32,
    bare: f32,
    text: String,
}

/// 行の終わりの空白を除く
fn without_space(run: &Run) -> Run {
    let cut = |s: &String| {
        let end = s.trim_end_matches([' ', MARK]);
        // 強調の印は、対のまま残す
        let open = end.matches(MARK).count() % 2 == 1;
        if open { format!("{end}{MARK}") } else { end.to_owned() }
    };
    match run {
        Run::Sideways(s) => Run::Sideways(cut(s)),
        run => run.clone(),
    }
}

/// 1行に並べたときの長さ
fn span(words: &[Word]) -> f32 {
    words.split_last().map_or(0.0, |(last, rest)| rest.iter().map(|w| w.full).sum::<f32>() + last.bare)
}

/// 切れ目から、行ごとの始まりと終わり
fn lines(cuts: &[usize], count: usize) -> impl Iterator<Item = [usize; 2]> {
    let ends = cuts.iter().copied().chain([count]);
    let starts = std::iter::once(0).chain(cuts.iter().copied());
    starts.zip(ends).map(|(a, b)| [a, b])
}

/// `count` 行に分ける、いちばんよい切れ目。`oval` なら、真ん中の行ほど長くして、楕円に合わせる
fn best(words: &[Word], count: usize, oval: bool) -> Vec<usize> {
    let count = count.clamp(1, words.len().max(1));
    if count == 1 {
        return vec![];
    }
    // 文字のまわりの空きも入れた楕円の中で、その行の高さにある幅
    let share = |i: usize| {
        let y = ((2 * i + 1) as f32 / count as f32 - 1.0) / 1.35;
        if oval { (1.0 - y * y).sqrt() } else { 1.0 }
    };
    let unit = span(words) / (0..count).map(share).sum::<f32>();
    // costs[k][i] = 先頭からi語を、k行に分けたときの最小の点数と、最後の行の始まり
    let mut costs = vec![vec![(f32::MAX, 0); words.len() + 1]; count + 1];
    costs[0][0].0 = 0.0;
    for k in 1..=count {
        let target = unit * share(k - 1);
        for end in k..=words.len() - (count - k) {
            for start in k - 1..end {
                let before = costs[k - 1][start].0;
                if before == f32::MAX {
                    continue;
                }
                let off = span(&words[start..end]) - target;
                let breaks = if end < words.len() { reluctance(&words[end - 1].text) } else { 0.0 };
                let cost = before + off * off + breaks;
                if cost < costs[k][end].0 {
                    costs[k][end] = (cost, start);
                }
            }
        }
    }
    let (mut cuts, mut end) = (vec![], words.len());
    for k in (2..=count).rev() {
        end = costs[k][end].1;
        cuts.push(end);
    }
    cuts.reverse();
    cuts
}

/// この語のあとで行を分けるときの、好ましくなさ。文の切れ目では分けやすく、次の語に付く短い語では分けにくくする
fn reluctance(word: &str) -> f32 {
    const LEADING: [&str; 16] =
        ["a", "an", "the", "i", "my", "your", "of", "to", "in", "on", "at", "no", "mr.", "ms.", "mrs.", "dr."];
    let bare = word.trim_end_matches(['”', '’', ')']);
    let plain = word.trim_start_matches(['“', '‘', '(']).to_lowercase();
    if LEADING.contains(&plain.as_str()) {
        3.0
    } else if bare.ends_with(['.', '!', '?', '…']) {
        -3.0
    } else if bare.ends_with([',', ';', ':']) || bare.ends_with("--") || bare.ends_with('—') {
        -2.0
    } else if bare.ends_with('-') {
        3.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folded(text: &str, wrap: Wrap) -> Vec<String> {
        let mut strong = false;
        let length = |run: &Run| match run {
            Run::Sideways(s) | Run::Upright(s) | Run::TateChuYoko(s) => {
                s.chars().filter(|c| *c != MARK).count() as f32 * 0.6
            }
        };
        let lines = fold(words(text, &mut strong), wrap, length);
        lines.iter().map(|l| l.iter().flat_map(Unit::chars).collect()).collect()
    }

    #[test]
    fn quotes_turn_toward_the_words() {
        assert_eq!(curl(r#""Don't," she said. "Go!""#), "“Don’t,” she said. “Go!”");
        assert_eq!(curl("Get 'em! Back in '99, 'kay? It's 'fine'."), "Get ’em! Back in ’99, ’kay? It’s ‘fine’.");
    }

    #[test]
    fn only_the_pronoun_keeps_its_bars() {
        assert_eq!(unbar("I THINK I'M IN HAWAII"), "I THlNK I'M lN HAWAll");
    }

    #[test]
    fn a_balloon_is_widest_in_the_middle() {
        let lines = folded("I told you a hundred times, we are not taking the melon bread to the roof!", Wrap::Balloon);
        let long: Vec<_> = lines.iter().map(|l| l.chars().count()).collect();
        assert!((4..=6).contains(&long.len()), "{lines:?}");
        let most = long.iter().max().unwrap();
        assert!(long[0] < *most && long.last().unwrap() < most, "{lines:?}");
        assert!(lines.iter().all(|l| !l.starts_with(' ') && !l.ends_with(' ')), "{lines:?}");
    }

    #[test]
    fn a_word_is_not_cut() {
        assert_eq!(folded("Unbelievable!", Wrap::Lines(3)), ["Unbelievable!"]);
        assert_eq!(folded("a well-known café", Wrap::Lines(4)), ["a", "well-", "known", "café"]);
        assert_eq!(folded("one two three four", Wrap::At(9)), ["one two", "three", "four"]);
    }

    #[test]
    fn emphasis_survives_a_line_break() {
        let mut strong = false;
        let text = format!("You {MARK}really mean{MARK} it");
        let units = words(&text, &mut strong);
        let runs: Vec<_> = units.into_iter().flat_map(|u| u.runs).collect();
        let texts = ["You ".into(), format!("{MARK}really {MARK}"), format!("{MARK}mean{MARK} "), "it".into()];
        assert_eq!(runs, texts.map(Run::Sideways));
        assert!(!strong);
    }
}
