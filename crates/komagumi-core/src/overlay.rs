//! IDと `keepout` を重ねた、確認用の表示。AIが「b3を左へ」のように、画像を見て場所を指せるようにする。

use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

use crate::Result;
use crate::compose::Arrangement;
use crate::font::Font;
use crate::layout::Point;
use crate::manuscript::Shape;
use crate::scene::{Glyph, Gray, Item, Segment};

/// 文字の大きさ（mm）
const SIZE: f32 = 4.0;
/// 文字と枠の間
const PAD: f32 = 0.8;
/// 枠の線
const LINE: f32 = 0.3;
/// 札を隣に置くときの、札の中心までの距離
const BESIDE: f32 = 2.9;
/// `keepout` の枠の太さ。どんな絵の上でも見えるよう、黒いフチのある白い線にする
const BAND: f32 = 0.5;

/// 配置に重ねる図形と文字。描くための書体は `a.fonts` に足す
pub fn items(a: &mut Arrangement) -> Result<Vec<Item>> {
    // 内蔵の書体なので、作品フォルダは使わない
    let index = a.fonts.load("gothic", std::path::Path::new(""))?;
    let font = &a.fonts.list[index];
    let mut out = Vec::new();
    for p in &a.panels {
        for (label, rect) in &p.keepout {
            out.push(Item::Shapes { paths: frame(*rect), stroke: Some(LINE), fill: Some(Gray(255)) });
            // 枠のすぐ下に付け、中の絵を隠さない
            tag(&mut out, font, index, label, SIZE, [(rect[0] + rect[2]) / 2.0, rect[3] + BESIDE], a.size);
        }
    }
    for p in &a.panels {
        // 左上に最も近い頂点の内側
        let corner = p.shape.clip.0.iter().copied().min_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])));
        if let Some([x, y]) = corner {
            tag(&mut out, font, index, &p.id, SIZE, [x.max(0.0) + 6.0, y.max(0.0) + 5.0], a.size);
        }
    }
    for b in &a.balloons {
        let half = b.radius[1].max(b.text.height / 2.0);
        // 文字だけのものは、文字にかからないように上へ離す
        let gap = if b.shape == Shape::None { BESIDE } else { 0.0 };
        tag(&mut out, font, index, &b.id, SIZE, [b.center[0], b.center[1] - half - gap], a.size);
    }
    Ok(out)
}

pub(crate) fn rectangle([l, t, r, b]: [f32; 4]) -> Vec<Segment> {
    crate::compose::outline(&[[l, t], [r, t], [r, b], [l, b]])
}

/// 中を塗らない四角。4本の帯で作る
fn frame([l, t, r, b]: [f32; 4]) -> Vec<Vec<Segment>> {
    let w = BAND / 2.0;
    [
        [l - w, t - w, r + w, t + w],
        [l - w, b - w, r + w, b + w],
        [l - w, t - w, l + w, b + w],
        [r - w, t - w, r + w, b + w],
    ]
    .map(rectangle)
    .to_vec()
}

/// 白い札に横書きで名前を書く。`size` は文字の大きさ、`center` は札の中心。ページの外には出さない
pub(crate) fn tag(out: &mut Vec<Item>, font: &Font, index: usize, name: &str, size: f32, center: Point, page: Point) {
    let Ok(face) = FontRef::from_index(&font.data, 0) else { return };
    let (map, metrics) = (face.charmap(), face.glyph_metrics(Size::new(size), LocationRef::default()));
    let letters: Vec<_> = name
        .char_indices()
        .map(|(i, c)| {
            let id = map.map(c).unwrap_or_default();
            (id, metrics.advance_width(id).unwrap_or(size), [i, i + c.len_utf8()])
        })
        .collect();
    let width: f32 = letters.iter().map(|l| l.1).sum();
    let half = [width / 2.0 + PAD, font.cap_height * size / 2.0 + PAD];
    let [x, y] = [0, 1].map(|i| {
        let edge = half[i] + LINE;
        center[i].min(page[i] - edge).max(edge)
    });
    out.push(Item::Shapes {
        paths: vec![rectangle([x - half[0], y - half[1], x + half[0], y + half[1]])],
        stroke: Some(LINE),
        fill: Some(Gray(255)),
    });
    let mut at = x - width / 2.0;
    let baseline = y + font.cap_height * size / 2.0;
    let glyphs = letters
        .into_iter()
        .map(|(id, advance, text)| {
            let origin = [at, baseline];
            at += advance;
            Glyph { font: index, id: id.to_u32(), origin, matrix: [size, 0.0, 0.0, -size], text }
        })
        .collect();
    out.push(Item::Glyphs { glyphs, text: name.into(), outline: 0.0 });
}
