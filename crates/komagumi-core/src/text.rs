//! 縦書きの組版。原稿の改行をそのまま使い、改行のない長い文だけを禁則を守って折る。

use harfrust::{Buffer, Direction, Language, Script, ShapeOptions, ShaperFont, Tag};

use crate::font::Font;
use crate::phrase::{self, Joint};
use crate::scene::Glyph;

/// 縦書きの1行の中で、向きが同じひと続きの文字
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    /// 日本語。縦書き用の字形で上から並べる
    Upright(String),
    /// 縦中横。1文字分の高さに横に並べる
    TateChuYoko(String),
    /// 欧文。右に90度寝かせる
    Sideways(String),
}

pub fn split_runs(line: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let ascii = |c: char| c.is_ascii() && !c.is_ascii_control();
        let take = |f: &dyn Fn(char) -> bool| rest.find(|c| !f(c)).unwrap_or(rest.len());
        let (end, kind): (usize, fn(String) -> Run) = if !ascii(first) {
            (take(&|c| !ascii(c)), Run::Upright)
        } else {
            let all = take(&ascii);
            let digits = take(&|c| c.is_ascii_digit());
            let marks = take(&|c| c == '!' || c == '?');
            let initials = take(&|c| c.is_ascii_uppercase() || c.is_ascii_digit());
            // 欧文の一部ではない、短い数字と感嘆符・疑問符だけを横に並べる
            if (1..=3).contains(&digits) && (digits == all || rest[digits..].starts_with(['!', '?'])) {
                (digits, Run::TateChuYoko)
            } else if (1..=3).contains(&marks) {
                (marks, Run::TateChuYoko)
            } else if (2..=3).contains(&initials) && (initials == all || rest[initials..].starts_with(['!', '?'])) {
                // AI、SF、3Dのような短い略語は、全角にして1文字ずつ立てる
                let wide = rest[..initials].chars().filter_map(|c| char::from_u32(c as u32 + 0xFEE0)).collect();
                runs.push(Run::Upright(wide));
                rest = &rest[initials..];
                continue;
            } else {
                // 語の最後の「!?」は欧文から切り離す
                let word = rest[..all].trim_end_matches(['!', '?']).len();
                (if word == 0 { all } else { word }, Run::Sideways)
            }
        };
        runs.push(kind(rest[..end].to_string()));
        rest = &rest[end..];
    }
    runs
}

/// 青空文庫形式のルビで区切った文字列。`ruby`は読み
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub ruby: Option<String>,
}

/// `｜漢字《かんじ》` と `漢字《かんじ》` を読み分ける。形になっていない記号は、ただの文字として残す
pub fn split_ruby(line: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut plain = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('《') {
        let after = open + '《'.len_utf8();
        let Some(close) = rest[after..].find('》') else { break };
        let (before, ruby) = (&rest[..open], &rest[after..after + close]);
        let end = after + close + '》'.len_utf8();
        // 「｜」があればそこから、なければ直前に続く漢字が親文字
        let (head, base) = match before.rfind('｜') {
            Some(bar) => (&before[..bar], &before[bar + '｜'.len_utf8()..]),
            None => before.split_at(before.trim_end_matches(|c| class(c) == Class::Kanji).len()),
        };
        if base.is_empty() || ruby.is_empty() {
            plain.push_str(&rest[..end]);
        } else {
            plain.push_str(head);
            if !plain.is_empty() {
                out.push(Piece { text: std::mem::take(&mut plain), ruby: None });
            }
            out.push(Piece { text: base.into(), ruby: Some(ruby.into()) });
        }
        rest = &rest[end..];
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        out.push(Piece { text: plain, ruby: None });
    }
    out
}

/// 書体を使い分けるための文字の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Kanji,
    /// かなと、漢字でも英数字でもない全角文字（句読点、かっこなど）
    Kana,
    Latin,
}

fn class(c: char) -> Class {
    match c {
        '\u{4E00}'..='\u{9FFF}'
        | '\u{3400}'..='\u{4DBF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{20000}'..='\u{3FFFF}'
        | '々'
        | '〆'
        | '〇' => Class::Kanji,
        '０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ' => Class::Latin,
        c if c.is_ascii() => Class::Latin,
        _ => Class::Kana,
    }
}

/// 1種類の文字に使う書体
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    /// フォントの番号（`Fonts::list`）
    pub font: usize,
    /// 文字の大きさに対する倍率。字送りは変えない
    pub scale: f32,
    /// 右へずらす量（文字の大きさに対する割合）
    pub shift: f32,
}

impl Face {
    pub fn plain(font: usize) -> Self {
        Self { font, scale: 1.0, shift: 0.0 }
    }
}

