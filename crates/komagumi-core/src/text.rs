//! 縦書きの組版。改行は原稿のものをそのまま使う。

use harfrust::{Buffer, Direction, Language, Script, ShapeOptions, ShaperFont, Tag};

use crate::font::Font;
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

#[derive(Debug, Clone, Copy)]
struct Shaped {
    id: u32,
    advance: [f32; 2],
    offset: [f32; 2],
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
        })
        .collect()
}

/// 組み終わった文字のかたまり。原点は中心
#[derive(Debug, Clone, Default)]
pub struct Block {
    pub glyphs: Vec<Glyph>,
    /// 各行が占める範囲 [左, 上, 右, 下]
    pub lines: Vec<[f32; 4]>,
    pub width: f32,
    pub height: f32,
    /// フォントにない文字
    pub missing: Vec<char>,
}

/// `size`は文字の大きさ（mm）、`line_height`は行送りの倍率
pub fn vertical_block(font: &Font, text: &str, size: f32, line_height: f32) -> Block {
    let mut block = Block::default();
    let columns: Vec<(Vec<Glyph>, f32)> = text
        .trim_end_matches(['\n', '\r'])
        .lines()
        .map(|line| {
            let line: String = line.chars().map(|c| substitute(font, c, &mut block.missing)).collect();
            column(font, &line, size)
        })
        .collect();
    let n = columns.len() as f32;
    block.width = if columns.is_empty() { 0.0 } else { size * (1.0 + (n - 1.0) * line_height) };
    block.height = columns.iter().map(|c| c.1).fold(0.0, f32::max);
    let top = -block.height / 2.0;
    for (i, (glyphs, length)) in columns.into_iter().enumerate() {
        let x = ((n - 1.0) / 2.0 - i as f32) * size * line_height;
        block.glyphs.extend(glyphs.into_iter().map(|g| Glyph { origin: [g.origin[0] + x, g.origin[1] + top], ..g }));
        block.lines.push([x - size / 2.0, top, x + size / 2.0, top + length]);
    }
    block
}

/// フォントによって収録が分かれる、見た目が同じ文字を読み替える
fn substitute(font: &Font, c: char, missing: &mut Vec<char>) -> char {
    if font.has(c) || c.is_control() {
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
    if !font.has(twin) && !missing.contains(&c) {
        missing.push(c);
    }
    twin
}

/// 1行を、行の中心をx=0、上端をy=0として組む。戻り値の2つ目は行の長さ
fn column(font: &Font, line: &str, size: f32) -> (Vec<Glyph>, f32) {
    let mut out = Vec::new();
    let mut y = 0.0;
    for run in split_runs(line) {
        match run {
            Run::Upright(s) => {
                for g in shape(font, &s, true) {
                    let origin = [g.offset[0] * size, y - g.offset[1] * size];
                    out.push(Glyph { id: g.id, origin, matrix: [size, 0.0, 0.0, -size] });
                    y -= g.advance[1] * size;
                }
            }
            Run::TateChuYoko(s) => {
                let glyphs = shape(font, &s, false);
                let width: f32 = glyphs.iter().map(|g| g.advance[0]).sum();
                // 1文字分に収まらないときは横につぶす
                let k = (1.0 / width).min(1.0);
                let mut x = -width * k / 2.0;
                let baseline = y + size * (1.0 + font.cap_height) / 2.0;
                for g in glyphs {
                    let origin = [(x + g.offset[0] * k) * size, baseline - g.offset[1] * size];
                    out.push(Glyph { id: g.id, origin, matrix: [size * k, 0.0, 0.0, -size] });
                    x += g.advance[0] * k;
                }
                y += size;
            }
            Run::Sideways(s) => {
                let baseline = -font.cap_height / 2.0 * size;
                for g in shape(font, &s, false) {
                    let origin = [baseline + g.offset[1] * size, y + g.offset[0] * size];
                    out.push(Glyph { id: g.id, origin, matrix: [0.0, size, size, 0.0] });
                    y += g.advance[0] * size;
                }
            }
        }
    }
    (out, y)
}

#[cfg(test)]
mod tests {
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

    fn block(s: &str) -> Block {
        let mut fonts = Fonts::default();
        let i = fonts.load("antique", std::path::Path::new(".")).unwrap();
        vertical_block(&fonts.list[i], s, 5.0, 1.4)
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
        let mut fonts = Fonts::default();
        let i = fonts.load("antique", std::path::Path::new(".")).unwrap();
        let f = &fonts.list[i];
        for s in ["ー", "「", "、", "…", "っ"] {
            assert_ne!(shape(f, s, true)[0].id, shape(f, s, false)[0].id, "{s}");
        }
    }

    #[test]
    fn missing_characters_are_listed_and_twins_are_replaced() {
        assert_eq!(block("あ😀😀").missing, ['😀']);
        assert!(block("わ～").missing.is_empty());
    }
}