/// 組み方
#[derive(Clone, Copy)]
pub struct Setting<'a> {
    pub fonts: &'a [Font],
    /// 英数字と、指定のない文字の書体
    pub base: Face,
    pub kanji: Face,
    pub kana: Face,
    /// 文字の大きさ（mm）
    pub size: f32,
    /// 行送りの倍率
    pub line_height: f32,
    /// 1行の字数の上限
    pub wrap: Wrap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrap {
    /// 改行のない長い文だけを、読みやすい字数で折る
    Auto,
    /// `Auto` に加え、短い文も「、」や「!」のあとで2行に分ける。細長いフキダシにしないため
    Balloon,
    /// どの行も、この字数を超えたら折る
    At(u32),
    Never,
}

impl Setting<'_> {
    fn face(&self, c: char) -> Face {
        match class(c) {
            Class::Kanji => self.kanji,
            Class::Kana => self.kana,
            Class::Latin => self.base,
        }
    }
}

/// 途中で行を分けない、ひとまとまり
#[derive(Debug, Clone, PartialEq, Eq)]
struct Unit {
    runs: Vec<Run>,
    ruby: Option<String>,
}

impl Unit {
    fn chars(&self) -> impl DoubleEndedIterator<Item = char> + '_ {
        self.runs.iter().flat_map(|r| match r {
            Run::Upright(s) | Run::TateChuYoko(s) | Run::Sideways(s) => s.chars(),
        })
    }
}

fn units(line: &str) -> Vec<Unit> {
    let mut out = Vec::new();
    for piece in split_ruby(line) {
        let runs = split_runs(&piece.text);
        if piece.ruby.is_some() {
            out.push(Unit { runs, ruby: piece.ruby });
            continue;
        }
        let mut push = |run| out.push(Unit { runs: vec![run], ruby: None });
        for run in runs {
            match run {
                Run::Upright(s) => s.chars().for_each(|c| push(Run::Upright(c.into()))),
                // 欧文は単語の間で折れるようにする
                Run::Sideways(s) => s.split_inclusive(' ').for_each(|w| push(Run::Sideways(w.into()))),
                run => push(run),
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy)]
struct Shaped {
    id: u32,
    advance: [f32; 2],
    offset: [f32; 2],
    /// 元の文字列の中の位置（バイト）
    cluster: usize,
}

/// 字形と送りを求める（文字の大きさを1とした値）
fn shape(font: &Font, text: &str, vertical: bool) -> Vec<Shaped> {
    let mut buffer = Buffer::new();
    buffer.push_str(text);
    buffer.set_direction(if vertical { Direction::TopToBottom } else { Direction::LeftToRight });
    let script = if vertical { b"Kana" } else { b"Latn" };
    buffer.set_script(Script::from_iso15924_tag(Tag::new(script)));
    buffer.set_language("ja".parse::<Language>().ok());
    // 方向と文字体系は上で必ず指定しているので、失敗するのは壊れたフォントだけ
    if harfrust::shape(&ShaperFont::new(&font.shaper), &mut buffer, ShapeOptions::new()).is_err() {
        return Vec::new();
    }
    let u = font.units_per_em;
    let (infos, positions) = (buffer.glyph_infos(), buffer.glyph_positions());
    infos
        .iter()
        .zip(positions)
        .map(|(i, p)| Shaped {
            id: i.glyph_id,
            advance: [p.x_advance as f32 / u, p.y_advance as f32 / u],
            offset: [p.x_offset as f32 / u, p.y_offset as f32 / u],
            cluster: i.cluster as usize,
        })
        .collect()
}

/// 組み終わった文字のかたまり。原点は中心
#[derive(Debug, Clone, Default)]
pub struct Block {
    pub glyphs: Vec<Glyph>,
    /// 各行が占める範囲 [左, 上, 右, 下]。ルビを含む
    pub lines: Vec<[f32; 4]>,
    /// 各行の文字。折ったあとの形で、ルビの読みは含まない
    pub line_texts: Vec<String>,
    pub width: f32,
    pub height: f32,
    /// 書体にない文字と、その書体の番号
    pub missing: Vec<(char, usize)>,
    /// 字形の元の文字。`Glyph::text` が指す
    pub text: String,
}

/// これより長い、改行のない文を自動で折る（文字数）
const LONG_LINE: f32 = 10.0;
/// フキダシの中で、これより長い文は「、」などのあとで2行に分ける（文字数）
const SHORT_LINE: f32 = 5.0;
/// ルビの大きさ（親文字に対する割合）
const RUBY: f32 = 0.5;
/// ルビが隣のかなにかかってよい長さ（親文字に対する割合）
const RUBY_OVERHANG: f32 = 0.25;
/// ルビのある行と、その右の行の最小の間隔
const RUBY_LINE_HEIGHT: f32 = 1.55;

pub fn vertical_block(setting: &Setting, text: &str) -> Block {
    let mut block = Block::default();
    let text = text.trim_end_matches(['\n', '\r']);
    let mut lines: Vec<Vec<Unit>> = Vec::new();
    for line in text.lines() {
        let units = units(line);
        let lengths: Vec<f32> = units.iter().map(|u| length(setting, u)).collect();
        let total: f32 = lengths.iter().sum();
        // 目標の字数と上限。自動のときは、自然な切れ目を選べるように上限をゆるめる
        let limits = match setting.wrap {
            Wrap::At(n) => Some((n.max(1) as f32, n.max(1) as f32)),
            Wrap::Auto | Wrap::Balloon if !text.contains('\n') && total > LONG_LINE => {
                Some((comfortable(total), comfortable(total) + 2.0))
            }
            _ => None,
        };
        match limits {
            Some((target, max)) if total > target => {
                lines.extend(wrap(
                    &units,
                    &lengths,
                    total / (total / target).ceil(),
                    max,
                    setting.wrap == Wrap::Auto || setting.wrap == Wrap::Balloon,
                ));
            }
            None if setting.wrap == Wrap::Balloon && !text.contains('\n') && total > SHORT_LINE => {
                lines.extend(halve(units, &lengths));
            }
            _ => lines.push(units),
        }
    }

    let size = setting.size;
    let mut x = 0.0;
    let mut columns = Vec::new();
    for (i, units) in lines.iter().enumerate() {
        let ruby = units.iter().any(|u| u.ruby.is_some());
        if i > 0 {
            let pitch = if ruby { setting.line_height.max(RUBY_LINE_HEIGHT) } else { setting.line_height };
            x -= size * pitch;
        }
        let (glyphs, length) = column(setting, units, &mut block);
        let right = x + size / 2.0 + if ruby { size * RUBY } else { 0.0 };
        columns.push((glyphs, x, [x - size / 2.0, 0.0, right, length]));
        block.line_texts.push(units.iter().flat_map(Unit::chars).collect());
        block.text.push('\n');
    }
    let left = columns.iter().map(|c| c.2[0]).fold(f32::MAX, f32::min);
    let right = columns.iter().map(|c| c.2[2]).fold(f32::MIN, f32::max);
    block.width = if columns.is_empty() { 0.0 } else { right - left };
    block.height = columns.iter().map(|c| c.2[3]).fold(0.0, f32::max);
    let (dx, dy) = (if columns.is_empty() { 0.0 } else { -(left + right) / 2.0 }, -block.height / 2.0);
    for (glyphs, x, [l, t, r, b]) in columns {
        block
            .glyphs
            .extend(glyphs.into_iter().map(|g| Glyph { origin: [g.origin[0] + x + dx, g.origin[1] + dy], ..g }));
        block.lines.push([l + dx, t + dy, r + dx, b + dy]);
    }
    block
}

/// 全体の字数から、縦長のフキダシに収まりやすい1行の字数を決める
fn comfortable(total: f32) -> f32 {
    (total * 1.9).sqrt().ceil().clamp(6.0, 12.0)
}

/// ひとまとまりの長さ（文字の大きさを1とした値）
fn length(setting: &Setting, unit: &Unit) -> f32 {
    let base: f32 = unit
        .runs
        .iter()
        .map(|r| match r {
            Run::Upright(s) => s.chars().count() as f32,
            Run::TateChuYoko(_) => 1.0,
            Run::Sideways(s) => shape(&setting.fonts[setting.base.font], s, false).iter().map(|g| g.advance[0]).sum(),
        })
        .sum();
    base.max(unit.ruby.as_ref().map_or(0.0, |r| r.chars().count() as f32 * RUBY))
}

const NOT_AT_START: &str = "、。，．,.・：；:;！？!?‼⁇⁈⁉）」』】〕〉》］｝”’)]}ーぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ々ゝゞヽヾ…‥―—〜～";
const NOT_AT_END: &str = "（「『【〔〈《［｛“‘([{";

/// 言葉の途中で行を分けるときの、好ましくなさ
const INSIDE_WORD: f32 = 40.0;

/// 最後の行に1文字だけ残すときの、好ましくなさ
const ORPHAN: f32 = 20.0;

/// `a`のあとで行を分けるときの、好ましくなさ
fn break_penalty(a: char, b: char, joint: Joint) -> f32 {
    let katakana = |c: char| ('ァ'..='ヺ').contains(&c) || c == 'ー';
    // 「……」と「――」も、2文字目が行頭禁則なので分かれない
    if NOT_AT_START.contains(b) || NOT_AT_END.contains(a) {
        1000.0
    } else if "。！？!?".contains(a) {
        -6.0
    } else if "、」』）…―".contains(a) {
        -4.0
    } else if NOT_AT_END.contains(b) {
        0.0
    } else if katakana(a) && katakana(b) {
        // 「オレンジ／ジュース」のような、続けて書いた言葉の間
        if joint == Joint::Inside { INSIDE_WORD } else { 12.0 }
    } else if a.is_ascii() && b.is_ascii() {
        // 英単語は1まとまりなので、ここに来るのは単語の間だけ
        5.0
    } else {
        match joint {
            Joint::Inside => INSIDE_WORD,
            Joint::Phrase if b != 'ん' => 0.0,
            // 「聞きたかっ／た」「分なん／でしょ」のように、つまる音やはねる音で行を終えない
            _ if "っッん".contains(a) => INSIDE_WORD,
            // 「くれ／たから」「かった／んだ」のように、前の言葉に付く音で行を始めない
            _ if "んたて".contains(b) => 25.0,
            // 助詞や「〜ない」「〜です」を次の行に送らない
            _ if ('ぁ'..='ゖ').contains(&b) => 14.0,
            // 「三か月／分」のような、漢字の続く言葉の間
            _ if class(a) == Class::Kanji && class(b) == Class::Kanji => 16.0,
            _ => 8.0,
        }
    }
}

/// 1行の途中で文が終わるときの、好ましくなさ
const STOP_INSIDE: f32 = 16.0;

/// 行の終わりに来たら消す空白
fn is_space(unit: &Unit) -> bool {
    unit.chars().all(|c| matches!(c, ' ' | '　'))
}

fn trim_end(units: &[Unit]) -> Vec<Unit> {
    units[..units.iter().rposition(|u| !is_space(u)).map_or(0, |i| i + 1)].to_vec()
}

/// 句読点などを除いた字数
fn letters(units: &[Unit]) -> usize {
    units.iter().flat_map(Unit::chars).filter(|c| !NOT_AT_START.contains(*c) && !c.is_whitespace()).count()
}

/// 短い文を「、」や「!」のあとで2行に分ける。なるべく長さをそろえ、切れ目がなければ1行のままにする
fn halve(units: Vec<Unit>, lengths: &[f32]) -> Vec<Vec<Unit>> {
    let total: f32 = lengths.iter().sum();
    let split = (1..units.len())
        .filter(|&i| {
            let last = units[..i].iter().filter(|u| !is_space(u)).flat_map(Unit::chars).last();
            let next = units[i].chars().next();
            last.is_some_and(|c| "、。，！？!?…".contains(c))
                && next.is_some_and(|c| !NOT_AT_START.contains(c) && !c.is_whitespace())
                && letters(&units[..i]) >= 1
                && letters(&units[i..]) >= 2
        })
        .map(|i| (i, lengths[..i].iter().sum::<f32>()))
        .min_by(|a, b| a.1.max(total - a.1).total_cmp(&b.1.max(total - b.1)));
    match split {
        Some((i, _)) => vec![trim_end(&units[..i]), units[i..].to_vec()],
        None => vec![units],
    }
}

/// どの行も`max`字以内で`target`字に近づけ、行の長さがそろい、切れ目が自然になる分け方を選ぶ
fn wrap(units: &[Unit], lengths: &[f32], target: f32, max: f32, hang: bool) -> Vec<Vec<Unit>> {
    let n = units.len();
    let chars: Vec<char> = units.iter().flat_map(Unit::chars).collect();
    let joints = phrase::joints(&chars);
    // ends[i] = i個目までの文字数
    let ends: Vec<usize> = std::iter::once(0)
        .chain(units.iter().scan(0, |sum, u| {
            *sum += u.chars().count();
            Some(*sum)
        }))
        .collect();
    // 文の終わりで、次の文が続く所
    let stops: Vec<bool> = (0..n)
        .map(|i| {
            let next = units.get(i + 1).and_then(|u| u.chars().next());
            units[i].chars().last().is_some_and(|c| "。！？!?".contains(c))
                && next.is_some_and(|c| !NOT_AT_START.contains(c))
        })
        .collect();
    // best[i] = 先頭からi個を並べたときの最小の点数と、最後の行の始まり
    let mut best = vec![(f32::MAX, 0); n + 1];
    best[0] = (0.0, 0);
    for end in 1..=n {
        // 行の終わりの空白は、長さに数えない
        let blank = if end < n { end - units[..end].iter().rev().take_while(|u| is_space(u)).count() } else { end };
        // 自動のときは、行の終わりの句読点も数えない
        let last = units[..blank].last().and_then(|u| u.chars().last());
        let mark = if hang && last.is_some_and(|c| "、。".contains(c)) { 1.0 } else { 0.0 };
        let (mut line, mut inside) = (0.0, 0.0);
        for start in (0..blank).rev() {
            line += lengths[start];
            if stops[start] && start + 1 < blank {
                inside += STOP_INSIDE;
            }
            // 1つで上限を超えるもの（長い英単語など）は、そのまま1行にする
            if line - mark > max + 0.01 && blank - start > 1 {
                break;
            }
            let penalty = match (units[blank - 1].chars().next_back(), units.get(end)) {
                // 次の行を空白で始めない
                (_, Some(next)) if is_space(next) => 1000.0,
                (Some(a), Some(next)) => {
                    let b = next.chars().next().unwrap_or(' ');
                    let p = break_penalty(a, b, joints[ends[end] - 1]);
                    // 空けてある所は、区切りとみなす
                    if blank < end && p < 1000.0 && !(a.is_ascii() && b.is_ascii()) { p.min(-4.0) } else { p }
                }
                _ => 0.0,
            };
            // 最後の行は、短くてもよいが、長くはしない
            let short = (target - line).powi(2) * if end == n && line < target { 0.5 } else { 1.0 };
            // 「う。」のように、最後に1文字だけ残さない
            let rest = end == n && start > 0 && letters(&units[start..]) < 2;
            // 「……」だけの行も作らない
            let marks = end < n && letters(&units[start..blank]) == 0;
            let orphan = if rest || marks { ORPHAN } else { 0.0 };
            let score = best[start].0 + short + penalty + orphan + inside;
            if score < best[end].0 {
                best[end] = (score, start);
            }
        }
    }
    let mut out = Vec::new();
    let mut end = n;
    while end > 0 {
        let start = best[end].1;
        out.push(if end < n { trim_end(&units[start..end]) } else { units[start..end].to_vec() });
        end = start;
    }
    out.reverse();
    out
}

/// フォントによって収録が分かれる、見た目が同じ文字を読み替える
fn substitute(fonts: &[Font], font: usize, c: char, missing: &mut Vec<(char, usize)>) -> char {
    if fonts[font].has(c) || c.is_control() {
        return c;
    }
    let twin = match c {
        '～' => '〜',
        '〜' => '～',
        '―' => '—',
        '—' => '―',
        '－' => '−',
        '−' => '－',
        '‥' | '⋯' => '…',
        _ => c,
    };
    if !fonts[font].has(twin) && !missing.contains(&(c, font)) {
        missing.push((c, font));
    }
    twin
}

/// 1行を、行の中心をx=0、上端をy=0として組む。戻り値の2つ目は行の長さ
fn column(setting: &Setting, units: &[Unit], block: &mut Block) -> (Vec<Glyph>, f32) {
    let size = setting.size;
    let mut out = Vec::new();
    let mut y = 0.0;
    let mut i = 0;
    while let Some(unit) = units.get(i) {
        let Some(ruby) = &unit.ruby else {
            // 分けて数えた文字を、ひと続きに戻して組む
            let end = units[i..].iter().position(|u| u.ruby.is_some()).map_or(units.len(), |n| i + n);
            let mut runs: Vec<Run> = Vec::new();
            for run in units[i..end].iter().flat_map(|u| &u.runs) {
                match (runs.last_mut(), run) {
                    (Some(Run::Upright(a)), Run::Upright(b)) | (Some(Run::Sideways(a)), Run::Sideways(b)) => {
                        a.push_str(b);
                    }
                    _ => runs.push(run.clone()),
                }
            }
            place_runs(setting, &runs, &mut y, &mut out, block);
            i = end;
            continue;
        };

        let (mut base, mut base_length) = (Vec::new(), 0.0);
        place_runs(setting, &unit.runs, &mut base_length, &mut base, block);
        let small = size * RUBY;
        let (mut marks, mut ruby_length) = (Vec::new(), 0.0);
        let face = Face { scale: 1.0, shift: 0.0, ..setting.kana };
        place_upright(setting.fonts, face, small, ruby, &mut ruby_length, &mut marks, block);

        // 読みのほうが長いときは、隣のかなに少しかけ、残りは親文字の前後を空ける
        let excess = (ruby_length - base_length).max(0.0);
        let room = |neighbor: Option<&Unit>, back: bool| {
            let c = neighbor
                .filter(|u| u.ruby.is_none())
                .and_then(|u| if back { u.chars().next_back() } else { u.chars().next() });
            if c.is_some_and(|c| class(c) == Class::Kana) { (excess / 2.0).min(size * RUBY_OVERHANG) } else { 0.0 }
        };
        let before = excess / 2.0 - room(i.checked_sub(1).map(|p| &units[p]), true);
        let after = excess / 2.0 - room(units.get(i + 1), false);
        let base_top = y + before;
        out.extend(base.into_iter().map(|g| Glyph { origin: [g.origin[0], g.origin[1] + base_top], ..g }));

        // 読みのほうが短いときは、親文字の長さに均等に割り付ける
        let gap = (base_length - ruby_length).max(0.0) / marks.len().max(1) as f32;
        let ruby_top = base_top - excess / 2.0 + gap / 2.0;
        let x = size * (1.0 + RUBY) / 2.0;
        out.extend(
            marks
                .into_iter()
                .enumerate()
                .map(|(k, g)| Glyph { origin: [g.origin[0] + x, g.origin[1] + ruby_top + gap * k as f32], ..g }),
        );
        y = base_top + base_length + after;
        i += 1;
    }
    (out, y)
}

fn place_runs(setting: &Setting, runs: &[Run], y: &mut f32, out: &mut Vec<Glyph>, block: &mut Block) {
    let size = setting.size;
    let base = setting.base.font;
    let font = &setting.fonts[base];
    for run in runs {
        match run {
            Run::Upright(s) => {
                // 書体が変わる所で分ける
                let mut rest = s.as_str();
                while let Some(first) = rest.chars().next() {
                    let face = setting.face(first);
                    let end = rest.find(|c| setting.face(c) != face).unwrap_or(rest.len());
                    place_upright(setting.fonts, face, size, &rest[..end], y, out, block);
                    rest = &rest[end..];
                }
            }
            Run::TateChuYoko(s) => {
                let (glyphs, start) = prepare(setting.fonts, base, s, false, block);
                let width: f32 = glyphs.iter().map(|g| g.advance[0]).sum();
                // 1文字分に収まらないときは横につぶす
                let k = (1.0 / width).min(1.0);
                let mut x = -width * k / 2.0;
                let baseline = *y + size * (1.0 + font.cap_height) / 2.0;
                for (g, text) in with_range(&glyphs, start, block.text.len()) {
                    let origin = [(x + g.offset[0] * k) * size, baseline - g.offset[1] * size];
                    out.push(Glyph { font: base, id: g.id, origin, matrix: [size * k, 0.0, 0.0, -size], text });
                    x += g.advance[0] * k;
                }
                *y += size;
            }
            Run::Sideways(s) => {
                let (glyphs, start) = prepare(setting.fonts, base, s, false, block);
                let baseline = -font.cap_height / 2.0 * size;
                for (g, text) in with_range(&glyphs, start, block.text.len()) {
                    let origin = [baseline + g.offset[1] * size, *y + g.offset[0] * size];
                    out.push(Glyph { font: base, id: g.id, origin, matrix: [0.0, size, size, 0.0], text });
                    *y += g.advance[0] * size;
                }
            }
        }
    }
}

fn place_upright(
    fonts: &[Font],
    face: Face,
    size: f32,
    text: &str,
    y: &mut f32,
    out: &mut Vec<Glyph>,
    block: &mut Block,
) {
    let (glyphs, start) = prepare(fonts, face.font, text, true, block);
    let em = size * face.scale;
    for (g, text) in with_range(&glyphs, start, block.text.len()) {
        // 倍率をかけた文字は、1文字分の枠の中央にそろえる
        let top = *y + (size - em) / 2.0;
        let origin = [g.offset[0] * em + face.shift * size, top - g.offset[1] * em];
        out.push(Glyph { font: face.font, id: g.id, origin, matrix: [em, 0.0, 0.0, -em], text });
        *y -= g.advance[1] * size;
    }
}

/// 文字を読み替えて字形にし、元の文字を`block.text`に足す。戻り値の2つ目は足した位置
fn prepare(fonts: &[Font], font: usize, text: &str, vertical: bool, block: &mut Block) -> (Vec<Shaped>, usize) {
    let text: String = text.chars().map(|c| substitute(fonts, font, c, &mut block.missing)).collect();
    let start = block.text.len();
    block.text.push_str(&text);
    (shape(&fonts[font], &text, vertical), start)
}

/// 字形ごとに、元の文字の範囲を付ける
fn with_range(glyphs: &[Shaped], start: usize, end: usize) -> impl Iterator<Item = (&Shaped, [usize; 2])> {
    glyphs.iter().enumerate().map(move |(i, g)| {
        let next = glyphs[i..].iter().map(|n| n.cluster).find(|c| *c > g.cluster).map_or(end, |c| start + c);
        (g, [start + g.cluster, next])
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::Run::*;
    use super::*;
    use crate::font::Fonts;

    fn runs(s: &str) -> Vec<Run> {
        split_runs(s)
    }

    #[test]
    fn short_numbers_and_marks_are_set_horizontally() {
        assert_eq!(runs("10分"), [TateChuYoko("10".into()), Upright("分".into())]);
        assert_eq!(runs("えっ!?"), [Upright("えっ".into()), TateChuYoko("!?".into())]);
        assert_eq!(runs("100!"), [TateChuYoko("100".into()), TateChuYoko("!".into())]);
    }

    #[test]
    fn words_and_long_numbers_lie_sideways() {
        assert_eq!(runs("2026年"), [Sideways("2026".into()), Upright("年".into())]);
        assert_eq!(runs("Claude Code!"), [Sideways("Claude Code".into()), TateChuYoko("!".into())]);
        assert_eq!(runs("!!!!"), [Sideways("!!!!".into())]);
        assert_eq!(runs("Ai"), [Sideways("Ai".into())]);
    }

    #[test]
    fn short_initials_stand_upright() {
        assert_eq!(runs("AIに"), [Upright("ＡＩ".into()), Upright("に".into())]);
        assert_eq!(runs("3D!"), [Upright("３Ｄ".into()), TateChuYoko("!".into())]);
        assert_eq!(runs("USB-C"), [Sideways("USB-C".into())]);
    }

    pub(crate) fn fonts() -> Fonts {
        let mut fonts = Fonts::default();
        for name in ["antique", "gothic"] {
            fonts.load(name, std::path::Path::new(".")).unwrap();
        }
        fonts
    }

    pub(crate) fn setting(fonts: &Fonts) -> Setting<'_> {
        let face = Face::plain(0);
        Setting {
            fonts: &fonts.list,
            base: face,
            kanji: face,
            kana: face,
            size: 5.0,
            line_height: 1.4,
            wrap: Wrap::Auto,
        }
    }

    fn block(s: &str) -> Block {
        vertical_block(&setting(&fonts()), s)
    }

    fn wrapped(s: &str, n: u32) -> Vec<String> {
        vertical_block(&Setting { wrap: Wrap::At(n), ..setting(&fonts()) }, s).line_texts
    }

    #[test]
    fn lines_run_from_right_to_left() {
        let b = block("あいう\nかき\n");
        assert_eq!(b.lines.len(), 2);
        assert!(b.lines[0][0] > b.lines[1][0]);
        assert!((b.height - 15.0).abs() < 0.01 && (b.width - 12.0).abs() < 0.01);
    }

    #[test]
    fn vertical_forms_replace_horizontal_ones() {
        let fonts = fonts();
        let f = &fonts.list[0];
        for s in ["ー", "「", "、", "…", "っ"] {
            assert_ne!(shape(f, s, true)[0].id, shape(f, s, false)[0].id, "{s}");
        }
    }

    #[test]
    fn missing_characters_are_listed_and_twins_are_replaced() {
        assert_eq!(block("あ😀😀").missing, [('😀', 0)]);
        assert!(block("わ～").missing.is_empty());
    }

    fn piece(text: &str, ruby: Option<&str>) -> Piece {
        Piece { text: text.into(), ruby: ruby.map(Into::into) }
    }

    #[test]
    fn ruby_is_split_from_its_base() {
        assert_eq!(
            split_ruby("その｜麺《めん》が"),
            [piece("その", None), piece("麺", Some("めん")), piece("が", None)]
        );
        // 「｜」を省くと、直前に続く漢字が親文字になる
        assert_eq!(split_ruby("この漢字《かんじ》"), [piece("この", None), piece("漢字", Some("かんじ"))]);
        assert_eq!(split_ruby("｜かな《カナ》"), [piece("かな", Some("カナ"))]);
        for literal in ["a《b", "《必殺》", "｜だけ", "ふつうの文"] {
            assert_eq!(split_ruby(literal), [piece(literal, None)]);
        }
    }

    #[test]
    fn ruby_sits_to_the_right_of_its_base() {
        let b = block("漢字《かんじ》だ");
        assert_eq!(b.line_texts, ["漢字だ"]);
        // 漢・字・か・ん・じ・だ
        let x: Vec<f32> = b.glyphs.iter().map(|g| g.origin[0]).collect();
        assert_eq!(b.glyphs.len(), 6);
        assert!(x[2] > x[0] && x[3] > x[1]);
        assert_eq!(b.glyphs[2].matrix[0], 2.5);
        assert!((b.width - 7.5).abs() < 0.01 && (b.height - 15.0).abs() < 0.01);
    }

    #[test]
    fn long_ruby_pushes_the_neighbors_away() {
        // 読みは2.5文字分で、親文字より長い。前後の漢字にはかけない
        assert!((block("東｜志《こころざし》西").height - 22.5).abs() < 0.01);
        // かなには片側で0.25文字分ずつかかる
        assert!((block("の｜志《こころざし》を").height - 20.0).abs() < 0.01);
    }

    #[test]
    fn ruby_lines_keep_clear_of_the_line_on_their_right() {
        let gap = |s: &str| {
            let b = block(s);
            b.lines[0][0] - b.lines[1][2]
        };
        assert!(gap("あ\n漢《かん》") > 0.0);
        assert!((gap("あ\nい") - 2.0).abs() < 0.01);
    }

    #[test]
    fn long_text_without_breaks_is_folded() {
        let b = block("今日はとても天気がいいので、みんなで海まで歩いて行くことにした。");
        assert!((3..=5).contains(&b.lines.len()), "{:?}", b.line_texts);
        assert_eq!(b.line_texts.concat(), "今日はとても天気がいいので、みんなで海まで歩いて行くことにした。");
        // 10文字までと、原稿に改行があるときは折らない
        assert_eq!(block("一二三四五六七八九十").lines.len(), 1);
        assert_eq!(block("一二三四五六七八九十一二三\nあ").lines.len(), 2);
        let fonts = fonts();
        let never = Setting { wrap: Wrap::Never, ..setting(&fonts) };
        assert_eq!(vertical_block(&never, "一二三四五六七八九十一二三").lines.len(), 1);
    }

    #[test]
    fn folding_keeps_the_line_breaking_rules() {
        let text = "「えっ、ちょっと待って」と言ったのに、カレーライスは……もう漢字《かんじ》ごと消えていた!?";
        for n in 4..=12 {
            let lines = wrapped(text, n);
            for line in &lines {
                assert!(!NOT_AT_START.contains(line.chars().next().unwrap()), "{n}: {lines:?}");
                assert!(!NOT_AT_END.contains(line.chars().next_back().unwrap()), "{n}: {lines:?}");
                assert!(line.chars().count() <= n as usize + 1, "{n}: {lines:?}");
            }
            assert!(lines.iter().any(|l| l.contains("漢字")), "{n}: {lines:?}");
        }
    }

    #[test]
    fn folding_prefers_natural_breaks() {
        let auto = |s| block(s).line_texts;
        assert_eq!(auto("そして翌朝、最後の1ページが完成した。"), ["そして翌朝、", "最後の1ページが", "完成した。"]);
        assert_eq!(wrapped("そうだ、海へ行こう。", 6), ["そうだ、", "海へ行こう。"]);
        assert_eq!(wrapped("use Claude Code now", 6), ["use Claude ", "Code now"]);
    }

    #[test]
    fn words_are_not_cut() {
        for expected in [
            "あの麺がのびる/前に、残りの/ページも/仕上げてしまおう。",
            "跳び箱の手前で/踏み切れば/いいんだよね",
            "そんなこと/言われても/分かんないよ",
            "もう一回だけ/挑戦させて/もらえませんか",
            "ちょっと待って/くださいってば、/置いていかないで",
        ] {
            assert_eq!(block(&expected.replace('/', "")).line_texts.join("/"), expected);
        }
        // 字数が足りなくても単語の切れ目を選び、最後に1文字だけ残さない
        assert_eq!(wrapped("残りのページも仕上げてしまおう。", 8), ["残りのページも", "仕上げて", "しまおう。"]);
        // ルビの付いた言葉は、ルビのない文と同じように折る
        assert_eq!(block("もう一回だけ挑戦《ちょうせん》させてもらえませんか").line_texts[1], "挑戦させて");
    }

    fn in_balloon(text: &str) -> String {
        let fonts = fonts();
        vertical_block(&Setting { wrap: Wrap::Balloon, ..setting(&fonts) }, text).line_texts.join("/")
    }

    #[test]
    fn short_lines_in_balloons_are_split_at_marks() {
        for expected in ["えっ、/うそ!", "今日は、/よく跳べたね", "決めた!/次は八段!", "ま、/毎朝……?", "でも……/いや"]
        {
            assert_eq!(in_balloon(&expected.replace('/', "")), expected);
        }
        // 切れ目がないとき、短すぎるとき、1文字だけ残るとき、改行を書いたとき
        for one in ["三か月も!?", "はい、はい", "……うるさい", "やめようよ、ね", "まったく想像できない"]
        {
            assert_eq!(in_balloon(one), one);
        }
        assert_eq!(in_balloon("えっ、うそ!\nなに"), "えっ、うそ!/なに");
        // ナレーションは1行のまま
        assert_eq!(block("放課後、中庭。").line_texts.len(), 1);
    }

    #[test]
    fn lines_do_not_start_with_a_space() {
        assert_eq!(in_balloon("決めた! 次は八段!"), "決めた!/次は八段!");
        assert_eq!(in_balloon("わかった! じゃあ、また明日ね〜!"), "わかった!/じゃあ、また/明日ね〜!");
        assert_eq!(
            in_balloon("よし!　それなら、もう一回だけやってみよう"),
            "よし!/それなら、/もう一回だけ/やってみよう"
        );
        // 折らない行の空白は残す
        assert_eq!(block("よし! いけ").line_texts, ["よし! いけ"]);
    }

    #[test]
    fn endings_stay_with_their_words() {
        for expected in [
            "ねえ、ずっと/聞きたかった/んだけど",
            "そのコツが、/三か月分/なんでしょ?",
            "でもさ、それって/翠が教えて/くれたからだよ",
            "運動のあとの/オレンジジュースって、/なんでこんなに/おいしいの!?",
            "明日の七時、/校門に集合。/一分でも遅れたら/先に行く",
        ] {
            assert_eq!(in_balloon(&expected.replace('/', "")), expected);
        }
    }

    #[test]
    fn a_line_is_not_made_of_marks_alone() {
        assert_eq!(in_balloon("……やっぱり、ここにいたね"), "……やっぱり、/ここに/いたね");
        for text in
            ["――そうして二人は帰りました", "……でも、本当はずっと待っていたんだ……", "えっ……まさか、あの人だったの!?"]
        {
            let lines = in_balloon(text);
            assert!(lines.split('/').all(|l| l.chars().any(|c| !NOT_AT_START.contains(c))), "{lines}");
        }
    }

    #[test]
    fn kanji_and_kana_can_use_different_faces() {
        let fonts = fonts();
        let kana = Face { font: 1, scale: 1.2, shift: 0.1 };
        let b = vertical_block(&Setting { kana, ..setting(&fonts) }, "海の家AI");
        assert_eq!(b.glyphs.iter().map(|g| g.font).collect::<Vec<_>>(), [0, 1, 0, 0, 0]);
        assert_eq!(b.glyphs[1].matrix[0], 6.0);
        // 倍率をかけても字送りは変わらない
        assert!((b.height - 25.0).abs() < 0.01);
    }

    #[test]
    fn glyphs_point_at_their_characters() {
        let b = block("漢《かん》10!\nAbc");
        let texts: Vec<&str> = b.glyphs.iter().map(|g| &b.text[g.text[0]..g.text[1]]).collect();
        assert_eq!(texts, ["漢", "か", "ん", "1", "0", "!", "A", "b", "c"]);
    }
}
